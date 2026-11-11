import { median } from "./calibration";
import { estimateDistanceCm, isTooClose } from "./distance";
import { isPostureBad, postureScore, type Baseline } from "./posture";
import type { Metrics } from "./types";

/** Thresholds, all read from guidelines.toml by the backend (this file holds no health values). */
export interface DecisionConfig {
  headForwardRatio: number;
  roundedShouldersDrop: number;
  /** Closer than this (centimetres, already with its margin) counts as "troppo vicino". */
  tooCloseCm: number;
  /** How far the user is assumed to sit while calibrating. */
  assumedDistanceCm: number;
}

/** What one group of samples says. A null means "could not tell", which raises no reminder. */
export interface Decision {
  present: boolean;
  postureBad: boolean | null;
  tooClose: boolean | null;
  distanceCm: number | null;
}

/** Pure. True when strictly more than half of the flags are true. */
export function majority(flags: boolean[]): boolean {
  return flags.filter(Boolean).length * 2 > flags.length;
}

/** The majority of the flags that exist, or null if fewer than two samples could judge (one sample alone is not a majority). */
function voted(flags: (boolean | null)[]): boolean | null {
  const seen = flags.filter((f): f is boolean => f !== null);
  return seen.length < 2 ? null : majority(seen);
}

/**
 * Pure. Decides from a group of samples (3 per decision, spec section 6). Posture and distance go
 * by majority, so one isolated movement raises no alarm. Presence does not: one sample that sees
 * someone is enough, because a false "away" while the user reads restarts their counters, while the
 * models often miss a sitting user in a single frame (the first real test: isolated "away" every few
 * seconds). Without a calibration, or with nobody there, posture and distance stay null.
 */
export function decide(samples: Metrics[], baseline: Baseline | null, config: DecisionConfig): Decision {
  const present = samples.some((s) => s.present);
  const none: Decision = { present, postureBad: null, tooClose: null, distanceCm: null };
  if (!present || baseline === null) return none;

  const scores = samples.map((s) => postureScore(s, baseline));
  const distances = samples.map((s) => estimateDistanceCm(s, baseline, config.assumedDistanceCm));
  return {
    present,
    postureBad: voted(scores.map((s) => (s === null ? null : isPostureBad(s, config)))),
    tooClose: voted(distances.map((d) => (d === null ? null : isTooClose(d, config.tooCloseCm)))),
    distanceCm: median(distances.filter((d): d is number => d !== null)),
  };
}
