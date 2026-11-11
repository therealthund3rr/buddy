import { describe, expect, it } from "vitest";
import { BASELINE, EARS_BASELINE, earsFrame, frame } from "./fixtures.test-util";
import { estimateDistanceCm, isTooClose } from "./distance";

describe("estimateDistanceCm", () => {
  it("returns the calibration distance at the baseline face size", () => {
    expect(estimateDistanceCm(frame(), BASELINE, 60)).toBeCloseTo(60, 5);
  });

  it("halves the distance when the face is twice as big", () => {
    expect(estimateDistanceCm(frame({ eyeDistance: 0.2 }), BASELINE, 60)).toBeCloseTo(30, 5);
  });

  it("doubles it when the face is half as big", () => {
    expect(estimateDistanceCm(frame({ eyeDistance: 0.05 }), BASELINE, 60)).toBeCloseTo(120, 5);
  });

  it("is null without a face or with a nonsense size", () => {
    expect(estimateDistanceCm(frame({ eyeDistance: null }), BASELINE, 60)).toBeNull();
    expect(estimateDistanceCm(frame({ eyeDistance: 0 }), BASELINE, 60)).toBeNull();
    expect(estimateDistanceCm(frame(), { ...BASELINE, eyeDistance: 0 }, 60)).toBeNull();
  });

  it("goes by the ears when the calibration has them, even with the irises lost", () => {
    // Leaning in: the face model loses the irises, the pose model still gives the ears, twice as far apart.
    expect(estimateDistanceCm(earsFrame({ eyeDistance: null, headWidth: 0.4 }), EARS_BASELINE, 60)).toBeCloseTo(30, 5);
  });

  it("prefers the ears to the pupils when both are there", () => {
    expect(estimateDistanceCm(earsFrame({ eyeDistance: 0.2, headWidth: 0.2 }), EARS_BASELINE, 60)).toBeCloseTo(60, 5);
  });

  it("falls back to the pupils when a frame has no ears", () => {
    expect(estimateDistanceCm(earsFrame({ headWidth: null, eyeDistance: 0.2 }), EARS_BASELINE, 60)).toBeCloseTo(30, 5);
  });
});

describe("isTooClose", () => {
  it("is true only below the limit", () => {
    expect(isTooClose(44, 45)).toBe(true);
    expect(isTooClose(45, 45)).toBe(false);
    expect(isTooClose(80, 45)).toBe(false);
  });
});
