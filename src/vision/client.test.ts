import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createVisionClient, type WorkerLike } from "./client";
import { frame } from "./fixtures.test-util";
import type { WorkerRequest, WorkerResponse } from "./types";

/** A stand-in for the vision worker: answers "init" with "ready" and then does whatever the test says. */
function fakeWorker() {
  const requests: WorkerRequest[] = [];
  const worker: WorkerLike = {
    onmessage: null,
    onerror: null,
    postMessage(message) {
      requests.push(message);
      if (message.type === "init") queueMicrotask(() => reply({ type: "ready" }));
    },
    terminate: vi.fn(),
  };
  const reply = (message: WorkerResponse): void => worker.onmessage?.({ data: message } as MessageEvent<WorkerResponse>);
  return { worker, requests, reply };
}

const fakeBitmap = (): ImageBitmap => ({ width: 1, height: 1, close: vi.fn() }) as unknown as ImageBitmap;

beforeEach(() => {
  vi.useFakeTimers();
  vi.stubGlobal("document", { baseURI: "http://localhost/" });
});
afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

describe("createVisionClient", () => {
  it("resolves a frame with the numbers the worker sends back", async () => {
    const { worker, requests, reply } = fakeWorker();
    const client = await createVisionClient({ worker: () => worker, frameTimeoutMs: 1000 });
    const result = client.analyze(fakeBitmap());
    const sent = requests.find((r) => r.type === "frame");
    expect(sent).toBeDefined();
    reply({ type: "metrics", id: (sent as { id: number }).id, metrics: frame() });
    await expect(result).resolves.toEqual(frame());
  });

  it("gives up on a frame the worker never answers, so the window can end as failed", async () => {
    const { worker } = fakeWorker();
    const client = await createVisionClient({ worker: () => worker, frameTimeoutMs: 1000 });
    const result = client.analyze(fakeBitmap());
    const outcome = expect(result).rejects.toThrow(/did not answer/);
    await vi.advanceTimersByTimeAsync(1000);
    await outcome;
  });

  it("does not time out a frame that was answered in time, and ignores its late duplicate", async () => {
    const { worker, requests, reply } = fakeWorker();
    const client = await createVisionClient({ worker: () => worker, frameTimeoutMs: 1000 });
    const result = client.analyze(fakeBitmap());
    const id = (requests.find((r) => r.type === "frame") as { id: number }).id;
    reply({ type: "metrics", id, metrics: frame() });
    await expect(result).resolves.toEqual(frame());
    await vi.advanceTimersByTimeAsync(5000);
    reply({ type: "metrics", id, metrics: frame() }); // must not throw
  });

  it("rejects the frames in flight when the worker dies after it was ready", async () => {
    const { worker } = fakeWorker();
    const client = await createVisionClient({ worker: () => worker, frameTimeoutMs: 60_000 });
    const result = client.analyze(fakeBitmap());
    const outcome = expect(result).rejects.toThrow(/vision worker failed/);
    worker.onerror?.({ message: "boom" } as ErrorEvent);
    await outcome;
  });
});
