import { describe, expect, it } from "vitest";
import { BASELINE, EMPTY, frame } from "./fixtures.test-util";
import { calibrationAnalysis, drinkAnalysis, monitoringAnalysis } from "./analysis";
import type { Decision } from "./decision";
import type { CalibrationResult } from "./calibration";
import type { VisionConfig } from "./types";

const CONFIG: VisionConfig = {
  samplesPerDecision: 3,
  headForwardRatio: 0.15,
  roundedShouldersDrop: 0.12,
  tooCloseCm: 45,
  assumedDistanceCm: 60,
  calibrationSamples: 5,
  calibrationMinValid: 3,
  alwaysMaxMsPerFrame: 60,
  baseline: BASELINE,
};
const slouch = frame({ eyeDistance: 0.13, neckRatio: 0.4 });

describe("monitoringAnalysis", () => {
  it("decides once per group of samples", () => {
    const sent: Decision[] = [];
    const analysis = monitoringAnalysis(CONFIG, async (d) => void sent.push(d));
    [slouch, slouch, frame(), slouch, slouch, slouch].forEach((m) => analysis.add(m, 10));
    expect(sent.map((d) => d.postureBad)).toEqual([true, true]);
  });

  it("sends nothing for a window that ended in the middle of a group", () => {
    const sent: Decision[] = [];
    const analysis = monitoringAnalysis(CONFIG, async (d) => void sent.push(d));
    analysis.add(slouch, 10);
    analysis.add(slouch, 10);
    analysis.end();
    expect(sent).toEqual([]);
  });

  it("raises no alarm for one isolated movement inside a group", () => {
    const sent: Decision[] = [];
    const analysis = monitoringAnalysis(CONFIG, async (d) => void sent.push(d));
    [frame(), slouch, frame()].forEach((m) => analysis.add(m, 10));
    expect(sent[0].postureBad).toBe(false);
  });

  it("reports presence only until the user has calibrated", () => {
    const sent: Decision[] = [];
    const analysis = monitoringAnalysis({ ...CONFIG, baseline: null }, async (d) => void sent.push(d));
    [slouch, slouch, slouch].forEach((m) => analysis.add(m, 10));
    expect(sent[0]).toMatchObject({ present: true, postureBad: null, tooClose: null });
  });

  it("reports an empty chair", () => {
    const sent: Decision[] = [];
    const analysis = monitoringAnalysis(CONFIG, async (d) => void sent.push(d));
    [EMPTY, EMPTY, EMPTY].forEach((m) => analysis.add(m, 10));
    expect(sent[0].present).toBe(false);
  });
});

describe("calibrationAnalysis", () => {
  it("delivers the baseline, the median cost and a suggestion after the last sample, once", () => {
    const results: CalibrationResult[] = [];
    const analysis = calibrationAnalysis(CONFIG, async (r) => void results.push(r));
    [30, 20, 25, 22, 90].forEach((ms) => analysis.add(frame(), ms));
    analysis.add(frame(), 5); // a stray extra sample changes nothing
    analysis.end();
    expect(results).toHaveLength(1);
    expect(results[0].baseline).toEqual({ ...BASELINE, headWidth: null });
    expect(results[0].costMs).toBe(25);
    expect(results[0].suggested).toBe("always");
  });

  it("suggests the recommended mode for a slow machine, and never decides for the user", () => {
    const results: CalibrationResult[] = [];
    const analysis = calibrationAnalysis(CONFIG, async (r) => void results.push(r));
    [120, 130, 140, 150, 160].forEach((ms) => analysis.add(frame(), ms));
    expect(results[0].suggested).toBe("sometimes");
  });

  it("gives no baseline when too few samples show the face and the shoulders", () => {
    const results: CalibrationResult[] = [];
    const analysis = calibrationAnalysis(CONFIG, async (r) => void results.push(r));
    [frame(), EMPTY, EMPTY, frame(), EMPTY].forEach((m) => analysis.add(m, 10));
    expect(results[0].baseline).toBeNull();
  });

  it("reports a window that ended early as a failed calibration", () => {
    const results: CalibrationResult[] = [];
    const analysis = calibrationAnalysis(CONFIG, async (r) => void results.push(r));
    analysis.add(frame(), 10);
    analysis.add(frame(), 10);
    analysis.end();
    expect(results).toHaveLength(1);
    expect(results[0].baseline).toBeNull();
    analysis.end();
    expect(results, "ending twice delivers nothing more").toHaveLength(1);
  });
});

describe("end() waits for what was handed over", () => {
  it("resolves only after the last decision was delivered", async () => {
    let release: () => void = () => {};
    const delivered = new Promise<void>((resolve) => (release = resolve));
    const analysis = monitoringAnalysis(CONFIG, () => delivered);
    [slouch, slouch, slouch].forEach((m) => analysis.add(m, 10));
    let ended = false;
    const end = analysis.end().then(() => (ended = true));
    await Promise.resolve();
    expect(ended).toBe(false);
    release();
    await end;
    expect(ended).toBe(true);
  });

  it("resolves the calibration only after the baseline was handed on", async () => {
    let release: () => void = () => {};
    const saved = new Promise<void>((resolve) => (release = resolve));
    const analysis = calibrationAnalysis(CONFIG, () => saved);
    [10, 10, 10, 10, 10].forEach((ms) => analysis.add(frame(), ms));
    let ended = false;
    const end = analysis.end().then(() => (ended = true));
    await Promise.resolve();
    expect(ended).toBe(false);
    release();
    await end;
    expect(ended).toBe(true);
  });
});

describe("drinkAnalysis", () => {
  const sip = {
    aspect: 4 / 3,
    mouth: { x: 0.5, y: 0.45 },
    headWidth: 0.2,
    wrists: [],
    shoulderY: 0.7,
    objects: [{ label: "cup", score: 0.7, x: 0.45, y: 0.45, w: 0.1, h: 0.15 }],
  };

  it("reports a drink once after two sipping frames, and keeps the regular decisions going", async () => {
    let clock = 0;
    const sent: Decision[] = [];
    let seen = 0;
    const analysis = drinkAnalysis(CONFIG, async (d) => void sent.push(d), async () => void seen++, () => clock);
    for (let i = 0; i < 6; i++) {
      analysis.add(frame({ drink: sip }), 40);
      clock += 400;
    }
    await analysis.end();
    expect(seen).toBe(1);
    expect(sent).toHaveLength(2);
  });

  it("reports nothing for frames without a cup at the mouth", async () => {
    let seen = 0;
    const analysis = drinkAnalysis(CONFIG, async () => {}, async () => void seen++, () => 0);
    for (let i = 0; i < 6; i++) analysis.add(frame({ drink: { ...sip, objects: [] } }), 40);
    await analysis.end();
    expect(seen).toBe(0);
  });
});
