import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { fakeElement, fakeStream, flush, type FakeStream } from "./fakes.test-util";
import { BASELINE, EMPTY, frame } from "./fixtures.test-util";
import type { Grant, Metrics, VisionConfig } from "./types";

// Everything outside the page is replaced: the backend (invoke, listen), the worker and the one
// function that would open the camera. No camera API exists in this file.
const CONFIG: VisionConfig = {
  samplesPerDecision: 3,
  headForwardRatio: 0.15,
  roundedShouldersDrop: 0.12,
  tooCloseCm: 45,
  assumedDistanceCm: 60,
  calibrationSamples: 3,
  calibrationMinValid: 2,
  alwaysMaxMsPerFrame: 60,
  baseline: BASELINE,
};
let commandResults: Record<string, unknown> = {};
const invoke = vi.fn(async (command: string, ..._rest: unknown[]) => {
  if (command in commandResults) {
    const result = commandResults[command];
    // `{ refuse: text }` makes the command fail the way Tauri does: with the plain text the Rust side returned.
    if (typeof result === "object" && result !== null && "refuse" in result) return Promise.reject((result as { refuse: string }).refuse);
    return result;
  }
  // The backend still has the window open: the stream may run.
  if (command === "camera_stream_started") return true;
  return command === "get_vision_config" ? CONFIG : undefined;
});
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: [string, ...unknown[]]) => invoke(...args) }));

const handlers = new Map<string, (event: { payload: unknown }) => void>();
vi.mock("@tauri-apps/api/event", () => ({
  listen: async (name: string, handler: (event: { payload: unknown }) => void) => {
    handlers.set(name, handler);
    return () => {};
  },
}));

let nextFrames: Metrics[] = [];
const analyze = vi.fn(async () => nextFrames.shift() ?? frame());
vi.mock("./client", () => ({ createVisionClient: async () => ({ analyze, close: vi.fn() }) }));
const openStream = vi.fn();
vi.mock("./stream", () => ({ openStream: (...args: unknown[]) => openStream(...args) }));

import { initVision, type Vision } from "./index";

let vision: Vision;

const document_ = { hidden: false, createElement: () => fakeElement(), addEventListener: vi.fn() };
const listeners = new Map<string, () => void>();

function grant(overrides: Partial<Grant> = {}): Grant {
  return { id: 1, max_ms: 30_000, sample_interval_ms: 100, sample_count: 3, purpose: "monitoring", watch_drink: false, ...overrides };
}

function calls(command: string): unknown[][] {
  return invoke.mock.calls.filter((c) => c[0] === command).map((c) => c.slice(1));
}

async function open(g: Grant, stream: FakeStream = fakeStream()): Promise<FakeStream> {
  openStream.mockResolvedValue(stream);
  handlers.get("camera-window")!({ payload: g });
  await flush();
  return stream;
}

beforeEach(() => {
  vi.useFakeTimers();
  document_.hidden = false;
  commandResults = {};
  nextFrames = [];
  invoke.mockClear();
  openStream.mockReset();
  handlers.clear();
  listeners.clear();
  vi.stubGlobal("window", Object.assign(globalThis, { addEventListener: (type: string, fn: () => void) => listeners.set(type, fn) }));
  vi.stubGlobal("document", {
    ...document_,
    get hidden() {
      return document_.hidden;
    },
    addEventListener: (type: string, fn: () => void) => listeners.set(type, fn),
  });
  vi.stubGlobal("createImageBitmap", async () => ({ close: vi.fn() }));
  vision = initVision();
});

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

describe("the page and the camera windows", () => {
  it("gives a window back unused when the page is hidden, and never asks for a stream", async () => {
    document_.hidden = true;
    handlers.get("camera-window")!({ payload: grant() });
    await flush();
    expect(openStream).not.toHaveBeenCalled();
    expect(calls("camera_window_ended")).toEqual([[{ id: 1, samples: 0, failed: true }]]);
  });

  it("stops every track the moment the page becomes hidden", async () => {
    const stream = await open(grant());
    await vi.advanceTimersByTimeAsync(1100);
    expect(stream.active).toBe(true);
    document_.hidden = true;
    listeners.get("visibilitychange")!();
    expect(stream.active).toBe(false);
  });

  it("stops every track when the page is closed", async () => {
    const stream = await open(grant());
    await vi.advanceTimersByTimeAsync(1100);
    listeners.get("pagehide")!();
    expect(stream.active).toBe(false);
  });

  it("obeys the backend's stop for the running window and ignores the stop of another one", async () => {
    const stream = await open(grant({ id: 4 }));
    await vi.advanceTimersByTimeAsync(1100);
    handlers.get("camera-stop")!({ payload: 99 });
    expect(stream.active).toBe(true);
    handlers.get("camera-stop")!({ payload: 4 });
    expect(stream.active).toBe(false);
  });

  it("sends the backend one decision per group of three samples, as numbers", async () => {
    const slouch = frame({ eyeDistance: 0.13, neckRatio: 0.4 });
    nextFrames = [slouch, slouch, frame()];
    await open(grant());
    await vi.advanceTimersByTimeAsync(1500);
    expect(calls("camera_report_metrics")).toEqual([[{ report: { present: true, postureBad: true, tooClose: false, distanceCm: expect.any(Number) } }]]);
  });

  it("tells the backend a window is over only after its last decision has been delivered", async () => {
    // The backend accepts numbers only while the window is open, so the report must land first.
    let release: () => void = () => {};
    const slow = new Promise<void>((resolve) => (release = resolve));
    commandResults.camera_report_metrics = slow;
    await open(grant());
    await vi.advanceTimersByTimeAsync(1500);
    expect(calls("camera_report_metrics")).toHaveLength(1);
    expect(calls("camera_window_ended")).toEqual([]);
    release();
    await flush();
    expect(invoke.mock.calls.map((c) => c[0]).filter((c) => c === "camera_report_metrics" || c === "camera_window_ended")).toEqual([
      "camera_report_metrics",
      "camera_window_ended",
    ]);
  });

  it("reports only presence when the user has not calibrated", async () => {
    commandResults.get_vision_config = { ...CONFIG, baseline: null };
    await open(grant());
    await vi.advanceTimersByTimeAsync(1500);
    expect(calls("camera_report_metrics")).toEqual([[{ report: { present: true, postureBad: null, tooClose: null, distanceCm: null } }]]);
  });

  it("reports an empty chair", async () => {
    nextFrames = [EMPTY, EMPTY, EMPTY];
    await open(grant());
    await vi.advanceTimersByTimeAsync(1500);
    expect(calls("camera_report_metrics")[0]).toEqual([{ report: expect.objectContaining({ present: false }) }]);
  });
});

describe("calibration", () => {
  it("asks the backend, follows its calibration window and saves numbers only", async () => {
    const outcome = vision.calibrate();
    await flush();
    expect(calls("camera_request_calibration")).toHaveLength(1);
    // The page opens no camera by itself: only the backend's window event makes it start.
    expect(openStream).not.toHaveBeenCalled();
    await open(grant({ purpose: "calibration", sample_count: 3 }));
    await vi.advanceTimersByTimeAsync(1500);
    const result = await outcome;
    expect(result).toMatchObject({ ok: true, suggested: "always" });
    const [[saved]] = calls("camera_save_calibration") as [[{ baseline: Record<string, unknown>; costMs: number }]];
    expect(Object.keys(saved.baseline).sort()).toEqual(["eyeDistance", "headWidth", "neckRatio", "shoulderWidth"]);
    // Numbers only (the fake frames have no ears, so that one number is missing).
    expect(Object.values(saved.baseline).every((v) => typeof v === "number" || v === null)).toBe(true);
    expect(typeof saved.costMs).toBe("number");
  });

  it("saves the baseline before it tells the backend the calibration window is over", async () => {
    const outcome = vision.calibrate();
    await flush();
    await open(grant({ purpose: "calibration", sample_count: 3 }));
    await vi.advanceTimersByTimeAsync(1500);
    await outcome;
    const order = invoke.mock.calls.map((c) => c[0]).filter((c) => c === "camera_save_calibration" || c === "camera_window_ended");
    expect(order).toEqual(["camera_save_calibration", "camera_window_ended"]);
  });

  it("rejects with the backend's reason when it refuses, and starts no window", async () => {
    commandResults.camera_request_calibration = { refuse: "La camera è spenta" };
    await expect(vision.calibrate()).rejects.toBe("La camera è spenta");
    expect(openStream).not.toHaveBeenCalled();
  });

  it("fails without saving when the window ends before enough samples", async () => {
    const outcome = vision.calibrate();
    await flush();
    await open(grant({ purpose: "calibration", sample_count: 3 }));
    await vi.advanceTimersByTimeAsync(1050); // the warm-up and one sample
    handlers.get("camera-stop")!({ payload: 1 });
    await vi.advanceTimersByTimeAsync(50);
    expect(await outcome).toMatchObject({ ok: false });
    expect(calls("camera_save_calibration")).toEqual([]);
  });

  it("gives up with a message if the backend never opens the window", async () => {
    const outcome = vision.calibrate();
    await vi.advanceTimersByTimeAsync(41_000);
    expect(await outcome).toMatchObject({ ok: false });
  });
});
