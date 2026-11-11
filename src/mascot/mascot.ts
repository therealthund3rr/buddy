import { createRigPlayer, type Carry, type Player } from "./rig-player";
import { loadSpriteSet, type MascotState, type SpriteSet } from "./sprite-set";

export interface Mascot {
  /**
   * Plays a state. `idle` loops forever; any other state plays once, then returns to idle,
   * unless `hold` is true: then it loops until the next playState call (used for sleeping).
   */
  playState(state: MascotState, hold?: boolean): void;
  /** The user is carrying the mascot (every step of the drag), or put it down (`null`). */
  carry(motion: Carry | null): void;
  /** Swaps the whole skin and restarts from idle. */
  setSpriteSet(name: string): void;
}

/** Skins drawn live by a rig (smooth, display refresh rate) instead of frame-by-frame sprites. */
const RIG_SKINS = new Set(["coral"]);

export function createMascot(container: HTMLElement, setName = "coral"): Mascot {
  let player = makePlayer(container, setName);
  return {
    playState: (state, hold) => player.playState(state, hold),
    carry: (motion) => player.carry?.(motion),
    setSpriteSet(name: string): void {
      player.destroy();
      player = makePlayer(container, name);
    },
  };
}

function makePlayer(container: HTMLElement, name: string): Player {
  return RIG_SKINS.has(name) ? createRigPlayer(container) : createSpritePlayer(container, loadSpriteSet(name));
}

/** Frame-by-frame player for sprite-sheet skins (assets/sprites/<name>/manifest.json). */
function createSpritePlayer(container: HTMLElement, set: SpriteSet): Player {
  const img = document.createElement("img");
  img.alt = "Buddy";
  img.draggable = false;
  container.appendChild(img);
  let timer: number | undefined;

  for (const clip of Object.values(set.states)) {
    for (const url of clip.frames) new Image().src = url;
  }

  function playState(state: MascotState, hold = false): void {
    window.clearTimeout(timer); // a new request always interrupts the current clip
    const clip = set.states[state];
    const loops = hold || state === "idle";
    const total = clip.frames.length * clip.repeat;
    let step = 0;

    const tick = (): void => {
      if (!loops && step >= total) return playState("idle");
      img.src = clip.frames[step % clip.frames.length];
      step++;
      timer = window.setTimeout(tick, 1000 / clip.fps);
    };
    tick();
  }

  playState("idle");
  return {
    playState,
    destroy(): void {
      window.clearTimeout(timer);
      img.remove();
    },
  };
}
