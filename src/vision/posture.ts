import type { Metrics } from "./types";

/**
 * The user's own numbers, taken once while sitting well ("siediti bene e premi OK"). Numbers only:
 * no image is ever kept. All three are fractions of the frame width or ratios, so they do not
 * depend on the camera resolution.
 */
export interface Baseline {
  /** Distance between the pupils, as a fraction of the frame width. Null when the face model did not find them during the calibration. */
  eyeDistance: number | null;
  /** Distance between the shoulders, as a fraction of the frame width. */
  shoulderWidth: number;
  /** Height of the nose above the shoulder line, in shoulder widths. */
  neckRatio: number;
  /** Distance between the ears, as a fraction of the frame width. Missing in a calibration saved before it existed. */
  headWidth?: number | null;
}

/**
 * Pure. The size of the head in a frame and in the baseline, measured the same way in both.
 * The ears (pose model) come first: on the test recording (2026-11-11) the face model lost the irises
 * in 96% of the frames while slouching or too close, exactly when the size matters, and the pose
 * model kept the ears in all of them. The pupils are the fallback for an old calibration without
 * ears. Null when neither pair is usable. Ears get closer when the head turns, so a turned head
 * reads as smaller (further away, less forward): it can hide a problem, never invent one.
 */
export function headSize(m: Metrics, baseline: Baseline): { now: number; reference: number } | null {
  if (m.headWidth != null && m.headWidth > 0 && baseline.headWidth != null && baseline.headWidth > 0) {
    return { now: m.headWidth, reference: baseline.headWidth };
  }
  if (m.eyeDistance !== null && m.eyeDistance > 0 && baseline.eyeDistance !== null && baseline.eyeDistance > 0) {
    return { now: m.eyeDistance, reference: baseline.eyeDistance };
  }
  return null;
}

/** How far a frame is from the baseline. 0 means the same as the baseline; positive means worse. */
export interface PostureScore {
  /** Relative growth of the face against the shoulders: the head is further forward than the shoulders. */
  headForward: number;
  /** Relative loss of the nose-to-shoulders height: the head sinks towards rounded shoulders. */
  rounded: number;
}

export interface PostureConfig {
  headForwardRatio: number;
  roundedShouldersDrop: number;
}

/**
 * Pure. Compares one frame with the personal baseline. The face is compared with the *shoulders*
 * (not with the baseline face size alone), so leaning the whole body closer is not read as a bad
 * head position: that is the distance check's job. Null when a needed landmark was not seen, and
 * while a hand is raised: an arm that goes up lifts its shoulder and hides part of the head, so the
 * numbers say "slouching" for someone who is drinking or scratching their nose (on the test recording,
 * 2026-11-11: 14 of 19 decisions with the hands at the face, 7 of 14 while drinking turned aside).
 * This is an approximation from a front camera, good enough for "you have been slouching".
 */
export function postureScore(m: Metrics, baseline: Baseline): PostureScore | null {
  if (m.handRaised) return null;
  const head = headSize(m, baseline);
  if (head === null || m.shoulderWidth === null || m.neckRatio === null) return null;
  if (m.shoulderWidth <= 0 || baseline.shoulderWidth <= 0 || baseline.neckRatio <= 0) return null;
  const faceToShoulders = head.now / m.shoulderWidth;
  const baselineFaceToShoulders = head.reference / baseline.shoulderWidth;
  return {
    headForward: faceToShoulders / baselineFaceToShoulders - 1,
    rounded: 1 - m.neckRatio / baseline.neckRatio,
  };
}

export function isPostureBad(score: PostureScore, config: PostureConfig): boolean {
  return score.headForward > config.headForwardRatio || score.rounded > config.roundedShouldersDrop;
}
