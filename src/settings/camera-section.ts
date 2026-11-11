// The camera part of the settings window and of the guide: consent, mode, recalibration.
// It never touches the camera: it only calls the backend's camera commands, which keep the camera
// off without consent and apply a revoking choice before saving it.

import type { CameraStatus } from "../vision/types";
import { cameraSetConsent, cameraSetMode, cameraStatus, startCalibrationPrompt, startCameraTest, type CameraMode } from "./api";
import { h } from "./dom";
import { createMessage } from "./fields";
import { cameraSaveMessage, cameraUi, cameraUiWithoutGuidelines, recommendedMode } from "./logic";
import { CAMERA_FACTS, CAMERA_MODES } from "./texts";

const POLL_MS = 2000;
/** If the backend has not started the test this long after asking, it was refused (the mascot says why). */
const TEST_START_GRACE_MS = 8000;

export interface CameraSection {
  el: HTMLElement;
  /** The panel says whether a posture baseline exists. */
  setCalibrated(calibrated: boolean): void;
  /** Stops asking the backend for the status. */
  dispose(): void;
}

/** `noGuidelines`: the rules file could not be loaded, so only revoking is offered (the backend keeps the camera off). */
export function createCameraSection(opts: { withCalibration: boolean; calibrated: boolean; noGuidelines?: boolean }): CameraSection {
  let status: CameraStatus = { mode: "off", consent: false, available: false, active: false, testing: false, suggested: null, tests_done: 0 };
  /** The speed test started from here: the success counter before it, when it was asked, whether it was seen running. */
  let test: { before: number; askedAt: number; seen: boolean } | null = null;
  const testMessage = createMessage();
  const retestButton = h("button", { type: "button", class: "secondary", text: "Rifai il test", hidden: true, onclick: () => void runTest() });
  let calibrated = opts.calibrated;

  const message = createMessage();
  const consentInput = h("input", { id: "camera-consent", type: "checkbox", onchange: () => void changeConsent(consentInput.checked) });
  const note = h("p", { class: "help warn", hidden: true });
  const modeInputs = CAMERA_MODES.map((mode) =>
    h("input", { type: "radio", name: "camera-mode", id: `camera-mode-${mode.value}`, value: mode.value, onchange: () => void changeMode(mode.value) }),
  );
  // The "(consigliata)" mark follows the last speed test, so the labels are rewritten on every render.
  const modeLabels = CAMERA_MODES.map((mode) => h("strong", { text: mode.label }));
  const modeList = h(
    "div",
    { class: "radios", role: "radiogroup", "aria-label": "Modalità camera" },
    ...CAMERA_MODES.map((mode, i) => h("label", { class: "radio" }, modeInputs[i], h("span", {}, modeLabels[i], h("span", { class: "help", text: mode.help })))),
  );
  const active = h("p", { class: "help", hidden: true });

  const calibrationNote = h("p", { class: "help" });
  const calibrationState = h("p", { class: "help" });
  const calibrateButton = h("button", { type: "button", class: "secondary", text: "Ricalibra postura", onclick: () => void calibrate() });
  const calibrationMessage = createMessage();
  const calibration = opts.withCalibration
    ? h("div", { class: "subsection" }, h("h3", { text: "Calibrazione della postura" }), calibrationState, calibrateButton, calibrationNote, calibrationMessage.el)
    : null;

  const el = h(
    "div",
    { class: "camera" },
    h("div", { class: "check" }, h("label", {}, consentInput, h("span", { text: "Acconsento all'uso della camera" })), h("p", { class: "help", text: "Senza consenso la camera non si accende mai. Appena acconsenti faccio un test di circa 10 secondi per consigliarti la modalità." })),
    testMessage.el,
    retestButton,
    modeList,
    note,
    active,
    message.el,
    calibration,
    h("ul", { class: "facts" }, ...CAMERA_FACTS.map((text) => h("li", { text }))),
  );

  function render(): void {
    const ui = opts.noGuidelines ? cameraUiWithoutGuidelines(status) : cameraUi(status);
    consentInput.checked = status.consent;
    consentInput.disabled = !ui.consentEnabled;
    const recommended = recommendedMode(status);
    CAMERA_MODES.forEach((mode, i) => {
      modeLabels[i].textContent = mode.value === recommended ? `${mode.label} (consigliata)` : mode.label;
    });
    retestButton.disabled = !status.consent || test !== null;
    modeInputs.forEach((input, i) => {
      input.checked = CAMERA_MODES[i].value === status.mode;
      // "Spenta" can always be chosen; the others need consent and a camera.
      input.disabled = CAMERA_MODES[i].value !== "off" && !ui.modesEnabled;
    });
    // Switching off is never blocked, with or without a camera.
    modeInputs[0].disabled = !ui.offEnabled;
    note.hidden = ui.note === null;
    note.textContent = ui.note ?? "";
    active.hidden = !status.active;
    active.textContent = status.active ? "La camera è accesa in questo momento." : "";
    calibrateButton.disabled = !ui.calibrationEnabled;
    calibrationNote.hidden = ui.calibrationNote === null;
    calibrationNote.textContent = ui.calibrationNote ?? "";
    calibrationState.textContent = calibrated ? "Hai già calibrato la postura. Ricalibra se cambi sedia o scrivania." : "Non hai ancora calibrato la postura: senza calibrazione la camera controlla solo la presenza.";
  }

  async function refresh(): Promise<void> {
    try {
      status = await cameraStatus();
      followTest();
      render();
    } catch (e) {
      message.show("error", `Non riesco a leggere lo stato della camera: ${String(e)}`);
    }
  }

  /** Runs the backend commands of one choice; `revoking` says whether they switch the camera off. */
  async function apply(revoking: boolean, steps: (() => Promise<CameraStatus>)[]): Promise<void> {
    message.clear();
    let failure: string | null = null;
    // A revoking choice runs every step even if one fails to save: the camera must end up off.
    for (const step of steps) {
      try {
        status = await step();
      } catch (e) {
        failure ??= String(e);
        if (!revoking) break;
      }
    }
    // The memory state is what counts for the camera, so show that, saved or not.
    await refresh();
    if (failure !== null) message.show("error", cameraSaveMessage(revoking, failure));
  }

  async function changeConsent(consent: boolean): Promise<void> {
    // Withdrawing consent also sets the mode to "Spenta", so the saved choice says what the camera does.
    if (!consent) {
      test = null;
      testMessage.clear();
      retestButton.hidden = true;
      return apply(true, [() => cameraSetConsent(false), () => cameraSetMode("off")]);
    }
    await apply(false, [() => cameraSetConsent(true)]);
    if (status.consent && status.available) await runTest();
  }

  /** "Sto facendo il test...": the mascot runs a calibration at once, which also measures the speed. */
  async function runTest(): Promise<void> {
    retestButton.hidden = true;
    test = { before: status.tests_done, askedAt: Date.now(), seen: false };
    testMessage.show("info", "Sto facendo il test: siediti come al solito, con viso e spalle in vista, e guarda lo schermo per una decina di secondi. Mi serve anche per calibrare la postura. Non salvo immagini.");
    render();
    try {
      await startCameraTest();
    } catch (e) {
      test = null;
      testMessage.show("error", `Non riesco a far partire il test: ${String(e)}`);
      retestButton.hidden = false;
      render();
    }
  }

  /** Watches the status for the end of the test started here and says what it found. */
  function followTest(): void {
    if (!test) return;
    if (status.testing) {
      test.seen = true;
      return;
    }
    if (!test.seen && Date.now() - test.askedAt < TEST_START_GRACE_MS) return;
    const succeeded = status.tests_done > test.before;
    test = null;
    if (succeeded) {
      const mode = CAMERA_MODES.find((m) => m.value === recommendedMode(status))?.label ?? "";
      testMessage.show("info", `Test fatto. Su questo PC ti consiglio «${mode}». La scelta resta tua: la modalità si sceglie qui sotto.`);
      retestButton.hidden = true;
    } else {
      testMessage.show("error", "Il test non è riuscito: il fumetto sopra la mascotte dice perché. Puoi riprovare.");
      retestButton.hidden = false;
    }
  }

  const changeMode = (mode: CameraMode): Promise<void> => apply(mode === "off", [() => cameraSetMode(mode)]);

  async function calibrate(): Promise<void> {
    calibrationMessage.clear();
    try {
      await startCalibrationPrompt();
      calibrationMessage.show("info", "Guarda il fumetto sopra la mascotte: siediti bene e premi OK. La camera si accende solo dopo il tuo OK.");
    } catch (e) {
      calibrationMessage.show("error", String(e));
    }
  }

  render();
  void refresh();
  // Faster while a test runs, so its result shows up as soon as it is there.
  let timer = 0;
  let disposed = false;
  const schedule = (): void => {
    if (disposed) return;
    timer = window.setTimeout(() => void refresh().finally(schedule), test ? 500 : POLL_MS);
  };
  schedule();

  return {
    el,
    setCalibrated(value) {
      calibrated = value;
      render();
    },
    dispose() {
      disposed = true;
      window.clearTimeout(timer);
    },
  };
}
