// Plays a rig's clips at the display's refresh rate (60 fps or more): every animation frame it
// blends the two keyframes around the current time and redraws one inline SVG.
// requestAnimationFrame pauses by itself when the window is hidden, so a hidden mascot costs nothing.

import { blend, CLIPS, hangPose, renderInner, VIEW_H, VIEW_W, type Clip, type Hang, type Pose } from "./coral-rig";
import type { MascotState } from "./sprite-set";

/** How long a change of state blends from the current pose into the new clip. */
const TRANSITION_MS = 200;

/** How the window is moving while the user carries the mascot (CSS pixels; see drag.ts). */
export interface Carry {
  /** Speed of the window, pixels per second. */
  vx: number;
  vy: number;
  /** How far past a screen edge the cursor is pulling, pixels (0 when not against an edge). */
  pushX: number;
  pushY: number;
}

export interface Player {
  playState(state: MascotState, hold?: boolean): void;
  /** Called on every step of a drag, and with `null` when the mascot is put down. Optional: only rigs react. */
  carry?(motion: Carry | null): void;
  destroy(): void;
}

// The dangling limbs are a spring that chases "trail behind the motion": pulled fast they swing
// far, and when the hand stops they overshoot and wobble before hanging still.
const SPRING = 130; // stiffness: higher = faster wobble
const DAMPING = 7; // higher = settles sooner
const FULL_SWING_SPEED = 1400; // window speed (px/s) that throws the legs all the way
const FULL_PUSH_PX = 45; // pull past an edge (px) that counts as pushing with full force
const PUSH_DEADZONE_PX = 6; // below this the edge is only being touched
const STARTLED_MS = 450;
const PUT_DOWN_MS = 220;

const clamp = (v: number, lo: number, hi: number): number => Math.max(lo, Math.min(hi, v));

/** Pull past an edge, in pixels, as a force from -1 to 1. */
function pushForce(px: number): number {
  const over = Math.abs(px) - PUSH_DEADZONE_PX;
  return over <= 0 ? 0 : Math.sign(px) * Math.min(1, over / FULL_PUSH_PX);
}

// Ease in and out, so moves start and stop softly instead of at constant speed.
const ease = (t: number): number => t * t * (3 - 2 * t);

const sumMs = (keys: { ms: number }[]): number => keys.reduce((sum, key) => sum + key.ms, 0);

function poseAt(clip: Clip, elapsed: number): Pose {
  const intro = clip.intro ?? [];
  const introMs = sumMs(intro);
  // First the intro, once; its last key blends into the first looping key.
  if (elapsed < introMs) {
    let t = elapsed;
    for (let i = 0; i < intro.length; i++) {
      if (t < intro[i].ms) {
        const next = i + 1 < intro.length ? intro[i + 1] : clip.keys[0];
        return blend(intro[i].pose, next.pose, ease(t / intro[i].ms));
      }
      t -= intro[i].ms;
    }
  }
  const total = sumMs(clip.keys);
  let t = (elapsed - introMs) % total;
  for (let i = 0; i < clip.keys.length; i++) {
    const key = clip.keys[i];
    if (t < key.ms) {
      const next = clip.keys[(i + 1) % clip.keys.length];
      return blend(key.pose, next.pose, ease(t / key.ms));
    }
    t -= key.ms;
  }
  return clip.keys[0].pose;
}

function clipLength(clip: Clip): number {
  return sumMs(clip.intro ?? []) + sumMs(clip.keys) * clip.repeat;
}

export function createRigPlayer(container: HTMLElement): Player {
  const NS = "http://www.w3.org/2000/svg";
  const svg = document.createElementNS(NS, "svg");
  svg.setAttribute("viewBox", `0 0 ${VIEW_W} ${VIEW_H}`);
  svg.setAttribute("role", "img");
  svg.setAttribute("aria-label", "Buddy");
  container.appendChild(svg);

  let state: MascotState = "idle";
  let loops = true;
  let start = performance.now();
  let from: Pose | null = null; // pose to blend out of after a state change
  let current: Pose = CLIPS.idle.keys[0].pose;
  let lastMarkup = "";
  let raf = 0;
  let lastFrame = performance.now();
  // Being carried: the latest motion from the drag, the springs it drives, and how firmly it is held
  // (1 while carried, fading to 0 after it is put down so the limbs glide back instead of snapping).
  let motion: Carry | null = null;
  let grip = 0;
  let pickedUpAt = 0;
  const hang: Hang = { swing: 0, bob: 0, pushX: 0, pushY: 0, phase: 0, startled: false };
  let swingSpeed = 0;
  let bobSpeed = 0;

  /** Advances the springs by `dt` seconds towards what the current motion asks for. */
  function swingLimbs(dt: number, now: number): void {
    const wantSwing = motion ? clamp(-motion.vx / FULL_SWING_SPEED, -1.2, 1.2) : 0;
    const wantBob = motion ? clamp(motion.vy / FULL_SWING_SPEED, -1, 1) : 0;
    swingSpeed += (SPRING * (wantSwing - hang.swing) - DAMPING * swingSpeed) * dt;
    hang.swing = clamp(hang.swing + swingSpeed * dt, -1.4, 1.4);
    bobSpeed += (SPRING * (wantBob - hang.bob) - DAMPING * bobSpeed) * dt;
    hang.bob = clamp(hang.bob + bobSpeed * dt, -1.2, 1.2);
    // The push eases in and out so touching an edge does not flick the pose.
    const ease = Math.min(1, dt * 12);
    hang.pushX += ((motion ? pushForce(motion.pushX) : 0) - hang.pushX) * ease;
    hang.pushY += ((motion ? pushForce(motion.pushY) : 0) - hang.pushY) * ease;
    hang.phase += dt * 16;
    hang.startled = motion !== null && now - pickedUpAt < STARTLED_MS;
    grip = motion ? 1 : Math.max(0, grip - (dt * 1000) / PUT_DOWN_MS);
  }

  function frame(now: number): void {
    const clip = CLIPS[state];
    const elapsed = now - start;
    if (!loops && elapsed >= clipLength(clip)) {
      playState("idle");
      raf = requestAnimationFrame(frame);
      return;
    }
    let p = poseAt(clip, elapsed);
    if (from && elapsed < TRANSITION_MS) {
      // Numbers glide from the old pose; switches (eyes, props) jump to the new clip at once.
      const mixed = blend(from, p, ease(elapsed / TRANSITION_MS));
      p = { ...mixed, eyes: p.eyes, band: p.band, cup: p.cup, visor: p.visor, zzz: p.zzz };
    }
    // A long gap (the window was hidden) must not fling the springs.
    const dt = Math.min(0.05, (now - lastFrame) / 1000);
    lastFrame = now;
    if (motion || grip > 0) {
      swingLimbs(dt, now);
      const hanging = hangPose(p, hang);
      // While held the hanging pose rules; after the put-down its numbers fade back into the clip.
      p = grip >= 1 ? hanging : { ...blend(p, hanging, ease(grip)), eyes: p.eyes, zzz: p.zzz };
    }
    current = p;
    const markup = renderInner(p);
    // Held keyframes produce the same markup: skip the DOM work then.
    if (markup !== lastMarkup) {
      svg.innerHTML = markup;
      lastMarkup = markup;
    }
    raf = requestAnimationFrame(frame);
  }

  function playState(next: MascotState, hold = false): void {
    const nextLoops = hold || next === "idle";
    // Asking again for the looping state already on screen must not restart it.
    if (next === state && loops && nextLoops) return;
    from = current;
    state = next;
    loops = nextLoops;
    start = performance.now();
  }

  raf = requestAnimationFrame(frame);
  return {
    playState,
    carry(next): void {
      if (next && !motion) {
        pickedUpAt = performance.now();
        hang.swing = hang.bob = hang.pushX = hang.pushY = 0;
        swingSpeed = bobSpeed = 0;
      }
      motion = next;
    },
    destroy(): void {
      cancelAnimationFrame(raf);
      svg.remove();
    },
  };
}
