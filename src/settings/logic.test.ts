import { describe, expect, it } from "vitest";
import type { CameraStatus } from "../vision/types";
import { cameraSaveMessage, cameraUi, cameraUiWithoutGuidelines, parseCallApps, parseWholeNumber, rangeHint, statsRows, recommendedMode } from "./logic";

const RANGE = { min: 20, max: 60, default: 20 };

describe("parseWholeNumber", () => {
  it("accepts the edges and anything between", () => {
    expect(parseWholeNumber("20", RANGE, "minuti")).toEqual({ ok: true, value: 20 });
    expect(parseWholeNumber(" 60 ", RANGE, "minuti")).toEqual({ ok: true, value: 60 });
    expect(parseWholeNumber("35", RANGE, "minuti")).toEqual({ ok: true, value: 35 });
  });

  it("refuses values outside the range and names the range", () => {
    for (const text of ["0", "19", "61", "100000"]) {
      const parsed = parseWholeNumber(text, RANGE, "minuti");
      expect(parsed.ok).toBe(false);
      if (!parsed.ok) expect(parsed.error).toBe("Il valore deve essere tra 20 e 60 minuti.");
    }
  });

  it("refuses anything that is not a plain whole number", () => {
    for (const text of ["", "   ", "abc", "2o", "20.5", "20,5", "-30", "+30", "1e2", "0x20", "9999999999"]) {
      expect(parseWholeNumber(text, RANGE, "minuti").ok, JSON.stringify(text)).toBe(false);
    }
  });
});

describe("parseCallApps", () => {
  it("takes one name per line or separated by commas and drops empty pieces", () => {
    expect(parseCallApps("zoom\n teams ,webex\n\n")).toEqual(["zoom", "teams", "webex"]);
    expect(parseCallApps("")).toEqual([]);
  });
});

it("writes the range hint with the default", () => {
  expect(rangeHint(RANGE, "minuti")).toBe("Da 20 a 60 minuti (predefinito: 20)");
});

describe("cameraUi", () => {
  const status = (over: Partial<CameraStatus>): CameraStatus => ({ mode: "off", consent: false, available: true, active: false, testing: false, suggested: null, tests_done: 0, ...over });

  it("blocks enabling and explains it when there is no camera", () => {
    const ui = cameraUi(status({ available: false, consent: false, mode: "off" }));
    expect(ui).toMatchObject({ consentEnabled: false, modesEnabled: false, offEnabled: true, calibrationEnabled: false });
    expect(ui.note).toContain("Non trovo nessuna camera");
  });

  it("always lets the user revoke, even with no camera reported", () => {
    // A saved consent and mode would resume when a device returns, so they must stay revocable.
    const ui = cameraUi(status({ available: false, consent: true, mode: "always" }));
    expect(ui).toMatchObject({ consentEnabled: true, offEnabled: true, modesEnabled: false, calibrationEnabled: false });
    for (const consent of [false, true]) {
      for (const mode of ["off", "sometimes", "always"] as const) {
        for (const available of [false, true]) {
          const u = cameraUi(status({ available, consent, mode }));
          expect(u.offEnabled, JSON.stringify({ available, consent, mode })).toBe(true);
          if (consent) expect(u.consentEnabled).toBe(true);
        }
      }
    }
  });

  it("without guidelines nothing can be enabled but consent and mode can always be revoked", () => {
    for (const consent of [false, true]) {
      for (const mode of ["off", "sometimes", "always"] as const) {
        for (const available of [false, true]) {
          const s = status({ available, consent, mode });
          const ui = cameraUiWithoutGuidelines(s);
          const where = JSON.stringify(s);
          expect(ui.offEnabled, where).toBe(true);
          expect(ui.modesEnabled, where).toBe(false);
          expect(ui.calibrationEnabled, where).toBe(false);
          expect(ui.consentEnabled, where).toBe(consent);
          expect(ui.note, where).toContain("linee guida");
        }
      }
    }
  });

  it("asks for consent before any mode but Spenta can be chosen", () => {
    const ui = cameraUi(status({}));
    expect(ui).toMatchObject({ consentEnabled: true, modesEnabled: false, calibrationEnabled: false });
    expect(ui.note).toContain("consenso");
  });

  it("marks «Ogni tanto» as recommended until a speed test says otherwise", () => {
    expect(recommendedMode(status({}))).toBe("sometimes");
    expect(recommendedMode(status({ suggested: "always" }))).toBe("always");
    expect(recommendedMode(status({ suggested: "sometimes" }))).toBe("sometimes");
  });

  it("allows the modes and the calibration with consent, even with the camera off", () => {
    expect(cameraUi(status({ consent: true, mode: "off" }))).toMatchObject({ modesEnabled: true, note: null, calibrationEnabled: true });
    expect(cameraUi(status({ consent: true, mode: "sometimes" }))).toMatchObject({ modesEnabled: true, calibrationEnabled: true, calibrationNote: null });
    expect(cameraUi(status({ consent: true, mode: "always" })).calibrationEnabled).toBe(true);
  });
});

describe("cameraSaveMessage", () => {
  it("says the camera is off now when a revoking save failed", () => {
    const text = cameraSaveMessage(true, "disk full");
    expect(text).toContain("La camera è spenta adesso");
    expect(text).toContain("potrebbe tornare com'era al prossimo avvio");
    expect(text).toContain("disk full");
  });

  it("says the camera stays as it was when an enabling save failed", () => {
    expect(cameraSaveMessage(false, "disk full")).toContain("la camera resta com'era");
  });
});

describe("statsRows", () => {
  const zero = { drinks: 0, ml: 0, eye_breaks: 0, movement_breaks: 0, stretch_sessions: 0, postponed: 0, ignored: 0 };

  it("is empty when nothing happened today", () => {
    expect(statsRows(zero)).toEqual([]);
  });

  it("lists the counters, with the glasses in the right number", () => {
    const rows = statsRows({ ...zero, drinks: 1, ml: 250, eye_breaks: 3 });
    expect(rows[0]).toEqual({ label: "Acqua bevuta", value: "250 ml (1 bicchiere)" });
    expect(rows[1]).toEqual({ label: "Pause per gli occhi", value: "3" });
    expect(statsRows({ ...zero, drinks: 3, ml: 750 })[0].value).toBe("750 ml (3 bicchieri)");
  });
});
