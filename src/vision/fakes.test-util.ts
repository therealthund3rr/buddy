import { vi } from "vitest";

// Fake stand-ins for the browser camera objects. Nothing here can reach a camera: there is no
// device API in these files at all, only plain objects that record what the code under test does.

export interface FakeTrack {
  readyState: "live" | "ended";
  stop: ReturnType<typeof vi.fn>;
  addEventListener: ReturnType<typeof vi.fn>;
  /** Test helper: the track ends by itself (e.g. the device was unplugged) and tells its listeners. */
  end(): void;
}

export function fakeTrack(): FakeTrack {
  const listeners: (() => void)[] = [];
  const track: FakeTrack = {
    readyState: "live",
    stop: vi.fn(() => {
      track.readyState = "ended";
    }),
    addEventListener: vi.fn((_type: string, listener: () => void) => {
      listeners.push(listener);
    }),
    end() {
      track.readyState = "ended";
      listeners.forEach((l) => l());
    },
  };
  return track;
}

export interface FakeStream {
  tracks: FakeTrack[];
  active: boolean;
  getTracks(): FakeTrack[];
}

export function fakeStream(trackCount = 2): FakeStream {
  const tracks = Array.from({ length: trackCount }, () => fakeTrack());
  return {
    tracks,
    get active() {
      return tracks.some((t) => t.readyState === "live");
    },
    getTracks: () => tracks,
  };
}

/** A DOM element reduced to what the code under test touches. */
export function fakeElement(): Record<string, unknown> {
  const el: Record<string, unknown> = {
    hidden: false,
    className: "",
    title: "",
    innerHTML: "",
    srcObject: null,
    muted: false,
    playsInline: false,
    setAttribute: vi.fn(),
    appendChild: vi.fn(),
    play: vi.fn(async () => {}),
  };
  return el;
}

/** Lets pending promise callbacks run. */
export async function flush(times = 5): Promise<void> {
  for (let i = 0; i < times; i++) await Promise.resolve();
}
