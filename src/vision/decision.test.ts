import { describe, expect, it } from "vitest";
import { BASELINE, EMPTY, frame } from "./fixtures.test-util";
import { decide, majority, type DecisionConfig } from "./decision";

const CONFIG: DecisionConfig = { headForwardRatio: 0.15, roundedShouldersDrop: 0.12, tooCloseCm: 45, assumedDistanceCm: 60 };
const slouch = frame({ eyeDistance: 0.13, neckRatio: 0.4 });

describe("majority", () => {
  it("needs strictly more than half", () => {
    expect(majority([true, true, false])).toBe(true);
    expect(majority([true, false, false])).toBe(false);
    expect(majority([true, false])).toBe(false);
    expect(majority([])).toBe(false);
  });
});

describe("decide", () => {
  it("raises no alarm for one isolated slouched sample out of three", () => {
    const d = decide([frame(), slouch, frame()], BASELINE, CONFIG);
    expect(d.postureBad).toBe(false);
  });

  it("flags posture when two of three samples are bad", () => {
    const d = decide([slouch, frame(), slouch], BASELINE, CONFIG);
    expect(d.postureBad).toBe(true);
  });

  it("flags 'too close' by majority, and not for a single lean-in", () => {
    const near = frame({ eyeDistance: 0.25 }); // 24 cm at 60 cm calibration
    expect(decide([near, near, frame()], BASELINE, CONFIG).tooClose).toBe(true);
    expect(decide([near, frame(), frame()], BASELINE, CONFIG).tooClose).toBe(false);
  });

  it("reports the median distance", () => {
    const d = decide([frame({ eyeDistance: 0.1 }), frame({ eyeDistance: 0.12 }), frame({ eyeDistance: 0.2 })], BASELINE, CONFIG);
    expect(d.distanceCm).toBeCloseTo(50, 5);
  });

  it("counts as present if any sample sees someone, without guessing posture from that one sample", () => {
    const d = decide([EMPTY, EMPTY, frame()], BASELINE, CONFIG);
    expect(d.present).toBe(true);
    expect(d.postureBad).toBeNull();
    expect(d.tooClose).toBeNull();
  });

  it("is absent only when no sample sees anyone, and then says nothing about posture or distance", () => {
    const d = decide([EMPTY, EMPTY, EMPTY], BASELINE, CONFIG);
    expect(d.present).toBe(false);
    expect(d.postureBad).toBeNull();
    expect(d.tooClose).toBeNull();
    expect(d.distanceCm).toBeNull();
  });

  it("does not guess posture or distance without a calibration", () => {
    const d = decide([slouch, slouch, slouch], null, CONFIG);
    expect(d.present).toBe(true);
    expect(d.postureBad).toBeNull();
    expect(d.tooClose).toBeNull();
  });

  it("says nothing about a measure that most samples could not see", () => {
    const blind = frame({ neckRatio: null });
    expect(decide([blind, blind, slouch], BASELINE, CONFIG).postureBad).toBeNull();
  });
});
