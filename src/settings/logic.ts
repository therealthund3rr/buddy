// The settings window's decisions that need no page: parsing what the user typed, and working out
// which camera controls may be used. Kept free of the DOM so they are covered by unit tests.

import type { CameraStatus } from "../vision/types";
import type { DayStats } from "./api";

export type Parsed = { ok: true; value: number } | { ok: false; error: string };

/**
 * Reads a whole number typed by the user and checks it against the allowed range. The backend checks
 * again (and is the one that decides); this only gives the answer without a round trip.
 */
export function parseWholeNumber(text: string, range: { min: number; max: number }, unit: string): Parsed {
  const trimmed = text.trim();
  if (trimmed === "") return { ok: false, error: "Scrivi un numero." };
  if (!/^\d{1,9}$/.test(trimmed)) return { ok: false, error: "Scrivi solo un numero intero, senza virgole né lettere." };
  const value = Number(trimmed);
  if (value < range.min || value > range.max) return { ok: false, error: `Il valore deve essere tra ${range.min} e ${range.max} ${unit}.` };
  return { ok: true, value };
}

/** "Da 20 a 60 minuti (predefinito: 20)". */
export function rangeHint(range: { min: number; max: number; default: number }, unit: string): string {
  return `Da ${range.min} a ${range.max} ${unit} (predefinito: ${range.default})`;
}

/** The call-app box holds one name per line; commas work too. Empty pieces are dropped. */
export function parseCallApps(text: string): string[] {
  return text
    .split(/[\n,]/)
    .map((part) => part.trim())
    .filter((part) => part !== "");
}

/** What the camera controls may do right now, and the sentence that explains what is blocked. */
export interface CameraUi {
  /** The consent box can be changed. Revoking is always possible; ticking needs a camera. */
  consentEnabled: boolean;
  /** "Spenta" can be chosen: switching off is never blocked. */
  offEnabled: boolean;
  modesEnabled: boolean;
  /** Why the mode choices are blocked; null when they are not. */
  note: string | null;
  calibrationEnabled: boolean;
  /** Why the recalibration is blocked; null when it is not. */
  calibrationNote: string | null;
}

export function cameraUi(status: CameraStatus): CameraUi {
  if (!status.available) {
    return {
      // Only a saved consent can be touched (to withdraw it); enabling needs a camera.
      consentEnabled: status.consent,
      offEnabled: true,
      modesEnabled: false,
      note: "Non trovo nessuna camera su questo PC (o non ho ancora finito di cercarla). Buddy funziona lo stesso, con i promemoria a tempo e in base a quello che fai al PC.",
      calibrationEnabled: false,
      calibrationNote: "Serve una camera per calibrare la postura.",
    };
  }
  if (!status.consent) {
    return {
      consentEnabled: true,
      offEnabled: true,
      modesEnabled: false,
      note: "Per usare la camera serve prima il tuo consenso: spunta la casella qui sopra.",
      calibrationEnabled: false,
      calibrationNote: "Per calibrare serve il tuo consenso all'uso della camera.",
    };
  }
  // With consent the calibration works in every mode, "Spenta" included: it is an explicit request.
  return { consentEnabled: true, offEnabled: true, modesEnabled: true, note: null, calibrationEnabled: true, calibrationNote: null };
}

/** The mode marked "(consigliata)": the last speed test's, or "Ogni tanto" before any test. */
export function recommendedMode(status: CameraStatus): "sometimes" | "always" {
  return status.suggested ?? "sometimes";
}

/**
 * The camera controls when guidelines.toml could not be loaded: the backend keeps the camera off
 * then, so nothing can be turned on, but a saved consent and mode stay revocable.
 */
export function cameraUiWithoutGuidelines(status: CameraStatus): CameraUi {
  return {
    consentEnabled: status.consent,
    offEnabled: true,
    modesEnabled: false,
    note: "Senza il file delle linee guida la camera resta spenta. Qui puoi solo ritirare il consenso o scegliere «Spenta».",
    calibrationEnabled: false,
    calibrationNote: null,
  };
}

/**
 * The sentence shown when saving a camera choice failed. When the choice was a revoking one the
 * camera is already off in memory, and the sentence says so: what may not survive is the choice.
 */
export function cameraSaveMessage(revoking: boolean, detail: string): string {
  return revoking
    ? `La camera è spenta adesso, ma non sono riuscito a salvare la scelta: potrebbe tornare com'era al prossimo avvio. (${detail})`
    : `Non sono riuscito a salvare la scelta, quindi la camera resta com'era. (${detail})`;
}

/** The lines of "Oggi", or an empty list when nothing has happened yet today. */
export function statsRows(stats: DayStats): { label: string; value: string }[] {
  const rows = [
    { label: "Acqua bevuta", value: `${Math.round(stats.ml)} ml (${stats.drinks} ${stats.drinks === 1 ? "bicchiere" : "bicchieri"})` },
    { label: "Pause per gli occhi", value: String(stats.eye_breaks) },
    { label: "Pause di movimento", value: String(stats.movement_breaks) },
    { label: "Sessioni di stretching", value: String(stats.stretch_sessions) },
    { label: "Promemoria rimandati", value: String(stats.postponed) },
    { label: "Promemoria ignorati", value: String(stats.ignored) },
  ];
  const empty = stats.drinks + stats.eye_breaks + stats.movement_breaks + stats.stretch_sessions + stats.postponed + stats.ignored === 0;
  return empty ? [] : rows;
}
