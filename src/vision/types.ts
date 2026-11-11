import type { Baseline } from "./posture";

/** Numbers derived from landmarks. No pixels ever leave the worker. */
export interface Metrics {
  /** A face or a body was found in the frame. */
  present: boolean;
  /** Distance between the pupils as a fraction of the frame width; null without a face. */
  eyeDistance: number | null;
  /** Distance between the ears (pose model) as a fraction of the frame width; null without a body. */
  headWidth: number | null;
  /** Distance between the shoulders as a fraction of the frame width; null without a body. */
  shoulderWidth: number | null;
  /** Angle of the line through the shoulders in degrees (0 = level); null without a body. */
  shoulderTiltDeg: number | null;
  /** Height of the nose above the shoulder line, in shoulder widths (the head sinking towards the shoulders makes it smaller); null without face-and-body landmarks. */
  neckRatio: number | null;
  /** A wrist is up at chest height or higher (drinking, a hand at the face, stretching). The posture is not judged then. */
  handRaised?: boolean;
  /** Dev-only debug window: the landmark coordinates (0-1 of the frame), only when asked for. Numbers, never pixels. */
  points?: DebugPoints;
  /** During a drink watch only: mouth, wrists, head size and the cups/glasses/bottles found. Numbers only. */
  drink?: DrinkCues;
}

export interface DebugPoints {
  pose: { x: number; y: number }[] | null;
  face: { x: number; y: number }[] | null;
}

/** Where the worker finds the MediaPipe code and the bundled models (all same-origin URLs). */
export interface WorkerUrls {
  bundle: string;
  wasmLoader: string;
  wasmBinary: string;
  poseModel: string;
  faceModel: string;
  objectModel: string;
  classifierModel: string;
}

export type WorkerRequest =
  | { type: "init"; urls: WorkerUrls }
  | { type: "frame"; id: number; bitmap: ImageBitmap; withPoints?: boolean; withDrink?: DrinkLook };

export type WorkerResponse =
  | { type: "ready" }
  | { type: "metrics"; id: number; metrics: Metrics }
  | { type: "error"; id: number | null; message: string };

/**
 * How hard the worker looks for a drink in a frame. `always`: the object detector runs on every
 * frame (a drink watch after a water reminder). `raised`: only on frames where a hand is up at the
 * head, which costs nothing the rest of the time (the regular windows of "Sempre attiva").
 */
export type DrinkLook = "always" | "raised";

export type { DrinkCues } from "./drink";
import type { DrinkCues } from "./drink";

/** What the backend grants for one window of camera time (the payload of `camera-window`). */
export interface Grant {
  id: number;
  max_ms: number;
  sample_interval_ms: number;
  sample_count: number | null;
  /** `calibration` windows feed the personal baseline; `monitoring` ones feed the posture, distance and presence checks. */
  purpose: "monitoring" | "calibration" | "drink";
  /** Also look for a drink in this window (a drink watch, or any regular window of "Sempre attiva"). */
  watch_drink: boolean;
}

/** What `get_vision_config` returns: the thresholds from guidelines.toml and the saved baseline (numbers only). */
export interface VisionConfig {
  samplesPerDecision: number;
  headForwardRatio: number;
  roundedShouldersDrop: number;
  tooCloseCm: number;
  assumedDistanceCm: number;
  calibrationSamples: number;
  calibrationMinValid: number;
  alwaysMaxMsPerFrame: number;
  baseline: Baseline | null;
}

/** What `camera_status` returns. */
export interface CameraStatus {
  mode: "off" | "sometimes" | "always";
  consent: boolean;
  available: boolean;
  active: boolean;
  /** A calibration (which is also the speed test) was asked for or is running. */
  testing: boolean;
  /** The mode the last speed test suggested; null until one has succeeded. */
  suggested: "sometimes" | "always" | null;
  /** Grows by one at each successful test since Buddy started. */
  tests_done: number;
}
