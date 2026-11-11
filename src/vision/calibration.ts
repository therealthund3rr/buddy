import type { Baseline } from "./posture";
import type { Metrics } from "./types";

/** Pure. Middle value of a list (mean of the two middle ones for an even count); null when empty. */
export function median(values: number[]): number | null {
  if (values.length === 0) return null;
  const sorted = [...values].sort((a, b) => a - b);
  const mid = Math.floor(sorted.length / 2);
  return sorted.length % 2 === 1 ? sorted[mid] : (sorted[mid - 1] + sorted[mid]) / 2;
}

/**
 * Pure. The personal baseline from the calibration samples: the median of each number over the
 * samples that show the shoulders and the head (the median ignores a blink or a movement). The head
 * is the ears or the pupils, whichever a sample has: with headphones on, the face model found the
 * pupils in only 25% of the test recording's frames sitting straight (2026-11-11), so asking for them would make
 * the calibration fail. Null when fewer than `minValid` samples are usable, or when neither head
 * measure was seen in them. The result is four numbers at most, nothing else.
 */
export function makeBaseline(samples: Metrics[], minValid: number): Baseline | null {
  const seen = (v: number | null | undefined): v is number => v != null && v > 0;
  const usable = samples.filter((s) => (seen(s.headWidth) || seen(s.eyeDistance)) && s.shoulderWidth !== null && s.neckRatio !== null);
  if (usable.length < minValid) return null;
  const eyeDistance = median(usable.flatMap((s) => (seen(s.eyeDistance) ? [s.eyeDistance] : [])));
  const shoulderWidth = median(usable.map((s) => s.shoulderWidth as number));
  const neckRatio = median(usable.map((s) => s.neckRatio as number));
  // The ears come from the pose model, which also gave the shoulders, so they are normally in every usable sample.
  const headWidth = median(usable.flatMap((s) => (seen(s.headWidth) ? [s.headWidth] : [])));
  if ((eyeDistance === null && headWidth === null) || shoulderWidth === null || neckRatio === null) return null;
  return { eyeDistance, shoulderWidth, neckRatio, headWidth };
}

/** The two camera modes the app can suggest. It never picks one for the user. */
export type SuggestedMode = "sometimes" | "always";

/**
 * Pure. Suggests a mode from the measured analysis cost per frame: the continuous mode only if
 * one frame is cheap enough, otherwise the recommended "Ogni tanto". Shown to the user, never applied.
 */
export function suggestMode(costMs: number | null, alwaysMaxMs: number): SuggestedMode {
  return costMs !== null && costMs <= alwaysMaxMs ? "always" : "sometimes";
}

/** What a calibration window found. `baseline` is null when the user could not be seen well enough. */
export interface CalibrationResult {
  baseline: Baseline | null;
  /** Median milliseconds to analyse one frame over the calibration samples; null if no frame was analysed. */
  costMs: number | null;
  /** Only ever shown to the user, never applied. */
  suggested: SuggestedMode;
}
