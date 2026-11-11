import type { DrinkLook, Metrics, WorkerRequest, WorkerResponse, WorkerUrls } from "./types";

/** The page's handle on the vision worker. */
export interface VisionClient {
  /** Sends the bitmap to the worker (which closes it) and resolves with the numbers derived from it. */
  analyze(bitmap: ImageBitmap, options?: AnalyzeOptions): Promise<Metrics>;
  close(): void;
}

/** Extra numbers to ask for: `points` (dev-only debug window), `drink` (look for a drink: runs the object detector too, see `DrinkLook`). */
export interface AnalyzeOptions {
  points?: boolean;
  drink?: DrinkLook;
}

/** Absolute URLs of the bundled files (assets/models/ is the web root, see `publicDir` in vite.config.ts). A classic worker resolves relative ones against its own location, not the page's. */
function urls(): WorkerUrls {
  const abs = (path: string): string => new URL(path, document.baseURI).href;
  return {
    bundle: abs("/wasm/vision_bundle.js"),
    wasmLoader: abs("/wasm/vision_wasm_internal.js"),
    wasmBinary: abs("/wasm/vision_wasm_internal.wasm"),
    poseModel: abs("/pose_landmarker_lite.task"),
    faceModel: abs("/face_landmarker.task"),
    objectModel: abs("/efficientdet_lite2.tflite"),
    classifierModel: abs("/efficientnet_lite0.tflite"),
  };
}

/** The part of a Worker the client uses (a real Worker fits; tests pass a fake one). */
export interface WorkerLike {
  postMessage(message: WorkerRequest, transfer?: Transferable[]): void;
  terminate(): void;
  onmessage: ((event: MessageEvent<WorkerResponse>) => void) | null;
  onerror: ((event: ErrorEvent) => void) | null;
}

/** A frame whose numbers do not come back within this long is given up on: a worker that died after "ready" must not leave the window waiting forever. */
const FRAME_TIMEOUT_MS = 10_000;

interface Options {
  worker?: () => WorkerLike;
  frameTimeoutMs?: number;
}

/** Starts the worker and resolves once both models are loaded. Rejects if loading fails. */
export function createVisionClient(options: Options = {}): Promise<VisionClient> {
  // No `{ type: "module" }`: see worker.ts for why this has to be a classic worker.
  const worker = (options.worker ?? ((): WorkerLike => new Worker(new URL("./worker.ts", import.meta.url))))();
  const frameTimeoutMs = options.frameTimeoutMs ?? FRAME_TIMEOUT_MS;
  const pending = new Map<number, { resolve: (m: Metrics) => void; reject: (e: Error) => void }>();
  let nextId = 0;

  const post = (message: WorkerRequest, transfer: Transferable[] = []): void => worker.postMessage(message, transfer);

  return new Promise((resolveClient, rejectClient) => {
    worker.onerror = (event) => {
      const error = new Error(`vision worker failed: ${event.message}`);
      rejectClient(error); // no effect once the client was handed out
      // Frames in flight will never be answered by a dead worker.
      pending.forEach((p) => p.reject(error));
      pending.clear();
    };
    worker.onmessage = (event: MessageEvent<WorkerResponse>) => {
      const message = event.data;
      if (message.type === "ready") {
        resolveClient({
          analyze(bitmap, options = {}) {
            const id = ++nextId;
            return new Promise<Metrics>((resolve, reject) => {
              const timer = setTimeout(() => {
                pending.delete(id);
                reject(new Error(`vision worker did not answer within ${frameTimeoutMs} ms`));
              }, frameTimeoutMs);
              pending.set(id, {
                resolve: (m) => {
                  clearTimeout(timer);
                  resolve(m);
                },
                reject: (e) => {
                  clearTimeout(timer);
                  reject(e);
                },
              });
              try {
                post({ type: "frame", id, bitmap, withPoints: options.points === true, withDrink: options.drink }, [bitmap]);
              } catch (e) {
                const failure = e instanceof Error ? e : new Error(String(e));
                bitmap.close();
                pending.get(id)?.reject(failure); // also clears the timer
                pending.delete(id);
              }
            });
          },
          close() {
            worker.terminate();
            pending.forEach((p) => p.reject(new Error("vision worker closed")));
            pending.clear();
          },
        });
      } else if (message.type === "metrics") {
        pending.get(message.id)?.resolve(message.metrics);
        pending.delete(message.id);
      } else if (message.id === null) {
        rejectClient(new Error(message.message));
      } else {
        pending.get(message.id)?.reject(new Error(message.message));
        pending.delete(message.id);
      }
    };
    post({ type: "init", urls: urls() });
  });
}
