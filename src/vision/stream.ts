import { invoke } from "@tauri-apps/api/core";
import type { CameraStatus } from "./types";

/**
 * THE ONLY PLACE IN THE APP THAT CALLS getUserMedia. Every camera stream starts here, and only if:
 *  1. the backend still reports consent and an open window (and a camera that exists), and
 *  2. the backend confirms, for this very window id, that the stream may be requested now
 *     (consent, mode, not paused, once per window, all checked in Rust: camera/state.rs).
 * Anything else throws and no stream is requested. (The webcam light and Windows' own camera
 * icon show when it is on: the author chose no extra indicator on the mascot.)
 * scripts/check-camera-privacy.mjs fails the build if a second call site ever appears.
 */
export async function openStream(windowId: number): Promise<MediaStream> {
  const status = await invoke<CameraStatus>("camera_status");
  if (!status.consent || !status.active || !status.available) throw new Error("camera not allowed: no consent or no open window");
  if (!(await invoke<boolean>("camera_confirm_open", { id: windowId }))) throw new Error("camera not allowed: the backend refused this window");

  return navigator.mediaDevices.getUserMedia({
    // Small and slow on purpose: the models need little, and it keeps the camera light on briefly.
    video: { width: { ideal: 640 }, height: { ideal: 480 }, frameRate: { ideal: 10 } },
    audio: false,
  });
}
