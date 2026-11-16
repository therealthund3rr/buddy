import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { createBubble } from "./bubble/bubble";
import { reminderButtons } from "./bubble/reminder-buttons";
import { enableCarry } from "./mascot/drag";
import { createNoticeQueue } from "./notice";
import { trackHitRegions } from "./hit-regions";
import { createMascot } from "./mascot/mascot";
import { blockBrowserMenu } from "./no-browser-menu";
import { STATES, type MascotState } from "./mascot/sprite-set";
import { initVision, type CalibrationOutcome, type Vision } from "./vision";
import { animationFor, formatClock, runSequence, type Exercise, type Position } from "./stretch/session";

/** Payload of the `reminder-show` event. Every string shown comes from Rust (guidelines.toml). */
interface ReminderView {
  /** Token of this display; sent back with the answer so a stale answer is ignored by the backend. */
  id: number;
  text: string;
  mascot: MascotState;
  bubble_only: boolean;
  insistent: boolean;
  offers_stretch: boolean;
  postpone_minutes: number;
  /** The camera is watching for the drink while this reminder is open. */
  watch_drink: boolean;
  /** Eyes reminder: seconds of the guided "look far" countdown; null when none is offered. */
  break_seconds: number | null;
}

/** What `get_ui_state` returns: the current reminder (if any) and whether the user is away. */
interface UiState {
  user_idle: boolean;
  reminder: ReminderView | null;
}

/** What `get_progress` and `drink_now` return. */
interface Progress {
  text: string;
}

const mascotEl = document.getElementById("mascot")!;
const mascot = createMascot(mascotEl);
const bubble = createBubble(document.body);

// What decides the mascot's looping state: sleeping beats a reminder, a reminder beats idle.
let paused = false;
let userIdle = false;
let reminder: ReminderView | null = null;
/** Stops the guided session in the bubble (stretching or eye break), while one is running. */
let stopSession: (() => void) | null = null;
/** What the mascot does during that session. */
let sessionState: MascotState = "stretch";
/** True while the backend holds the user "present" for a guided session (see `guided_session_started`). */
let sessionHeld = false;
/** Calibration results and water progress wait here while a reminder is open: they never replace it. */
const notices = createNoticeQueue(
  () => reminder !== null,
  (options) => bubble.show(options),
);

function settle(): void {
  if (paused || userIdle) mascot.playState("sleep", true);
  else if (stopSession) mascot.playState(sessionState, true);
  else if (reminder) mascot.playState(reminder.mascot, true);
  else mascot.playState("idle");
}

/** Withdraws the reminder bubble, if one is open (a progress menu is left alone). */
function closeReminder(): void {
  endSession();
  if (!reminder) return;
  reminder = null;
  bubble.hide();
  notices.release();
}

/** Stops the running session, if any, without telling the backend: a new session replaces the hold itself. */
function stopRunning(): void {
  stopSession?.();
  stopSession = null;
}

/**
 * Ends the guided session in every way it can end (finished, stopped with "Ferma", answered, replaced by
 * another reminder, withdrawn by the backend): the backend stops holding the user present. If this never
 * runs (the page reloads mid-session) the hold runs out by itself.
 */
function endSession(): void {
  stopRunning();
  if (!sessionHeld) return;
  sessionHeld = false;
  invoke("guided_session_ended").catch((err) => console.error("guided_session_ended failed", err));
}

/** Plays the reaction to an answer once (unless asleep), then goes back to the looping state. */
function react(state: MascotState): void {
  if (paused || userIdle || state === "idle") settle();
  else mascot.playState(state);
}

function answer(shown: ReminderView, response: "done" | "postpone" | "ignore"): void {
  closeReminder();
  invoke<MascotState | null>("respond_reminder", { id: shown.id, response })
    .then((next) => react(next ?? "idle"))
    .catch((err) => {
      console.error("respond_reminder failed", err);
      settle();
    });
}

function showReminder(view: ReminderView): void {
  endSession();
  reminder = view;
  bubble.show({
    text: view.text,
    note: view.watch_drink ? "Ti guardo: quando bevi lo segno io." : undefined,
    persistent: true,
    buttons: reminderButtons(view, {
      eyeBreak: () => startEyeBreak(view, view.break_seconds!),
      done: () => answer(view, "done"),
      stretch: () => startStretch(view),
      postpone: () => answer(view, "postpone"),
      ignore: () => answer(view, "ignore"),
    }),
  });
  settle();
}

/** Seconds of "3, 2, 1" before a guided session starts. */
const LEAD_IN_SECONDS = 3;

/**
 * Starts a guided session in the bubble: "3, 2, 1", then `run`, which returns its own stop function.
 * "Ferma" (at any point) brings the reminder back. The mascot plays `state` throughout.
 */
function startSession(view: ReminderView, state: MascotState, title: string, runSeconds: number, run: () => () => void): void {
  // Not `endSession`: the hold is renewed just below, and an "ended" sent first could arrive after it.
  stopRunning();
  sessionState = state;
  // Standing up to exercise is not being away: the backend keeps the user "present" for the lead-in plus the sequence.
  sessionHeld = true;
  invoke("guided_session_started", { seconds: Math.ceil(LEAD_IN_SECONDS + runSeconds) }).catch((err) => console.error("guided_session_started failed", err));
  bubble.show({
    text: "",
    persistent: true,
    buttons: [{ label: "Ferma", onClick: () => showReminder(view) }],
  });
  stopSession = runSequence(
    [{ name: "", instructions: "", seconds: LEAD_IN_SECONDS }],
    0,
    (position) => {
      bubble.setText(title);
      bubble.setBig(String(Math.max(1, Math.ceil(position.totalRemaining))));
    },
    () => {
      if (reminder === view) stopSession = run();
    },
  );
  settle();
}

/** "Comincio" on an eyes reminder: 3, 2, 1, then a countdown; at zero the reminder is answered "Fatto". */
function startEyeBreak(view: ReminderView, seconds: number): void {
  startSession(view, "look_far", "Pronti a guardare lontano", seconds, () =>
    runSequence(
      [{ name: "", instructions: "", seconds }],
      0,
      (position) => {
        bubble.setText("Guarda lontano, il più lontano che puoi.");
        bubble.setBig(formatClock(position.totalRemaining));
      },
      () => {
        stopSession = null;
        finishEyeBreak(view);
      },
    ),
  );
}

/** The countdown ran to its end: the backend answers only the eyes part of the reminder "Fatto". */
function finishEyeBreak(view: ReminderView): void {
  closeReminder();
  invoke<MascotState | null>("complete_eye_break", { id: view.id })
    .then((next) => react(next ?? "idle"))
    .catch((err) => {
      console.error("complete_eye_break failed", err);
      settle();
    });
}

function stretchText(position: Position, count: number): string {
  return `Esercizio ${position.index + 1} di ${count}: ${position.exercise.name}\n${position.exercise.instructions}`;
}

/** Guided stretching in the bubble: the mascot stretches, the text and countdown sit beside it. "Ferma" brings the reminder back. */
function startStretch(view: ReminderView): void {
  invoke<Exercise[]>("get_exercises")
    .then((exercises) => {
      if (reminder !== view) return; // withdrawn or answered while the list was loading
      if (exercises.length === 0) return showReminder(view);
      const totalSeconds = exercises.reduce((sum, e) => sum + e.seconds, 0);
      startSession(view, "stretch", "Si parte con lo stretching", totalSeconds, () =>
        runSequence(
          exercises,
          0,
          (position) => {
            // Each exercise has its own movement; switch only when the exercise changes.
            const wanted = animationFor(position.exercise);
            if (wanted !== sessionState) {
              sessionState = wanted;
              settle();
            }
            bubble.setText(stretchText(position, exercises.length));
            bubble.setBig(formatClock(position.exerciseRemaining));
          },
          () => finishStretch(view),
        ),
      );
    })
    .catch((err) => {
      console.error("get_exercises failed", err);
      showReminder(view);
    });
}

/** The session ran to its end: the backend answers the reminder "Fatto" and logs the session. */
function finishStretch(view: ReminderView): void {
  stopSession = null;
  closeReminder();
  invoke<MascotState>("complete_stretch", { id: view.id })
    .then(react)
    .catch((err) => {
      console.error("complete_stretch failed", err);
      settle();
    });
}

/** "Ho bevuto" (from the progress bubble or the right-click menu): log it, react, show the new total. */
function drinkNow(): void {
  invoke<Progress>("drink_now")
    .then((updated) => {
      react("drink");
      showProgress(updated); // waits if a reminder opened meanwhile
    })
    .catch((err) => console.error("drink_now failed", err));
}

/** Mascot menu: today's water progress and the "Ho bevuto" button. */
function showProgress(progress: Progress): void {
  notices.show({
    text: progress.text,
    buttons: [{ label: "Ho bevuto", onClick: drinkNow }],
  });
}

/** True from the moment the user presses OK until the calibration has an answer. */
let calibrating = false;

function calibrationText(outcome: CalibrationOutcome): string {
  if (!outcome.ok) return outcome.reason;
  const mode = outcome.suggested === "always" ? "Sempre attiva" : "Ogni tanto";
  return (
    "Calibrazione fatta: ho salvato i tuoi valori di riferimento (solo numeri, nessuna immagine).\n" +
    `Su questo PC analizzare un fotogramma richiede circa ${Math.round(outcome.costMs)} ms: ti consiglio «${mode}». ` +
    "Non la cambio io: la scelta è tua."
  );
}

/** "Siediti bene e premi OK": the camera opens only after OK, through the backend's normal gate. */
function promptCalibration(vision: Vision): void {
  // A reminder, a stretching session or a calibration already on screen keeps the bubble.
  if (reminder || stopSession || calibrating) return;
  bubble.show({
    text: "Siediti bene, con la schiena appoggiata e lo sguardo allo schermo, poi premi OK. La camera si accende per pochi secondi e salvo solo alcuni numeri, mai immagini.",
    persistent: true,
    buttons: [
      { label: "OK", onClick: () => runCalibration(vision) },
      { label: "Annulla", onClick: () => {} },
    ],
  });
}

function runCalibration(vision: Vision): void {
  calibrating = true;
  // An open reminder or stretching session keeps the bubble; the result waits for it in `notices`.
  if (!reminder && !stopSession) bubble.show({ text: "Resta fermo ancora qualche secondo...", persistent: true });
  const done = [{ label: "Ok", onClick: () => {} }];
  vision
    .calibrate()
    .then((outcome) => notices.show({ text: calibrationText(outcome), buttons: done }))
    .catch((err) => notices.show({ text: String(err), buttons: done }))
    .finally(() => {
      calibrating = false;
    });
}

/** Debug builds only (tray: "Prova animazioni"): shows every animation in turn, looping until "Avanti". */
function animationTour(index = 0): void {
  if (reminder || stopSession) return;
  if (index >= STATES.length) {
    bubble.hide();
    settle();
    return;
  }
  mascot.playState(STATES[index], true);
  bubble.show({
    text: `Animazione ${index + 1} di ${STATES.length}: ${STATES[index]}`,
    persistent: true,
    buttons: [
      ...(index > 0 ? [{ label: "Indietro", onClick: () => animationTour(index - 1) }] : []),
      { label: "Avanti", onClick: () => animationTour(index + 1) },
      { label: "Fine", onClick: () => animationTour(STATES.length) },
    ],
  });
}

function onMascotClick(): void {
  // A reminder open on screen takes priority; its own buttons answer it.
  if (reminder) return;
  invoke<Progress>("get_progress")
    .then(showProgress)
    .catch((err) => console.error("get_progress failed", err));
}

settle();

const inTauri = "__TAURI_INTERNALS__" in window;
if (inTauri) {
  trackHitRegions();
  // Right-click shows Buddy's menu (Ho bevuto, Pausa, Impostazioni) instead of the browser's.
  blockBrowserMenu(() => {
    invoke("show_mascot_menu").catch((err) => console.error("show_mascot_menu failed", err));
  });
  void listen("mascot-drink", drinkNow);
  void listen("mascot-tour", () => animationTour());
  const vision = initVision();
  // The camera saw a sip: the backend already logged it (and closed a water-only reminder).
  void listen<{ text: string }>("drink-seen", (event) => {
    // Dev builds: say in the `tauri dev` terminal that the mascot got it, and whether a reminder holds the bubble back.
    if (import.meta.env.DEV) console.warn(`[drink-seen] arrived; reminder open: ${reminder !== null}`);
    react("drink");
    // A remark, not a question: it leaves by itself.
    notices.show({ text: "Ti ho visto bere: bravo, continua così!", note: event.payload.text, buttons: [], autoHideMs: 7000 });
  });
  // The webcam failed to open several times in a row: say it once, instead of going on without it in silence.
  void listen("camera-trouble", () => {
    notices.show({
      text: "Non riesco ad accendere la webcam. Prova a scollegarla e ricollegarla (o a riavviare il PC). Intanto continuo con i promemoria a tempo, e riprovo da solo ogni tanto.",
      buttons: [{ label: "Ok", onClick: () => {} }],
    });
  });
  void listen("calibration-prompt", () => promptCalibration(vision));
  // Consent was just given in the settings: the user is already waiting, so the test runs without an OK.
  void listen("calibration-run", () => {
    if (!calibrating) runCalibration(vision);
  });
  invoke<boolean>("get_paused")
    .then((value) => {
      paused = value;
      settle();
    })
    .catch((err) => console.error("get_paused failed", err));
  void listen<boolean>("paused-changed", (event) => {
    paused = event.payload;
    // The backend withdraws an open reminder when pausing and sends `reminder-hide`; only that event closes the bubble.
    settle();
  });
  // Another window (the strict-mode overlay) finished a break: play the reaction.
  void listen<MascotState>("mascot-play", (event) => react(event.payload));
  void listen<ReminderView>("reminder-show", (event) => showReminder(event.payload));
  void listen("reminder-hide", () => {
    closeReminder();
    settle();
  });
  void listen<boolean>("user-idle", (event) => {
    userIdle = event.payload;
    settle();
  });
  // The page takes seconds to load, so events sent meanwhile are lost: ask for the current state once.
  invoke<UiState>("get_ui_state")
    .then((state) => {
      userIdle = state.user_idle;
      if (state.reminder && !reminder) showReminder(state.reminder);
      else settle();
    })
    .catch((err) => console.error("get_ui_state failed", err));

  // A press released in place is a click (the water menu); a press that moves carries the mascot,
  // which dangles from the cursor and braces against the edge of the screens (see mascot/drag.ts).
  enableCarry(mascotEl, { onClick: onMascotClick, onCarry: (motion) => mascot.carry(motion) });
}
