// "Ti ho visto bere": decides from numbers only (no pixels) whether a frame shows someone drinking,
// and when enough such frames have been seen. No trained "drinking" model: a pretrained object
// detector finds cups, glasses and bottles, the pose and face models find the mouth and the
// wrists, simple geometry joins them, and a pretrained image classifier that names what the crop
// around the mouth shows gives a second opinion. Pure, so every rule is covered by unit tests.

/** A point in frame coordinates: x and y each from 0 to 1 (of the frame's width and height). */
export interface Point {
  x: number;
  y: number;
}

/** A cup, glass or bottle found by the object detector. `x`/`y` is the top-left corner; all values 0-1 of the frame. */
export interface DrinkObject {
  label: string;
  score: number;
  x: number;
  y: number;
  w: number;
  h: number;
}

/** What one frame says that matters for drinking. Sent by the worker during a drink watch. */
export interface DrinkCues {
  /** Frame width / height: a length of 1 frame width is `aspect` frame heights. */
  aspect: number;
  /** Middle of the mouth; null if neither the pose nor the face model found it. */
  mouth: Point | null;
  /** Width of the head (ear to ear) as a fraction of the frame width: the yardstick of every margin below. */
  headWidth: number | null;
  /** Wrists the pose model is reasonably sure of (none when the hands are out of the frame). */
  wrists: Point[];
  /** Height of the shoulder line; null without shoulders. */
  shoulderY: number | null;
  /** A wrist is above the shoulder line (even one the pose model is not sure of). */
  handUp?: boolean;
  /**
   * How sure the image classifier is that the crop around the mouth shows a bottle, a cup or a glass
   * (0 to 1); null or missing when the classifier did not run, and then it has no say.
   */
  vessel?: number | null;
  objects: DrinkObject[];
}

/** The detector's tuning, in head widths. Not health values: they decide what a sip looks like. */
export const DRINK_TUNING = {
  /** The object's box, grown by this much on every side, must contain the mouth. */
  nearMouth: 1.0,
  /** A wrist must lie within the object's box grown by this much (the hand holds it). */
  heldBy: 0.9,
  /**
   * The classifier's vote on the geometry: an object at the mouth counts only if the classifier sees
   * a vessel at least this surely. On the test recording (2026-11-11) it removed the one false drink
   * (leaning towards the screen) and kept all five real ones for any value from 0.02 to 0.05.
   */
  vesselVote: 0.03,
  /**
   * The classifier alone: this sure of a vessel, with a hand above the shoulders, is a drinking frame
   * even when the detector finds no object (a cup tipped at the camera hides its own shape). On the
   * same recording: 0.24-0.82 at best in the drinking scenes, at most 0.05 in all the others.
   */
  vesselAlone: 0.15,
  /** Frames that look like drinking needed within `withinMs` before the drink counts. */
  minFrames: 2,
  withinMs: 6000,
} as const;

function grown(o: DrinkObject, marginWidths: number, aspect: number): { left: number; right: number; top: number; bottom: number } {
  // A margin of L frame widths is L * aspect frame heights.
  const my = marginWidths * aspect;
  return { left: o.x - marginWidths, right: o.x + o.w + marginWidths, top: o.y - my, bottom: o.y + o.h + my };
}

function inside(p: Point, box: { left: number; right: number; top: number; bottom: number }): boolean {
  return p.x >= box.left && p.x <= box.right && p.y >= box.top && p.y <= box.bottom;
}

/**
 * Pure. True in two cases. One: a cup, glass or bottle is at the mouth, raised above the shoulders
 * and held by a hand, and the classifier (when it ran) does not say there is no vessel. A bottle
 * standing on the desk in front of the face is not at shoulder height; a hand at the chin without an
 * object is no drink. With the wrists out of the frame the "held" test is skipped. Two: the
 * classifier is sure it sees a vessel around the mouth while a hand is above the shoulders.
 */
export function isDrinkingFrame(c: DrinkCues, tuning = DRINK_TUNING): boolean {
  const vessel = c.vessel ?? null;
  const byObject = drinkChecks(c, tuning).some((t) => t.near && t.raised && t.held) && (vessel === null || vessel >= tuning.vesselVote);
  const byVessel = vessel !== null && vessel >= tuning.vesselAlone && c.handUp === true;
  return byObject || byVessel;
}

/** Pure. The three tests of `isDrinkingFrame` for every object of the frame, in order (all false without a mouth or a head width). */
export function drinkChecks(c: DrinkCues, tuning = DRINK_TUNING): { near: boolean; raised: boolean; held: boolean }[] {
  const { mouth, headWidth } = c;
  if (!mouth || !headWidth || headWidth <= 0) return c.objects.map(() => ({ near: false, raised: false, held: false }));
  return c.objects.map((o) => ({
    near: inside(mouth, grown(o, tuning.nearMouth * headWidth, c.aspect)),
    raised: c.shoulderY === null || o.y < c.shoulderY,
    held: c.wrists.length === 0 || c.wrists.some((w) => inside(w, grown(o, tuning.heldBy * headWidth, c.aspect))),
  }));
}

export interface DrinkWatcher {
  /**
   * One analysed frame at time `atMs`. Returns true once per episode of drinking: when the drink counts.
   * Further drinking frames stay quiet until no drinking frame has come for longer than `withinMs`;
   * then the watcher is ready again and the next drink needs `minFrames` fresh frames.
   */
  add(drinking: boolean, atMs: number): boolean;
}

/** Counts drinking frames in a sliding time window, so one odd frame is not a drink. */
export function createDrinkWatcher(tuning = DRINK_TUNING): DrinkWatcher {
  let hits: number[] = [];
  let seen = false;
  let lastDrinkAt = 0;
  return {
    add(drinking, atMs) {
      // Re-arm once no drinking frame has come for longer than the window: a new episode.
      if (seen && atMs - lastDrinkAt > tuning.withinMs) {
        seen = false;
        hits = [];
      }
      if (!drinking) return false;
      if (seen) {
        lastDrinkAt = atMs; // same episode still going on: stay quiet
        return false;
      }
      hits = [...hits.filter((t) => atMs - t <= tuning.withinMs), atMs];
      if (hits.length >= tuning.minFrames) {
        seen = true;
        lastDrinkAt = atMs;
        return true;
      }
      return false;
    },
  };
}
