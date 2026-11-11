import type { Metrics } from "./types";
import type { Baseline } from "./posture";

/**
 * Numbers a worker would derive from a person sitting well: the personal baseline used by the tests.
 * It has no ear distance (a calibration saved before 2026-11-11), so these fixtures go through the pupils;
 * `EARS_BASELINE` and `earsFrame` are the same person with the ears measured.
 */
export const BASELINE: Baseline = { eyeDistance: 0.1, shoulderWidth: 0.4, neckRatio: 0.5 };

/** A frame of the person in the baseline pose; `change` moves single numbers away from it. */
export function frame(change: Partial<Metrics> = {}): Metrics {
  return { present: true, eyeDistance: 0.1, headWidth: null, shoulderWidth: 0.4, shoulderTiltDeg: 0, neckRatio: 0.5, ...change };
}

/** Nobody in front of the camera. */
export const EMPTY: Metrics = { present: false, eyeDistance: null, headWidth: null, shoulderWidth: null, shoulderTiltDeg: null, neckRatio: null };

/** The same person calibrated with the ears measured (what a calibration saves now). */
export const EARS_BASELINE: Baseline = { ...BASELINE, headWidth: 0.2 };

/** A frame of that person in the baseline pose, ears seen. */
export function earsFrame(change: Partial<Metrics> = {}): Metrics {
  return frame({ headWidth: 0.2, ...change });
}
