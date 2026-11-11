// The coral mascot as a parametric rig: a Pose (numbers + a few switches) becomes one SVG.
// The app tweens poses every animation frame (rig-player.ts); scripts/gen-sprites-coral.mjs uses
// the same code to write the static frames used by the guide and the settings page.
// No imports and only erasable TypeScript, so Node can run this file directly.

import type { MascotState } from "./sprite-set";

export type EyeKind = "open" | "wide" | "happy" | "closed" | "tired" | "strain";

export interface Pose {
  // Numbers: interpolated between keyframes.
  dy: number; // jump (negative = up)
  sx: number; // squash/stretch around the feet
  sy: number;
  tilt: number; // lean, degrees
  armLa: number; // arm angle, degrees (0 = right, 90 = down)
  armLl: number; // arm length
  armRa: number;
  armRl: number;
  footLx: number; // foot sideways offset and lift
  footLy: number;
  footRx: number;
  footRy: number;
  lookX: number; // gaze offset
  lookY: number;
  lid: number; // eye openness for "open"/"wide": 1 open, 0 shut (blink)
  flap: number; // headband bounce (it rides up and down a little while walking)
  spark: number; // sparkles size, 0 = hidden
  cupDx: number; // cup centre, measured from the near hand that holds it (only drawn when `cup` is on)
  cupDy: number;
  cupTilt: number;
  cupS: number; // cup size: 0 = not there yet, 1 = full size (it pops into the hand and out again)
  zLift: number; // how far the Zzz have floated up
  raise: number; // look-far hand: 0 resting, 1 flat over the brow
  shadow: number; // ground shadow: 1 standing, 0 gone (held in the air)
  // Switches: taken from the keyframe a segment starts from.
  eyes: EyeKind;
  band: boolean; // headband on
  cup: boolean;
  visor: boolean; // hand over the brow
  zzz: number; // 0-3
}

export const BASE: Pose = {
  dy: 0, sx: 1, sy: 1, tilt: 0,
  armLa: 150, armLl: 22, armRa: 30, armRl: 22,
  footLx: -6, footLy: 0, footRx: 6, footRy: 0,
  lookX: 0, lookY: 0, lid: 1, flap: 0, spark: 0,
  cupDx: 1, cupDy: -16, cupTilt: 0, cupS: 0, zLift: 0, raise: 0, shadow: 1,
  eyes: "open", band: false, cup: false, visor: false, zzz: 0,
};

export const NUMERIC_KEYS = [
  "dy", "sx", "sy", "tilt", "armLa", "armLl", "armRa", "armRl", "footLx", "footLy", "footRx", "footRy",
  "lookX", "lookY", "lid", "flap", "spark", "cupDx", "cupDy", "cupTilt", "cupS", "zLift", "raise", "shadow",
] as const;

const C = {
  body: "#f36b55", // coral, leaning orange
  white: "#ffffff",
  shadow: "rgba(60,20,10,0.16)",
};

export const VIEW_W = 200;
export const VIEW_H = 220;
const GROUND = 206;
const r = (n: number): number => Math.round(n * 10) / 10;
const rad = (deg: number): number => (deg * Math.PI) / 180;
const SHOULDER_L: [number, number] = [52, 130];
const SHOULDER_R: [number, number] = [148, 126];
const EYE_L: [number, number] = [88, 110];
const EYE_R: [number, number] = [117, 110];

function armEnd([x, y]: [number, number], angle: number, len: number): [number, number] {
  return [x + Math.cos(rad(angle)) * len, y + Math.sin(rad(angle)) * len];
}

function limb(from: [number, number], angle: number, len: number): string {
  const [ex, ey] = armEnd(from, angle, len);
  return (
    `<line x1="${from[0]}" y1="${from[1]}" x2="${r(ex)}" y2="${r(ey)}" stroke="${C.body}" stroke-width="24" stroke-linecap="round"/>` +
    `<circle cx="${r(ex)}" cy="${r(ey)}" r="14" fill="${C.body}"/>`
  );
}

function foot(hipX: number, dx: number, lift: number, tilt: number): string {
  const cx = hipX + dx;
  const cy = GROUND - 12 - lift;
  return (
    `<line x1="${hipX}" y1="166" x2="${r(cx)}" y2="${r(cy)}" stroke="${C.body}" stroke-width="26" stroke-linecap="round"/>` +
    `<ellipse cx="${r(cx)}" cy="${r(cy)}" rx="23" ry="14" transform="rotate(${tilt} ${r(cx)} ${r(cy)})" fill="${C.body}"/>`
  );
}

function eye(kind: EyeKind, [x0, y0]: [number, number], p: Pose, side: -1 | 1): string {
  const x = x0 + p.lookX;
  const y = y0 + p.lookY;
  const s = `stroke="${C.white}" stroke-width="5" stroke-linecap="round" fill="none"`;
  if (kind === "open" || kind === "wide") {
    const w = kind === "wide" ? 13 : 11;
    const h = (kind === "wide" ? 26 : 22) * Math.max(0, Math.min(1, p.lid));
    // Nearly shut: a short line instead of a squashed pill.
    if (h < 4) return `<path d="M${r(x - 6)} ${r(y + 2)} H${r(x + 6)}" ${s}/>`;
    return `<rect x="${r(x - w / 2)}" y="${r(y - h / 2)}" width="${w}" height="${r(h)}" rx="${r(Math.min(w, h) / 2)}" fill="${C.white}"/>`;
  }
  if (kind === "happy") return `<path d="M${r(x - 8)} ${r(y + 4)} Q${r(x)} ${r(y - 9)} ${r(x + 8)} ${r(y + 4)}" ${s}/>`;
  // Straining: ">" on the left eye, "<" on the right.
  if (kind === "strain") return `<path d="M${r(x + 6 * side)} ${r(y - 7)} L${r(x - 5 * side)} ${r(y)} L${r(x + 6 * side)} ${r(y + 7)}" ${s} stroke-linejoin="round"/>`;
  if (kind === "closed") return `<path d="M${r(x - 8)} ${r(y - 1)} Q${r(x)} ${r(y + 9)} ${r(x + 8)} ${r(y - 1)}" ${s}/>`;
  // tired: lower half of the pill under a sad brow (inner end higher).
  return (
    `<path d="M${r(x - 5.5)} ${r(y)} H${r(x + 5.5)} V${r(y + 5)} A5.5 5.5 0 0 1 ${r(x - 5.5)} ${r(y + 5)} Z" fill="${C.white}"/>` +
    `<path d="M${r(x - 8)} ${r(y - 2 - side * 2)} L${r(x + 8)} ${r(y - 2 + side * 2)}" ${s} stroke-width="4"/>`
  );
}

// A sweatband wrapped round the head: one curved white stripe, low on the far side and rising
// towards the near one, clipped to the head so it follows the silhouette.
function headband(flap: number): string {
  const lift = flap * 0.4;
  return (
    `<g clip-path="url(#coral-head)"><path d="M30 ${r(107 + lift)} Q84 ${r(74 + lift)} 172 ${r(64 + lift)}" ` +
    `stroke="${C.white}" stroke-width="12" stroke-linecap="butt" fill="none"/></g>`
  );
}

function sparkles(x: number, y: number, s: number): string {
  const st = `stroke="${C.body}" stroke-width="6" stroke-linecap="round"`;
  return (
    `<g transform="translate(${x} ${y}) scale(${r(s * 100) / 100})">` +
    `<line x1="0" y1="-2" x2="6" y2="-16" ${st}/><line x1="8" y1="8" x2="22" y2="-2" ${st}/></g>`
  );
}

function zzz(count: number, lift: number): string {
  const z = (x: number, y: number, k: number): string =>
    `<path d="M${x} ${r(y - lift)} h${r(8 * k)} l${r(-8 * k)} ${r(9 * k)} h${r(8 * k)}" stroke="${C.body}" stroke-width="${r(4 * Math.sqrt(k))}" stroke-linecap="round" stroke-linejoin="round" fill="none"/>`;
  return [z(150, 62, 0.9), z(164, 44, 1.15), z(180, 22, 1.4)].slice(0, count).join("");
}

function cup(x: number, y: number, tilt: number, size: number): string {
  if (size < 0.05) return "";
  const s = r(Math.min(1, size) * 100) / 100;
  return (
    `<g transform="translate(${r(x)} ${r(y)}) rotate(${r(tilt)}) scale(${s}) translate(${r(-x)} ${r(-y)})">` +
    `<path d="M${r(x - 12)} ${r(y - 15)} L${r(x + 12)} ${r(y - 15)} L${r(x + 9)} ${r(y + 15)} Q${r(x)} ${r(y + 18)} ${r(x - 9)} ${r(y + 15)} Z" fill="${C.white}"/>` +
    `<path d="M${r(x - 10)} ${r(y - 9)} H${r(x + 10)}" stroke="${C.body}" stroke-width="2.5" stroke-linecap="round"/></g>`
  );
}

// The near hand drawn over a held object. A thin white rim, only where it lies on the body,
// keeps it readable there; against the desktop it has no outline.
function edgedHand(angle: number, len: number): string {
  const [x, y] = armEnd(SHOULDER_R, angle, len);
  return `<g clip-path="url(#coral-head)"><circle cx="${r(x)}" cy="${r(y)}" r="15.5" fill="${C.white}"/></g><circle cx="${r(x)}" cy="${r(y)}" r="13" fill="${C.body}"/>`;
}

// The cup rides on the near hand: wherever the arm goes, the cup goes with it.
function heldCup(p: Pose): string {
  const [hx, hy] = armEnd(SHOULDER_R, p.armRa, p.armRl);
  return cup(hx + p.cupDx, hy + p.cupDy, p.cupTilt, p.cupS);
}

// "Look far": the near hand goes up and lies flat on the brow, like a visor. The arm stays short:
// it runs along the body's edge, so only the hand shows, poking out past the head.
// `raise` (0-1) lifts it from the resting hand, so the gesture is visibly made.
const lerp = (a: number, b: number, t: number): number => a + (b - a) * t;
const clamp01 = (t: number): number => Math.max(0, Math.min(1, t));
const HAND_REST = armEnd(SHOULDER_R, 30, 22);
const HAND_BROW: [number, number] = [147, 85];

function visorHand(raise: number): { x: number; y: number; rx: number; ry: number; rot: number } {
  const t = clamp01(raise);
  return { x: lerp(HAND_REST[0], HAND_BROW[0], t), y: lerp(HAND_REST[1], HAND_BROW[1], t), rx: lerp(14, 23, t), ry: lerp(14, 13, t), rot: lerp(0, -10, t) };
}

// The arm, drawn behind the body. Raised, it bows out a little past the body's edge, so the side
// of the body swells up into the hand instead of the hand floating on the head.
function visorBack(raise: number): string {
  const t = clamp01(raise);
  const h = visorHand(raise);
  const bowX = lerp((SHOULDER_R[0] + h.x) / 2, 172, t);
  const bowY = lerp((SHOULDER_R[1] + h.y) / 2, 108, t);
  return `<path d="M${SHOULDER_R[0]} ${SHOULDER_R[1]} Q${r(bowX)} ${r(bowY)} ${r(h.x)} ${r(h.y)}" stroke="${C.body}" stroke-width="21" stroke-linecap="round" fill="none"/>`;
}

// The flat hand, drawn over the face, and a white crease under it (only on the body, never
// against the desktop) so it reads as a hand resting on the brow.
function visorFront(raise: number): string {
  const t = clamp01(raise);
  const h = visorHand(raise);
  const hand = `<ellipse cx="${r(h.x)}" cy="${r(h.y)}" rx="${r(h.rx)}" ry="${r(h.ry)}" transform="rotate(${r(h.rot)} ${r(h.x)} ${r(h.y)})" fill="${C.body}"/>`;
  if (t < 0.5) return hand;
  // The lower-left part of the hand's outline, as a short stroke.
  const points: string[] = [];
  for (let deg = 55; deg <= 185; deg += 13) {
    const cos = Math.cos(rad(deg)) * (h.rx + 1);
    const sin = Math.sin(rad(deg)) * (h.ry + 1);
    points.push(`${r(h.x + cos * Math.cos(rad(h.rot)) - sin * Math.sin(rad(h.rot)))} ${r(h.y + cos * Math.sin(rad(h.rot)) + sin * Math.cos(rad(h.rot)))}`);
  }
  const crease = `<g clip-path="url(#coral-head)"><path d="M${points.join(" L")}" stroke="${C.white}" stroke-width="3" stroke-linecap="round" stroke-linejoin="round" fill="none" opacity="${r((t - 0.5) * 2)}"/></g>`;
  return hand + crease;
}

/** The inner markup of one frame (no <svg> wrapper), so the player can reuse its root element. */
export function renderInner(p: Pose): string {
  const lift = Math.max(0, -p.dy);
  const sh = Math.max(0.55, 1 - lift / 40);
  const shadow = p.shadow > 0.02 ? `<ellipse cx="100" cy="${GROUND + 4}" rx="${r(58 * sh)}" ry="${r(7 * sh)}" fill="${C.shadow}" opacity="${r(Math.min(1, p.shadow))}"/>` : "";
  const squash = `translate(100 ${GROUND}) scale(${r(p.sx * 1000) / 1000} ${r(p.sy * 1000) / 1000}) rotate(${r(p.tilt)}) translate(-100 ${-GROUND})`;
  const front =
    (p.cup ? heldCup(p) + edgedHand(p.armRa, p.armRl) : "") +
    (p.visor ? visorFront(p.raise) : "") +
    (p.spark > 0.05 ? sparkles(170, 48, p.spark) : "") +
    (p.zzz > 0 ? zzz(p.zzz, p.zLift) : "");
  const inner =
    limb(SHOULDER_L, p.armLa, p.armLl) +
    foot(80, p.footLx, p.footLy, -8) +
    foot(120, p.footRx, p.footRy, 8) +
    (p.visor ? visorBack(p.raise) : limb(SHOULDER_R, p.armRa, p.armRl)) +
    `<ellipse cx="100" cy="118" rx="62" ry="58" fill="${C.body}"/>` +
    (p.band ? headband(p.flap) : "") +
    eye(p.eyes, EYE_L, p, -1) +
    eye(p.eyes, EYE_R, p, 1) +
    front;
  return (
    `<defs><clipPath id="coral-head"><ellipse cx="100" cy="118" rx="62" ry="58"/></clipPath></defs>` +
    shadow +
    `<g transform="translate(0 ${r(p.dy)})"><g transform="${squash}">${inner}</g></g>`
  );
}

export function renderSvg(p: Pose): string {
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${VIEW_W} ${VIEW_H}" width="${VIEW_W}" height="${VIEW_H}">${renderInner(p)}</svg>`;
}

export function pose(over: Partial<Pose>): Pose {
  return { ...BASE, ...over };
}

/** Linear blend of the numbers; switches come from `a`. */
export function blend(a: Pose, b: Pose, t: number): Pose {
  const out: Pose = { ...a };
  for (const k of NUMERIC_KEYS) out[k] = a[k] + (b[k] - a[k]) * t;
  return out;
}

// ---- Clips ----------------------------------------------------------------------------------

/** One keyframe: the pose reached at its start, and how long the move to the next key takes. */
export interface Key {
  pose: Pose;
  ms: number;
}

export interface Clip {
  /** Played once at the start (e.g. raising the hand), then `keys` loop. Its last key blends into keys[0]. */
  intro?: Key[];
  keys: Key[];
  /** One-shot clips play their keys this many times, then go back to idle. */
  repeat: number;
}

const k = (ms: number, over: Partial<Pose>): Key => ({ pose: pose(over), ms });

const idleBreathIn = { sx: 1.02, sy: 0.975, armLa: 146, armRa: 34 };
const band = { band: true, tilt: 3 };
const visorPose = { visor: true, raise: 1, lookY: 3 };
// Stretching: both arms up in a "Y", then a lean to each side with the arms still up.
const reach = { band: true, eyes: "closed" as EyeKind, sx: 0.98, sy: 1.05, armLa: -130, armLl: 40, armRa: -50, armRl: 40, footLx: -9, footRx: 9 };
const bendL = { ...reach, eyes: "happy" as EyeKind, sy: 1.02, tilt: -8, armLa: -138, armLl: 30, armRa: -62, armRl: 44, flap: 3 };
const bendR = { ...reach, eyes: "happy" as EyeKind, sy: 1.02, tilt: 8, armLa: -118, armLl: 44, armRa: -42, armRl: 30, flap: -3 };

// Shoulder rolls: the character has no shoulders, so the hands low at its sides trace a small
// circle (the shoulder joint going round) while the body bobs. Arms mirror each other; backwards
// goes up, out, down, in; forwards goes the same circle the other way round.
const shoulderPhase = {
  up: { armLa: 200, armLl: 26, armRa: -20, armRl: 26, dy: -3, sy: 1.02 },
  out: { armLa: 172, armLl: 30, armRa: 8, armRl: 30, dy: -1, sx: 1.03, sy: 0.995 },
  down: { armLa: 138, armLl: 22, armRa: 42, armRl: 22, dy: 0, sy: 0.98 },
  in: { armLa: 118, armLl: 18, armRa: 62, armRl: 18, dy: -1, sx: 0.98, sy: 1.01 },
};
const shoulderKey = (phase: keyof typeof shoulderPhase, ms = 650): Key => k(ms, { band: true, eyes: "open", ...shoulderPhase[phase] });
const rollBack = (["up", "out", "down", "in"] as const).map((phase) => shoulderKey(phase));
const rollForward = (["up", "in", "down", "out"] as const).map((phase) => shoulderKey(phase));

// Neck tilts: the whole body is the head, so it leans over to one side, holds, comes back
// upright, then leans the other way. Arms hang loose and swing a little against the lean.
const neckPose = (tilt: number): Partial<Pose> => ({
  band: true, eyes: "closed", tilt, sy: 1.01,
  armLa: 150 - tilt * 1.2, armRa: 30 - tilt * 1.2, flap: -tilt * 0.3,
});

// Wrist work: arms held out to the sides at mid height, the body still. Hands first open and
// close (the arms shorten and lengthen a little), then circle (angle and length wobble a
// quarter turn apart), both arms mirroring each other. Fast and small on purpose.
const wristsOut = { band: true, eyes: "open" as EyeKind, armLa: 172, armLl: 34, armRa: 8, armRl: 34 };
const wristCircle = [0, 90, 180, 270].map((deg) => {
  const a = (deg * Math.PI) / 180;
  const angle = 172 + 9 * Math.cos(a);
  const len = 33 + 3 * Math.sin(a);
  return k(170, { ...wristsOut, armLa: angle, armLl: len, armRa: 180 - angle, armRl: len });
});
const wristFlaps = [28, 36, 28, 36, 28, 36].map((len) => k(230, { ...wristsOut, armLl: len, armRl: len }));

const sleepy = { eyes: "closed" as EyeKind, armLa: 120, armLl: 20, armRa: 60, armRl: 20 };
// Drinking: the cup is in the hand from the start. `atSide`: held out at the side; `atMouth`: brought under the eyes.
const atSide = { cup: true, cupS: 1, armRa: 24, armRl: 26, cupDx: 1, cupDy: -16 };
const atMouth = { cup: true, cupS: 1, armRa: 162, armRl: 30, cupDx: -13, cupDy: 8 };
const sipping = { ...atMouth, eyes: "closed" as EyeKind, tilt: -4, sy: 1.01, armRa: 166, cupDy: 6, cupTilt: -30 };

export const CLIPS: Record<MascotState, Clip> = {
  // Slow breathing, a blink now and then.
  idle: {
    repeat: 1,
    keys: [
      k(1300, {}),
      k(1300, idleBreathIn),
      k(1300, {}),
      k(1100, idleBreathIn),
      k(90, {}),
      k(110, { lid: 0 }),
      k(200, {}),
    ],
  },
  walk: {
    repeat: 3,
    keys: [
      k(170, { ...band, dy: -4, footLx: -14, footLy: 6, footRx: 12, armLa: 115, armRa: 10, flap: -6 }),
      k(170, { ...band, footLx: -6, footRx: 6, footRy: 3, armLa: 140, armRa: 30, flap: 4 }),
      k(170, { ...band, dy: -4, footLx: 10, footRx: -10, footRy: 8, armLa: 175, armRa: 60, flap: -6 }),
      k(170, { ...band, footLx: -4, footLy: 3, footRx: 8, armLa: 150, armRa: 35, flap: 4 }),
    ],
  },
  wave: {
    repeat: 3,
    keys: [
      k(220, { eyes: "happy", armRa: -50, armRl: 40, spark: 1 }),
      k(220, { eyes: "happy", armRa: -22, armRl: 40, spark: 1.15 }),
      k(220, { eyes: "happy", armRa: -50, armRl: 40, spark: 1 }),
      k(220, { eyes: "happy", armRa: -76, armRl: 40, spark: 0.9 }),
    ],
  },
  // A cup pops into the hand at the side, the hand carries it to the mouth, a sip with the eyes
  // shut, then the hand takes it back down and the cup pops away.
  drink: {
    repeat: 1,
    keys: [
      k(380, { ...atSide, lookX: 4, lookY: 2 }),
      k(520, { ...atSide, lookX: 4, lookY: 2 }),
      k(260, { ...atMouth, eyes: "happy" }),
      k(900, sipping),
      k(420, sipping),
      k(480, { ...atMouth, eyes: "happy", cupTilt: -6 }),
      k(380, { ...atSide, eyes: "happy", spark: 0.8 }),
      k(160, { ...atSide, eyes: "happy", spark: 0.8 }),
      // Last key: its short move back towards the first key is never seen, the clip ends here.
      k(20, { ...atSide, eyes: "happy", cupS: 0 }),
    ],
  },
  stretch: {
    repeat: 1,
    keys: [
      k(700, { ...reach, spark: 0.9 }),
      k(600, { ...reach, spark: 0.9 }),
      k(800, bendL),
      k(700, bendL),
      k(700, reach),
      k(800, bendR),
      k(700, bendR),
    ],
  },
  // The three exercise-specific stretches (the original `stretch` above is the back stretch).
  // Two slow rolls backwards, then two forwards.
  stretch_shoulders: {
    repeat: 1,
    keys: [...rollBack, ...rollBack, ...rollForward, ...rollForward],
  },
  // Lean to one side, hold, back to upright, lean to the other side, hold, back.
  stretch_neck: {
    repeat: 1,
    keys: [
      k(1000, neckPose(0)),
      k(2200, neckPose(11)),
      k(2200, neckPose(11)),
      k(1800, neckPose(0)),
      k(1000, neckPose(0)),
      k(2200, neckPose(-11)),
      k(2200, neckPose(-11)),
      k(1800, neckPose(0)),
    ],
  },
  // Arms come out to the sides once, then: hands open and close, hands circle, repeat.
  stretch_wrists: {
    repeat: 1,
    intro: [k(450, { band: true }), k(450, wristsOut)],
    keys: [...wristFlaps, ...wristCircle, ...wristCircle, ...wristCircle, ...wristCircle],
  },
  // Raise the hand to the brow, then scan the horizon left and right.
  look_far: {
    repeat: 2,
    intro: [
      k(380, { visor: true, raise: 0 }),
      k(260, { ...visorPose, spark: 0.8 }),
    ],
    keys: [
      k(900, { ...visorPose, lookX: -4, tilt: -3 }),
      k(500, { ...visorPose, lookX: -4, tilt: -3 }),
      k(900, { ...visorPose, lookX: 4, tilt: 3 }),
      k(500, { ...visorPose, lookX: 4, tilt: 3 }),
    ],
  },
  sad: {
    repeat: 2,
    keys: [
      k(900, { eyes: "tired", sx: 1.03, sy: 0.96, armLa: 115, armRa: 65 }),
      k(900, { eyes: "tired", sx: 1.04, sy: 0.95, armLa: 112, armRa: 68, lookY: 2 }),
    ],
  },
  happy: {
    repeat: 2,
    keys: [
      k(160, { eyes: "happy", sx: 1.06, sy: 0.93, armLa: -150, armLl: 26, armRa: -30, armRl: 26 }),
      k(220, { eyes: "happy", dy: -16, sy: 1.04, armLa: -125, armLl: 30, armRa: -55, armRl: 30, footLx: -8, footRx: 8, spark: 1.1 }),
      k(180, { eyes: "happy", dy: -7, armLa: -140, armLl: 28, armRa: -40, armRl: 28, spark: 0.6 }),
    ],
  },
  sleep: {
    repeat: 1,
    keys: [
      k(1400, { ...sleepy, sx: 1.04, sy: 0.95, zzz: 1, zLift: 0 }),
      k(1400, { ...sleepy, sx: 1.02, sy: 0.97, zzz: 2, zLift: 3 }),
      k(1400, { ...sleepy, sx: 1.04, sy: 0.95, zzz: 3, zLift: 6 }),
    ],
  },
};

// ---- Held by the cursor ---------------------------------------------------------------------

/** How the mascot hangs while the user carries it around; rig-player.ts keeps these numbers moving. */
export interface Hang {
  /** Legs and arms trailing sideways: -1 (thrown left) to 1 (thrown right), 0 hanging straight. */
  swing: number;
  /** Trailing up or down: 1 = legs tucked up (falling), -1 = stretched down (pulled up). */
  bob: number;
  /** How hard it is being pushed against a screen edge, per axis: -1 to 1 (sign = which edge). */
  pushX: number;
  pushY: number;
  /** Running angle (radians) of the pedalling feet while it pushes back. */
  phase: number;
  /** Just picked up: wide eyes for a moment. */
  startled: boolean;
}

/** The pose `p` as it looks dangling from the cursor: no ground, limbs trailing, bracing against an edge. */
export function hangPose(p: Pose, h: Hang): Pose {
  const push = Math.min(1, Math.hypot(h.pushX, h.pushY));
  const pedal = Math.sin(h.phase) * 11 * push;
  const out: Pose = {
    ...p,
    shadow: 0,
    dy: 0,
    zzz: 0,
    eyes: push > 0.35 ? "strain" : h.startled ? "wide" : p.eyes === "closed" ? "open" : p.eyes,
    lid: 1,
    // Squeezed against the edge it pushes on, stretched a little by its own weight otherwise.
    sx: 1 - 0.09 * Math.abs(h.pushX) + 0.05 * Math.abs(h.pushY),
    sy: 1.03 - 0.04 * h.bob - 0.09 * Math.abs(h.pushY) + 0.05 * Math.abs(h.pushX),
    tilt: -h.swing * 6 + h.pushX * 9 + Math.sin(h.phase * 2.3) * 1.5 * push,
    footLx: -5 + h.swing * 16 + pedal,
    footRx: 5 + h.swing * 16 - pedal,
    footLy: -4 + Math.abs(h.swing) * 5 + h.bob * 7 + Math.max(0, Math.cos(h.phase)) * 7 * push,
    footRy: -4 + Math.abs(h.swing) * 5 + h.bob * 7 + Math.max(0, -Math.cos(h.phase)) * 7 * push,
    lookX: h.pushX * 3,
    lookY: h.pushY * 2,
  };
  if (!p.cup && !p.visor) {
    // Arms trail like the legs; the one on the side of the edge reaches out to brace against it.
    out.armLa = 150 - h.swing * 28 + Math.max(0, -h.pushX) * 35 - h.bob * 15;
    out.armRa = 30 - h.swing * 28 - Math.max(0, h.pushX) * 35 + h.bob * 15;
    out.armLl = 22 + Math.max(0, -h.pushX) * 8;
    out.armRl = 22 + Math.max(0, h.pushX) * 8;
  }
  return out;
}
