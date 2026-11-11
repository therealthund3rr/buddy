import { describe, expect, it } from "vitest";
import { BASELINE, EARS_BASELINE, EMPTY, earsFrame, frame } from "./fixtures.test-util";
import { isPostureBad, postureScore } from "./posture";

const CONFIG = { headForwardRatio: 0.15, roundedShouldersDrop: 0.12 };

describe("postureScore", () => {
  it("is zero in the baseline pose", () => {
    expect(postureScore(frame(), BASELINE)).toEqual({ headForward: 0, rounded: 0 });
  });

  it("grows when the face gets bigger against the shoulders (head forward)", () => {
    const score = postureScore(frame({ eyeDistance: 0.13 }), BASELINE)!;
    expect(score.headForward).toBeCloseTo(0.3, 5);
    expect(score.rounded).toBe(0);
  });

  it("does not blame the head when the whole body just comes closer", () => {
    // Face and shoulders both 30 % bigger: same posture, nearer the screen.
    const score = postureScore(frame({ eyeDistance: 0.13, shoulderWidth: 0.52 }), BASELINE)!;
    expect(score.headForward).toBeCloseTo(0, 5);
  });

  it("grows when the nose sinks towards the shoulders (rounded shoulders)", () => {
    const score = postureScore(frame({ neckRatio: 0.4 }), BASELINE)!;
    expect(score.rounded).toBeCloseTo(0.2, 5);
  });

  it("is null when a landmark is missing", () => {
    expect(postureScore(EMPTY, BASELINE)).toBeNull();
    expect(postureScore(frame({ neckRatio: null }), BASELINE)).toBeNull();
    expect(postureScore(frame({ eyeDistance: null }), BASELINE)).toBeNull();
  });

  it("judges a slouch from the ears when the face model has lost the irises", () => {
    // What the test recording showed: slouching, no irises in 96% of the frames, ears always there.
    const score = postureScore(earsFrame({ eyeDistance: null, headWidth: 0.3, neckRatio: 0.3 }), EARS_BASELINE)!;
    expect(score.headForward).toBeCloseTo(0.5, 5);
    expect(score.rounded).toBeCloseTo(0.4, 5);
  });

  it("does not judge while a hand is raised (the arm moves the shoulder and hides the head)", () => {
    expect(postureScore(earsFrame({ headWidth: 0.3, neckRatio: 0.3, handRaised: true }), EARS_BASELINE)).toBeNull();
  });

  it("reads a turned head (ears closer together) as less forward, never as more", () => {
    expect(postureScore(earsFrame({ headWidth: 0.12 }), EARS_BASELINE)!.headForward).toBeLessThan(0);
  });
});

describe("isPostureBad", () => {
  it("is false at the baseline and for small deviations", () => {
    expect(isPostureBad({ headForward: 0, rounded: 0 }, CONFIG)).toBe(false);
    expect(isPostureBad({ headForward: 0.14, rounded: 0.11 }, CONFIG)).toBe(false);
  });

  it("is true when either score passes its threshold", () => {
    expect(isPostureBad({ headForward: 0.2, rounded: 0 }, CONFIG)).toBe(true);
    expect(isPostureBad({ headForward: 0, rounded: 0.2 }, CONFIG)).toBe(true);
  });

  it("is false when the person sits further back or taller than the baseline", () => {
    expect(isPostureBad({ headForward: -0.3, rounded: -0.3 }, CONFIG)).toBe(false);
  });
});
