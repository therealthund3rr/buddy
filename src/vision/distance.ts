import { headSize, type Baseline } from "./posture";
import type { Metrics } from "./types";

/**
 * Pure. Distance from the screen in centimetres, from the size of the head (ears, or pupils for an
 * old calibration: see `headSize`). A head twice as big is half as far, so the distance is the
 * calibration distance times baseline-size over current-size. The calibration assumes the user sat
 * at `assumedCm` ("siediti bene"), so this is an approximation: good for "troppo vicino", not for
 * measuring centimetres. Null without a usable head size.
 */
export function estimateDistanceCm(m: Metrics, baseline: Baseline, assumedCm: number): number | null {
  const head = headSize(m, baseline);
  return head === null ? null : (assumedCm * head.reference) / head.now;
}

export function isTooClose(distanceCm: number, tooCloseCm: number): boolean {
  return distanceCm < tooCloseCm;
}
