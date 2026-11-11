// Picking the mascot up with the mouse. A press released without moving is a click; a press that
// moves a few pixels carries the mascot: from then on the backend makes the window follow the
// cursor (src-tauri/src/drag.rs), one step per animation frame, and reports how it is moving so the
// mascot can dangle. The backend also keeps the mascot on the screens and remembers where it was put down.

import { invoke } from "@tauri-apps/api/core";
import type { Carry } from "./rig-player";

/** A press that moves less than this is still a click. */
const DRAG_THRESHOLD_PX = 4;

/**
 * The mascot's body inside its 200x220 box, as margins of empty air on each side (CSS pixels).
 * Only the body has to stay on a screen: the air around it may hang over the edge.
 */
const BODY_MARGIN = { left: 22, right: 22, top: 56, bottom: 10 };

/** What `drag_step` answers. */
interface DragStep extends Carry {
  /** The button is up but the page never saw the release (it happened over another window). */
  released: boolean;
}

export interface CarryHandlers {
  /** A press released before it became a drag. */
  onClick(): void;
  /** Every step while carried; `null` when put down. */
  onCarry(motion: Carry | null): void;
}

export function enableCarry(el: HTMLElement, handlers: CarryHandlers): void {
  el.addEventListener("pointerdown", (down) => {
    if (down.button !== 0) return;
    // Capture: the moves and the release reach this element even when the cursor outruns the window.
    el.setPointerCapture(down.pointerId);
    let started: Promise<void> | null = null; // set once the press has become a drag
    let over = false;
    let waiting = false; // a step is on its way to the backend: do not send another
    let frame = 0;

    const step = (): void => {
      if (over) return;
      frame = requestAnimationFrame(step);
      if (waiting) return;
      waiting = true;
      invoke<DragStep>("drag_step").then(
        (motion) => {
          waiting = false;
          if (over) return;
          if (motion.released) finish(false);
          else handlers.onCarry(motion);
        },
        (err) => {
          console.error("drag_step failed", err);
          finish(false);
        },
      );
    };

    const onMove = (move: PointerEvent): void => {
      if (started || Math.hypot(move.screenX - down.screenX, move.screenY - down.screenY) < DRAG_THRESHOLD_PX) return;
      const box = el.getBoundingClientRect();
      const body = {
        x: box.x + BODY_MARGIN.left,
        y: box.y + BODY_MARGIN.top,
        width: box.width - BODY_MARGIN.left - BODY_MARGIN.right,
        height: box.height - BODY_MARGIN.top - BODY_MARGIN.bottom,
      };
      started = invoke<void>("drag_start", { body }).then(
        () => {
          if (over) return;
          handlers.onCarry({ vx: 0, vy: 0, pushX: 0, pushY: 0 });
          step();
        },
        (err) => {
          console.error("drag_start failed", err);
          finish(false);
        },
      );
    };

    function finish(released: boolean): void {
      if (over) return;
      over = true;
      cancelAnimationFrame(frame);
      el.removeEventListener("pointermove", onMove);
      el.removeEventListener("pointerup", onUp);
      el.removeEventListener("pointercancel", onCancel);
      if (el.hasPointerCapture(down.pointerId)) el.releasePointerCapture(down.pointerId);
      if (started) {
        handlers.onCarry(null);
        // After `drag_start` has been answered, so the two cannot overtake each other.
        void started.then(() => invoke("drag_end")).catch((err) => console.error("drag_end failed", err));
      } else if (released) {
        handlers.onClick();
      }
    }
    const onUp = (): void => finish(true);
    const onCancel = (): void => finish(false);

    el.addEventListener("pointermove", onMove);
    el.addEventListener("pointerup", onUp);
    el.addEventListener("pointercancel", onCancel);
  });
}
