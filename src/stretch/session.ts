import type { MascotState } from "../mascot/sprite-set";

/** One stretch, as read from exercises.toml by the backend. */
export interface Exercise {
  name: string;
  instructions: string;
  seconds: number;
  /** Which mascot animation fits it; the backend always sends one, but unknown words are tolerated. */
  animation?: string;
}

/** What the mascot plays for an exercise. Anything missing or unknown is the original back stretch. */
export function animationFor(exercise: Pick<Exercise, "animation">): MascotState {
  switch (exercise.animation) {
    case "shoulders":
      return "stretch_shoulders";
    case "neck":
      return "stretch_neck";
    case "wrists":
      return "stretch_wrists";
    default:
      return "stretch";
  }
}

/** Where a guided session is at a given moment. */
export interface Position {
  /** Zero-based index of the current exercise. */
  index: number;
  exercise: Exercise;
  /** Seconds left in the current exercise. */
  exerciseRemaining: number;
  /** Seconds left in the whole sequence. */
  totalRemaining: number;
  finished: boolean;
}

/** Pure: where the sequence is `elapsedSec` seconds after it started. Past the end it stays on the last exercise, finished. */
export function positionAt(exercises: Exercise[], elapsedSec: number): Position {
  const total = exercises.reduce((sum, e) => sum + e.seconds, 0);
  let start = 0;
  for (const [index, exercise] of exercises.entries()) {
    const end = start + exercise.seconds;
    if (elapsedSec < end) {
      return { index, exercise, exerciseRemaining: end - elapsedSec, totalRemaining: total - elapsedSec, finished: false };
    }
    start = end;
  }
  const last = exercises.length - 1;
  return { index: last, exercise: exercises[last], exerciseRemaining: 0, totalRemaining: 0, finished: true };
}

/** "0:07" style clock, rounding up so the display never shows 0:00 before the end. */
export function formatClock(seconds: number): string {
  const whole = Math.max(0, Math.ceil(seconds));
  return `${Math.floor(whole / 60)}:${String(whole % 60).padStart(2, "0")}`;
}

/**
 * Runs the sequence from `startSec`, calling `onUpdate` several times a second and `onDone` once at
 * the end. Returns a function that stops it (after which neither callback runs).
 */
export function runSequence(
  exercises: Exercise[],
  startSec: number,
  onUpdate: (position: Position) => void,
  onDone: () => void,
): () => void {
  const startedAt = performance.now() - startSec * 1000;
  let timer: number | undefined;
  const step = (): void => {
    const position = positionAt(exercises, (performance.now() - startedAt) / 1000);
    onUpdate(position);
    if (position.finished) {
      window.clearInterval(timer);
      onDone();
    }
  };
  timer = window.setInterval(step, 250);
  step();
  return () => window.clearInterval(timer);
}
