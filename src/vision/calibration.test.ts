import { describe, expect, it } from "vitest";
import { EMPTY, earsFrame, frame } from "./fixtures.test-util";
import { makeBaseline, median, suggestMode } from "./calibration";

describe("median", () => {
  it("takes the middle value, or the mean of the two middle ones", () => {
    expect(median([3, 1, 2])).toBe(2);
    expect(median([4, 1, 2, 3])).toBe(2.5);
    expect(median([])).toBeNull();
  });
});

describe("makeBaseline", () => {
  it("stores the median of each number over the usable samples", () => {
    const samples = [frame({ eyeDistance: 0.1 }), frame({ eyeDistance: 0.12 }), frame({ eyeDistance: 0.5 }), EMPTY, frame({ eyeDistance: 0.11 })];
    const baseline = makeBaseline(samples, 3)!;
    expect(baseline.eyeDistance).toBeCloseTo(0.115, 5);
    expect(baseline.shoulderWidth).toBeCloseTo(0.4, 5);
    expect(baseline.neckRatio).toBeCloseTo(0.5, 5);
  });

  it("is null when too few samples show the face and the shoulders", () => {
    expect(makeBaseline([frame(), frame(), EMPTY, EMPTY, frame({ neckRatio: null })], 3)).toBeNull();
  });

  it("works with headphones on: no pupils in any sample, the ears are enough", () => {
    const baseline = makeBaseline([earsFrame({ eyeDistance: null }), earsFrame({ eyeDistance: null }), earsFrame({ eyeDistance: null })], 3)!;
    expect(baseline).toEqual({ eyeDistance: null, shoulderWidth: 0.4, neckRatio: 0.5, headWidth: 0.2 });
  });

  it("is null when the samples show neither the ears nor the pupils", () => {
    expect(makeBaseline([frame({ eyeDistance: null }), frame({ eyeDistance: null }), frame({ eyeDistance: null })], 3)).toBeNull();
  });

  it("contains only numbers", () => {
    const baseline = makeBaseline([earsFrame(), earsFrame({ headWidth: 0.22 }), earsFrame({ headWidth: 0.18 })], 3)!;
    expect(baseline.headWidth).toBeCloseTo(0.2, 5);
    expect(Object.values(baseline).every((v) => typeof v === "number")).toBe(true);
    expect(Object.keys(baseline).sort()).toEqual(["eyeDistance", "headWidth", "neckRatio", "shoulderWidth"]);
  });
});

describe("suggestMode", () => {
  it("suggests the continuous mode only for a light analysis", () => {
    expect(suggestMode(20, 60)).toBe("always");
    expect(suggestMode(60, 60)).toBe("always");
    expect(suggestMode(61, 60)).toBe("sometimes");
  });

  it("falls back to the recommended mode when the cost is unknown", () => {
    expect(suggestMode(null, 60)).toBe("sometimes");
  });
});
