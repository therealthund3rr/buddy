import { invoke } from "@tauri-apps/api/core";
import { createMascot } from "../mascot/mascot";
import type { MascotState } from "../mascot/sprite-set";
import { animationFor, formatClock, runSequence, type Exercise } from "../stretch/session";
import "./overlay.css";
import { blockBrowserMenu } from "../no-browser-menu";

blockBrowserMenu();

/** What `get_break` returns. */
interface BreakInfo {
  exercises: Exercise[];
  elapsed_secs: number;
  hold_ms: number;
}

const byId = <T extends HTMLElement>(id: string): T => document.getElementById(id) as T;

// The emergency exit is armed first, before anything that could fail: it needs nothing from the
// backend except the press/release reports. Holding it for the full time (timed in Rust) ends the break.
const exitButton = byId<HTMLButtonElement>("exit");
let holdMs = 3000;

function setHeld(down: boolean): void {
  exitButton.classList.toggle("holding", down);
  invoke("break_exit_hold", { down }).catch((err) => console.error("break_exit_hold failed", err));
}

function renderExitTexts(): void {
  const seconds = Math.round(holdMs / 1000);
  byId("exit-label").textContent = `Tieni premuto ${seconds} secondi per uscire`;
  byId("exit-hint").textContent = `oppure tieni premuto Esc per ${seconds} secondi`;
  exitButton.style.setProperty("--hold-ms", `${holdMs}ms`);
}

exitButton.addEventListener("pointerdown", (event) => {
  exitButton.setPointerCapture(event.pointerId);
  setHeld(true);
});
const release = (): void => {
  if (exitButton.classList.contains("holding")) setHeld(false);
};
exitButton.addEventListener("pointerup", release);
exitButton.addEventListener("pointercancel", release);
exitButton.addEventListener("lostpointercapture", release);
window.addEventListener("blur", release);
renderExitTexts();

const mascot = createMascot(byId("mascot"));
let playing: MascotState = "stretch";
mascot.playState(playing, true);

invoke<BreakInfo | null>("get_break")
  .then((info) => {
    if (!info) return; // the break is already over; this window is about to be closed
    holdMs = info.hold_ms;
    renderExitTexts();
    const count = info.exercises.length;
    runSequence(
      info.exercises,
      info.elapsed_secs,
      (p) => {
        const wanted = animationFor(p.exercise);
        if (wanted !== playing) {
          playing = wanted;
          mascot.playState(wanted, true);
        }
        byId("step").textContent = `Esercizio ${p.index + 1} di ${count}`;
        byId("name").textContent = p.exercise.name;
        byId("instructions").textContent = p.exercise.instructions;
        byId("clock").textContent = formatClock(p.exerciseRemaining);
        byId("total").textContent = `Pausa: ancora ${formatClock(p.totalRemaining)}`;
      },
      () => {
        invoke("break_finished").catch((err) => console.error("break_finished failed", err));
      },
    );
  })
  .catch((err) => console.error("get_break failed", err));
