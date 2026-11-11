import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { calibrationAnalysis, drinkAnalysis, monitoringAnalysis, type WindowAnalysis } from "./analysis";
import type { CalibrationResult, SuggestedMode } from "./calibration";
import { createVisionClient, type VisionClient } from "./client";
import type { Decision } from "./decision";
import { startWindow, type Running } from "./session";
import type { CameraStatus, Grant, VisionConfig } from "./types";

/** How long `calibrate()` waits for the backend to open the calibration window before giving up. */
const CALIBRATION_WAIT_MS = 40_000;

/** How a calibration ended. A failure carries a sentence for the user. */
export type CalibrationOutcome = { ok: true; costMs: number; suggested: SuggestedMode } | { ok: false; reason: string };

export interface Vision {
  /**
   * Asks the backend for a calibration window and resolves with its result. It does not open the
   * camera: the backend decides (consent, mode, pause), and the page follows the `camera-window` event
   * like for any other window. Rejects with the backend's reason when a calibration cannot start now.
   */
  calibrate(): Promise<CalibrationOutcome>;
}

/** How often the page looks again for a camera: a missed `devicechange` must not leave the camera "missing" for good. */
const CAMERA_CHECK_MS = 60_000;

/** True when the machine lists a video input, null when the list could not be read. Listing devices does not open any of them. */
async function hasCamera(): Promise<boolean | null> {
  try {
    const devices = await navigator.mediaDevices.enumerateDevices();
    return devices.some((d) => d.kind === "videoinput");
  } catch (e) {
    invoke("camera_note", { text: `could not list the cameras: ${String(e)}` }).catch(() => {});
    return null;
  }
}

/**
 * Wires the camera into the mascot window. The page never decides to open the camera: it only
 * reports whether one exists, and acts on the backend's `camera-window` and `camera-stop` events.
 * With no camera the backend keeps the mode at "off" and this page does nothing else.
 * What the camera sees leaves this module as numbers only: a decision per group of samples
 * (posture, distance, presence) and, after a calibration, the baseline.
 */
export function initVision(): Vision {
  let client: Promise<VisionClient> | null = null;
  let running: Running | null = null;
  let pendingCalibration: ((outcome: CalibrationOutcome) => void) | null = null;

  // The worker (and its models) loads on first use, so an app that never uses the camera never pays for it.
  const getClient = (): Promise<VisionClient> => {
    client ??= createVisionClient().catch((e) => {
      client = null;
      throw e;
    });
    return client;
  };

  const reportCamera = async (): Promise<void> => {
    const available = await hasCamera();
    // Could not tell: keep what the backend already knows instead of declaring the camera gone.
    if (available === null) return;
    await invoke<CameraStatus>("camera_report_available", { available }).catch((e) => console.error("camera_report_available failed", e));
  };

  const sendDecision = (report: Decision): Promise<void> =>
    invoke<void>("camera_report_metrics", { report }).catch((e) => console.error("camera_report_metrics failed", e));

  const finishCalibration = async (result: CalibrationResult): Promise<void> => {
    const settle = pendingCalibration;
    pendingCalibration = null;
    if (!settle) return;
    if (result.baseline === null || result.costMs === null) {
      settle({ ok: false, reason: "Non ti ho visto abbastanza bene: servono il viso e le spalle in vista, da seduto. Riprova." });
      return;
    }
    const { baseline, costMs, suggested } = result;
    await invoke("camera_save_calibration", { baseline, costMs }).then(
      () => settle({ ok: true, costMs, suggested }),
      (e) => settle({ ok: false, reason: `Non sono riuscito a salvare la calibrazione: ${String(e)}` }),
    );
  };

  // The backend counts it and, when it is a new drink, tells the mascot itself (`drink-seen`).
  const reportDrink = (): Promise<void> =>
    invoke("camera_report_drink").then(
      () => undefined,
      (e) => console.error("camera_report_drink failed", e),
    );

  // `target`: only windows sent to the mascot. A bare listen() also hears those sent to the debug window.
  void listen<Grant>("camera-window", (event) => {
    const grant = event.payload;
    running?.stop();
    // A hidden page (being closed or reloaded) gives the window back unused.
    if (document.hidden) {
      invoke("camera_note", { text: `window ${grant.id} given back unused: the page is hidden` }).catch(() => {});
      invoke("camera_window_ended", { id: grant.id, samples: 0, failed: true }).catch((e) => console.error("camera_window_ended failed", e));
      if (grant.purpose === "calibration") void finishCalibration({ baseline: null, costMs: null, suggested: "sometimes" });
      return;
    }
    // The thresholds and the saved baseline come from the backend for each window, so a fresh calibration counts at once.
    let analysis: WindowAnalysis | null = null;
    const ready = invoke<VisionConfig>("get_vision_config").then(
      (config) => {
        analysis =
          grant.purpose === "calibration"
            ? calibrationAnalysis(config, finishCalibration)
            : grant.watch_drink
              ? drinkAnalysis(config, sendDecision, reportDrink)
              : monitoringAnalysis(config, sendDecision);
      },
      (e) => console.error("get_vision_config failed", e),
    );
    // Every call waits on `ready`, so the frames and the end of the window are handled in order.
    running = startWindow(grant, {
      client: getClient,
      onMetrics: (metrics, analysisMs) => void ready.then(() => analysis?.add(metrics, analysisMs)),
      // Returned (not voided): the backend hears the window is over only after the last numbers were delivered.
      onEnd: () => ready.then(() => analysis?.end()),
    });
  }, { target: "main" });
  void listen<number>("camera-stop", (event) => {
    if (running?.id === event.payload) running.stop();
  });

  // Whatever hides or closes the page ends the stream at once.
  const stopNow = (): void => running?.stop();
  window.addEventListener("pagehide", stopNow);
  document.addEventListener("visibilitychange", () => {
    if (document.hidden) stopNow();
  });

  navigator.mediaDevices?.addEventListener?.("devicechange", () => void reportCamera());
  void reportCamera();
  window.setInterval(() => void reportCamera(), CAMERA_CHECK_MS);

  return {
    calibrate() {
      if (pendingCalibration) return Promise.reject(new Error("Una calibrazione è già in corso."));
      return new Promise<CalibrationOutcome>((resolve, reject) => {
        const timer = window.setTimeout(() => {
          pendingCalibration = null;
          resolve({ ok: false, reason: "La camera non si è avviata. Riprova tra poco." });
        }, CALIBRATION_WAIT_MS);
        // Set before asking: the backend's answer and its first window event can arrive in either order.
        pendingCalibration = (outcome) => {
          window.clearTimeout(timer);
          resolve(outcome);
        };
        invoke("camera_request_calibration").catch((reason) => {
          window.clearTimeout(timer);
          pendingCalibration = null;
          reject(reason);
        });
      });
    },
  };
}
