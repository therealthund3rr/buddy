import { invoke } from "@tauri-apps/api/core";
import type { VisionClient } from "./client";
import { openStream } from "./stream";
import type { Grant, Metrics } from "./types";

/** The camera needs a moment after opening before its first frames are properly exposed. */
const WARMUP_MS = 1000;
/** Frames are shrunk to this width before analysis: smaller is faster and the models do not need more. */
const FRAME_WIDTH = 480;
/**
 * While a hand is up at the head the next frame comes this soon. A sip lasts a couple of seconds and
 * a drink needs two frames of it: on the test recording (2026-11-11), at 3 frames a second, two of the
 * five sips gave exactly two, so the pause between frames is kept short (the analysis itself takes longer).
 */
const HAND_RAISED_GAP_MS = 150;

/** A camera that has not opened after this long is given up on, so a request that never answers cannot hold the window (and every later one) forever. */
const OPEN_TIMEOUT_MS = 15_000;

/** The backend's startup allowance for a window (state.rs `STARTUP_MAX_SECS`): models, webcam and permission prompt. Its own limit only starts once the stream is open. */
const STARTUP_MS = 60_000;

/** `openStream`, but it fails after `OPEN_TIMEOUT_MS`. A stream that arrives after that is closed at once. */
function openWithin(windowId: number): Promise<MediaStream> {
  return new Promise((resolve, reject) => {
    let late = false;
    const timer = window.setTimeout(() => {
      late = true;
      reject(new Error(`the camera did not open within ${OPEN_TIMEOUT_MS} ms`));
    }, OPEN_TIMEOUT_MS);
    openStream(windowId).then(
      (opened) => {
        window.clearTimeout(timer);
        if (late) opened.getTracks().forEach((t) => t.stop());
        else resolve(opened);
      },
      (e: unknown) => {
        window.clearTimeout(timer);
        reject(e);
      },
    );
  });
}

export interface Running {
  id: number;
  /** Ends the window now: every track is stopped, then the backend is told. Safe to call twice. */
  stop(): void;
}

interface Deps {
  /** Resolves with the loaded vision worker. Awaited *before* the camera opens. */
  client: () => Promise<VisionClient>;
  /** One analysed frame: its numbers and the milliseconds creating the bitmap and analysing it took. */
  onMetrics: (metrics: Metrics, analysisMs: number) => void;
  /**
   * The window is over (whatever ended it), called after every track was stopped and before the
   * backend is told. The backend is told only once the returned promise settles, because it accepts
   * numbers from the page only while the window is still open.
   */
  onEnd: () => Promise<void> | void;
  /** Dev-only debug window: shows the live video element (null when it ends) and asks the worker for the points. */
  debug?: { onVideo: (video: HTMLVideoElement | null) => void };
}

/**
 * Runs one window of camera time as granted by the backend. It always ends the same way: every
 * track stopped, the backend told. Four things end it: the sample count, the backend's `camera-stop`
 * (via `stop()`), an error, and the page's own copy of the backend's time limit. Frames only ever
 * live as an ImageBitmap that goes straight into the worker (which closes it).
 */
export function startWindow(grant: Grant, deps: Deps): Running {
  let stopped = false;
  let stream: MediaStream | null = null;
  let video: HTMLVideoElement | null = null;
  let wake: (() => void) | null = null;
  let samples = 0;
  let failed = false;

  function stopTracks(): void {
    stream?.getTracks().forEach((t) => t.stop());
    if (video) video.srcObject = null;
    stream = null;
    deps.debug?.onVideo(null);
  }

  function stop(): void {
    stopped = true;
    stopTracks();
    wake?.();
  }

  /** Sleeps, but wakes at once when the window is stopped. */
  function pause(ms: number): Promise<void> {
    return new Promise((resolve) => {
      const timer = window.setTimeout(resolve, ms);
      wake = () => {
        window.clearTimeout(timer);
        resolve();
      };
    });
  }

  // The backend's limits, enforced here too: if its stop message never arrived, this still ends the window.
  // First the startup allowance; once the stream is open the window's own limit replaces it.
  let limit = window.setTimeout(stop, STARTUP_MS);

  async function run(): Promise<void> {
    try {
      const client = await deps.client();
      if (stopped) return;
      stream = await openWithin(grant.id);
      if (stopped) return;
      // The backend starts this window's own time now. Anything but a clear yes (it already closed the
      // window, or the call failed) and the camera must not stay on: every track stops at once.
      let started = false;
      try {
        started = (await invoke<boolean>("camera_stream_started", { id: grant.id })) === true;
      } catch {
        started = false;
      }
      if (!started) {
        stopTracks();
        throw new Error("the backend had already closed this window: the stream was stopped");
      }
      if (stopped) return;
      window.clearTimeout(limit);
      limit = window.setTimeout(stop, grant.max_ms);
      video = document.createElement("video");
      video.muted = true;
      video.playsInline = true;
      video.srcObject = stream;
      await video.play();
      deps.debug?.onVideo(video);
      await pause(WARMUP_MS);
      // A drink watch checks every frame for a cup; "Sempre attiva" only the frames with a hand up at the head.
      const drink = !grant.watch_drink ? undefined : grant.purpose === "drink" ? "always" : "raised";
      let gap = grant.sample_interval_ms;
      while (!stopped && (grant.sample_count === null || samples < grant.sample_count)) {
        if (samples > 0) await pause(gap);
        if (stopped) break;
        const frameStart = performance.now();
        const bitmap = await createImageBitmap(video, { resizeWidth: FRAME_WIDTH });
        const metrics = await client.analyze(bitmap, { points: deps.debug !== undefined, drink });
        deps.onMetrics(metrics, performance.now() - frameStart);
        // Drink cues came back from a "raised" look: a hand is up, so look again at once (a sip can last under 2 s).
        gap = drink === "raised" && metrics.drink ? Math.min(grant.sample_interval_ms, HAND_RAISED_GAP_MS) : grant.sample_interval_ms;
        samples++;
      }
    } catch (e) {
      failed = true;
      console.error("camera window failed", e);
      // Written to the camera diary (camera.log), so a camera that stays off can be explained afterwards.
      invoke("camera_note", { text: `window ${grant.id} failed after ${samples} samples: ${String(e)}` }).catch(() => {});
    } finally {
      window.clearTimeout(limit);
      stop();
      try {
        await deps.onEnd();
      } catch (e) {
        // A fault in the page's own number handling must not stop the backend from hearing that the window is over.
        console.error("camera window cleanup failed", e);
      }
      // The backend backs off after a failed or empty window, so it needs to know which this was.
      invoke("camera_window_ended", { id: grant.id, samples, failed }).catch((e) => console.error("camera_window_ended failed", e));
    }
  }

  void run();
  return { id: grant.id, stop };
}
