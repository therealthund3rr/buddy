import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { fakeElement, fakeStream, flush, type FakeStream } from "./fakes.test-util";
import { frame } from "./fixtures.test-util";
import type { Grant } from "./types";

// The page's two outside connections are replaced: the backend calls and the one function that
// would open the camera. The camera itself is never reachable from this file.
// `camera_stream_started` answers true (the backend still has the window open) unless a test says otherwise.
const answerBackend = async (...args: unknown[]): Promise<unknown> => (args[0] === "camera_stream_started" ? true : undefined);
const invoke = vi.fn(answerBackend);
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args) }));
const openStream = vi.fn();
vi.mock("./stream", () => ({ openStream: (...args: unknown[]) => openStream(...args) }));

import { startWindow } from "./session";

const GRANT: Grant = { id: 7, max_ms: 12_000, sample_interval_ms: 3500, sample_count: 3, purpose: "monitoring", watch_drink: false };

function setup(analyze: () => Promise<ReturnType<typeof frame>> = async () => frame()) {
  const client = { analyze: vi.fn(analyze), close: vi.fn() };
  const deps = { client: async () => client, onMetrics: vi.fn(), onEnd: vi.fn() };
  return { client, deps };
}

function endedCalls(): unknown[][] {
  return invoke.mock.calls.filter((c) => c[0] === "camera_window_ended");
}

beforeEach(() => {
  vi.useFakeTimers();
  vi.stubGlobal("window", globalThis);
  vi.stubGlobal("document", { createElement: () => fakeElement() });
  vi.stubGlobal("createImageBitmap", async () => ({ close: vi.fn() }));
  invoke.mockReset();
  invoke.mockImplementation(answerBackend);
  openStream.mockReset();
});

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

describe("startWindow", () => {
  it("analyses the requested number of samples, then stops every track and tells the backend", async () => {
    const stream = fakeStream(2);
    openStream.mockResolvedValue(stream);
    const { deps } = setup();
    startWindow(GRANT, deps);
    await vi.advanceTimersByTimeAsync(1000 + 3500 * 2 + 50);
    expect(deps.onMetrics).toHaveBeenCalledTimes(3);
    stream.tracks.forEach((t) => expect(t.stop).toHaveBeenCalledTimes(1));
    expect(endedCalls()).toEqual([["camera_window_ended", { id: 7, samples: 3, failed: false }]]);
    expect(deps.onEnd).toHaveBeenCalledTimes(1);
  });

  it("passes the milliseconds each analysis took, for the first-use measurement", async () => {
    openStream.mockResolvedValue(fakeStream());
    let now = 0;
    vi.spyOn(performance, "now").mockImplementation(() => now);
    const { deps } = setup(async () => {
      now += 42;
      return frame();
    });
    startWindow({ ...GRANT, sample_count: 1 }, deps);
    await vi.advanceTimersByTimeAsync(1100);
    expect(deps.onMetrics).toHaveBeenCalledWith(expect.anything(), 42);
  });

  it("stops every track when stopped from outside, and reports once even if stopped twice", async () => {
    const stream = fakeStream(3);
    openStream.mockResolvedValue(stream);
    const { deps } = setup();
    const running = startWindow(GRANT, deps);
    await vi.advanceTimersByTimeAsync(1500);
    running.stop();
    running.stop();
    await flush();
    stream.tracks.forEach((t) => expect(t.stop).toHaveBeenCalled());
    expect(stream.active).toBe(false);
    expect(endedCalls()).toHaveLength(1);
  });

  it("stops every track when the analysis fails, and says the window failed", async () => {
    const stream = fakeStream(2);
    openStream.mockResolvedValue(stream);
    const { deps } = setup(async () => {
      throw new Error("model crashed");
    });
    vi.spyOn(console, "error").mockImplementation(() => {});
    startWindow(GRANT, deps);
    await vi.advanceTimersByTimeAsync(1200);
    expect(stream.active).toBe(false);
    expect(endedCalls()).toEqual([["camera_window_ended", { id: 7, samples: 0, failed: true }]]);
  });

  it("reports a failed window when the backend refuses the stream, with nothing to stop", async () => {
    openStream.mockRejectedValue(new Error("camera not allowed"));
    const { deps } = setup();
    vi.spyOn(console, "error").mockImplementation(() => {});
    startWindow(GRANT, deps);
    await vi.advanceTimersByTimeAsync(10);
    expect(endedCalls()).toEqual([["camera_window_ended", { id: 7, samples: 0, failed: true }]]);
  });

  it("stops a stream that arrives after the window was already stopped", async () => {
    const stream = fakeStream(2);
    let arrive: (s: FakeStream) => void = () => {};
    openStream.mockReturnValue(new Promise<FakeStream>((resolve) => (arrive = resolve)));
    const { deps } = setup();
    const running = startWindow(GRANT, deps);
    await flush();
    running.stop(); // the window ends while the stream is still being requested
    arrive(stream);
    await vi.advanceTimersByTimeAsync(50);
    stream.tracks.forEach((t) => expect(t.stop).toHaveBeenCalled());
    expect(stream.active).toBe(false);
    expect(endedCalls()).toHaveLength(1);
  });

  it("ends the window by itself at the backend's time limit even if no stop message arrives", async () => {
    const stream = fakeStream(2);
    openStream.mockResolvedValue(stream);
    const { deps } = setup();
    startWindow({ ...GRANT, sample_count: null, sample_interval_ms: 700, max_ms: 5000 }, deps);
    await vi.advanceTimersByTimeAsync(5100);
    expect(stream.active).toBe(false);
    expect(endedCalls()).toHaveLength(1);
  });

  it("starts the time limit when the stream opens, not when the window is granted", async () => {
    const stream = fakeStream(2);
    let arrive: (s: FakeStream) => void = () => {};
    openStream.mockReturnValue(new Promise<FakeStream>((resolve) => (arrive = resolve)));
    const { deps } = setup();
    startWindow({ ...GRANT, sample_count: null, sample_interval_ms: 700, max_ms: 12_000 }, deps);
    await vi.advanceTimersByTimeAsync(10_000); // the permission prompt stays open for 10 s
    arrive(stream);
    await vi.advanceTimersByTimeAsync(5000); // 15 s since the grant, 5 s since the stream
    expect(invoke).toHaveBeenCalledWith("camera_stream_started", { id: 7 });
    expect(stream.active).toBe(true);
    await vi.advanceTimersByTimeAsync(7100); // 12 s since the stream
    expect(stream.active).toBe(false);
    expect(endedCalls()).toHaveLength(1);
  });

  it("ends the window at the open timeout when the stream never opens, with no sample taken", async () => {
    openStream.mockReturnValue(new Promise<FakeStream>(() => {})); // never resolves, never rejects
    const { client, deps } = setup();
    vi.spyOn(console, "error").mockImplementation(() => {});
    startWindow(GRANT, deps);
    await vi.advanceTimersByTimeAsync(14_900);
    expect(endedCalls()).toHaveLength(0); // still waiting for the camera
    await vi.advanceTimersByTimeAsync(200); // past the 15 s open timeout
    expect(endedCalls()).toEqual([["camera_window_ended", { id: 7, samples: 0, failed: true }]]);
    expect(client.analyze).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(60_000); // the startup limit later must not report a second time
    expect(endedCalls()).toHaveLength(1);
  });

  it("stops every track at once and takes no sample when the backend says the window is already closed", async () => {
    const stream = fakeStream(2);
    openStream.mockResolvedValue(stream);
    invoke.mockImplementation(async (...args: unknown[]) => (args[0] === "camera_stream_started" ? false : undefined));
    const { client, deps } = setup();
    vi.spyOn(console, "error").mockImplementation(() => {});
    startWindow(GRANT, deps);
    await vi.advanceTimersByTimeAsync(20);
    stream.tracks.forEach((t) => expect(t.stop).toHaveBeenCalled());
    expect(stream.active).toBe(false);
    await vi.advanceTimersByTimeAsync(10_000);
    expect(client.analyze).not.toHaveBeenCalled();
    expect(deps.onMetrics).not.toHaveBeenCalled();
    expect(endedCalls()).toEqual([["camera_window_ended", { id: 7, samples: 0, failed: true }]]);
  });

  it("treats a failing camera_stream_started call as a refusal", async () => {
    const stream = fakeStream(2);
    openStream.mockResolvedValue(stream);
    invoke.mockImplementation(async (...args: unknown[]) => {
      if (args[0] === "camera_stream_started") throw new Error("ipc down");
      return undefined;
    });
    const { client, deps } = setup();
    vi.spyOn(console, "error").mockImplementation(() => {});
    startWindow(GRANT, deps);
    await vi.advanceTimersByTimeAsync(20);
    expect(stream.active).toBe(false);
    await vi.advanceTimersByTimeAsync(10_000);
    expect(client.analyze).not.toHaveBeenCalled();
  });

  it("does not tell the backend the stream started when the window was cancelled while it was opening", async () => {
    const stream = fakeStream(2);
    let arrive: (s: FakeStream) => void = () => {};
    openStream.mockReturnValue(new Promise<FakeStream>((resolve) => (arrive = resolve)));
    const { client, deps } = setup();
    const running = startWindow(GRANT, deps);
    await flush();
    running.stop();
    arrive(stream);
    await vi.advanceTimersByTimeAsync(10_000);
    expect(invoke).not.toHaveBeenCalledWith("camera_stream_started", expect.anything());
    expect(stream.active).toBe(false);
    expect(client.analyze).not.toHaveBeenCalled();
  });

  it("stops the camera at the startup limit when the backend never confirms the stream", async () => {
    // The stream opens at once, but `camera_stream_started` never answers: only the 60 s startup limit is left to end the window.
    const stream = fakeStream(2);
    openStream.mockResolvedValue(stream);
    invoke.mockImplementation((...args: unknown[]) => (args[0] === "camera_stream_started" ? new Promise(() => {}) : Promise.resolve(undefined)));
    const { deps } = setup();
    startWindow(GRANT, deps);
    await vi.advanceTimersByTimeAsync(59_000);
    stream.tracks.forEach((t) => expect(t.stop).not.toHaveBeenCalled());
    expect(stream.active).toBe(true);
    await vi.advanceTimersByTimeAsync(2000);
    stream.tracks.forEach((t) => expect(t.stop).toHaveBeenCalled());
    expect(stream.active).toBe(false);
  });

  it("looks for a drink on every frame of a drink watch, only with a hand up in Sempre attiva, never otherwise", async () => {
    for (const [change, expected] of [
      [{ purpose: "drink", watch_drink: true }, "always"],
      [{ purpose: "monitoring", watch_drink: true }, "raised"],
      [{ purpose: "monitoring", watch_drink: false }, undefined],
    ] as const) {
      openStream.mockResolvedValue(fakeStream());
      const { client, deps } = setup();
      startWindow({ ...GRANT, sample_count: 1, ...change }, deps);
      await vi.advanceTimersByTimeAsync(1100);
      expect(client.analyze).toHaveBeenCalledWith(expect.anything(), { points: false, drink: expected });
    }
  });

  it("samples sooner while a hand is up at the head, and goes back to the normal pace after", async () => {
    openStream.mockResolvedValue(fakeStream());
    const cues = { aspect: 4 / 3, mouth: null, headWidth: null, wrists: [], shoulderY: null, objects: [] };
    // Frame 1: hand up (the worker sent drink cues). Frames 2 and 3: hand down again.
    const frames = [frame({ drink: cues }), frame(), frame()];
    const { deps } = setup(async () => frames.shift() ?? frame());
    startWindow({ ...GRANT, sample_count: null, sample_interval_ms: 700, max_ms: 60_000, watch_drink: true }, deps);
    await vi.advanceTimersByTimeAsync(1000 + 10);
    expect(deps.onMetrics).toHaveBeenCalledTimes(1);
    await vi.advanceTimersByTimeAsync(350);
    expect(deps.onMetrics).toHaveBeenCalledTimes(2);
    await vi.advanceTimersByTimeAsync(350);
    expect(deps.onMetrics).toHaveBeenCalledTimes(2);
    await vi.advanceTimersByTimeAsync(350);
    expect(deps.onMetrics).toHaveBeenCalledTimes(3);
  });
});
