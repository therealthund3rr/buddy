import { invoke } from "@tauri-apps/api/core";
import type { CameraStatus } from "../vision/types";

/** A number the panel edits, as the backend sends it (the ranges come from guidelines.toml). */
export interface ValueView {
  value: number;
  default: number;
  min: number;
  max: number;
  custom: boolean;
}

export interface DayStats {
  drinks: number;
  ml: number;
  eye_breaks: number;
  movement_breaks: number;
  stretch_sessions: number;
  postponed: number;
  ignored: number;
}

export interface SourceView {
  organisation: string;
  title: string;
  url: string;
}

export interface RuleSourcesView {
  rule: string;
  basis: string;
  discrepancy: string | null;
  sources: SourceView[];
}

/** What `get_panel` and `change_setting` return. */
export interface PanelView {
  eyes_interval: ValueView;
  hydration_interval: ValueView;
  movement_interval: ValueView;
  eyes_break_seconds: number;
  water_goal: ValueView;
  strict_mode: boolean;
  call_apps: string[];
  calibrated: boolean;
  onboarding_done: boolean;
  stats: DayStats;
  sources: RuleSourcesView[];
}

export type IntervalRule = "eyes" | "hydration" | "movement";
export type CameraMode = CameraStatus["mode"];

/** One change from the panel; `null` in a number means "back to the default". */
export type Change =
  | { kind: "interval"; rule: IntervalRule; minutes: number | null }
  | { kind: "water_goal"; ml: number | null }
  | { kind: "strict_mode"; on: boolean }
  | { kind: "call_apps"; apps: string[] };

export const getPanel = (): Promise<PanelView> => invoke<PanelView>("get_panel");
export const changeSetting = (change: Change): Promise<PanelView> => invoke<PanelView>("change_setting", { change });
export const finishOnboarding = (): Promise<void> => invoke<void>("finish_onboarding");
export const startCalibrationPrompt = (): Promise<void> => invoke<void>("start_calibration_prompt");
/** Right after consent: the mascot runs the calibration at once (no OK to press), which also measures the speed. */
export const startCameraTest = (): Promise<void> => invoke<void>("start_camera_test");
export const openRuleSource = (url: string): Promise<void> => invoke<void>("open_rule_source", { url });
export const cameraStatus = (): Promise<CameraStatus> => invoke<CameraStatus>("camera_status");
export const cameraSetMode = (mode: CameraMode): Promise<CameraStatus> => invoke<CameraStatus>("camera_set_mode", { mode });
export const cameraSetConsent = (consent: boolean): Promise<CameraStatus> => invoke<CameraStatus>("camera_set_consent", { consent });
/** "Ho bevuto" from the settings window: logs one glass (the backend answers with the progress, which the page reloads). */
export const drinkNow = (): Promise<unknown> => invoke("drink_now");
