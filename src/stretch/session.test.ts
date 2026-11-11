import { describe, expect, it } from "vitest";
import { animationFor, formatClock, positionAt, type Exercise } from "./session";

const EXERCISES: Exercise[] = [
  { name: "Collo", instructions: "Inclina la testa.", seconds: 10 },
  { name: "Spalle", instructions: "Ruota le spalle.", seconds: 20 },
  { name: "Schiena", instructions: "Allungati.", seconds: 30 },
];

describe("positionAt", () => {
  it("starts on the first exercise with the whole sequence ahead", () => {
    const p = positionAt(EXERCISES, 0);
    expect(p).toMatchObject({ index: 0, exerciseRemaining: 10, totalRemaining: 60, finished: false });
  });

  it("counts down inside an exercise", () => {
    const p = positionAt(EXERCISES, 4);
    expect(p).toMatchObject({ index: 0, exerciseRemaining: 6, totalRemaining: 56 });
  });

  it("moves to the next exercise exactly at the boundary", () => {
    expect(positionAt(EXERCISES, 9.9).index).toBe(0);
    const p = positionAt(EXERCISES, 10);
    expect(p).toMatchObject({ index: 1, exerciseRemaining: 20, totalRemaining: 50 });
    expect(positionAt(EXERCISES, 30).index).toBe(2);
  });

  it("finishes at the total length and stays on the last exercise afterwards", () => {
    for (const elapsed of [60, 61, 10_000]) {
      const p = positionAt(EXERCISES, elapsed);
      expect(p).toMatchObject({ index: 2, exerciseRemaining: 0, totalRemaining: 0, finished: true });
    }
  });
});

describe("formatClock", () => {
  it("shows minutes and seconds", () => {
    expect(formatClock(7)).toBe("0:07");
    expect(formatClock(75)).toBe("1:15");
  });

  it("rounds up so the display never shows 0:00 before the end", () => {
    expect(formatClock(0.2)).toBe("0:01");
    expect(formatClock(0)).toBe("0:00");
  });

  it("never shows a negative time", () => {
    expect(formatClock(-3)).toBe("0:00");
  });
});

describe("animationFor", () => {
  it("maps each animation word to its own mascot state", () => {
    expect(animationFor({ animation: "shoulders" })).toBe("stretch_shoulders");
    expect(animationFor({ animation: "neck" })).toBe("stretch_neck");
    expect(animationFor({ animation: "wrists" })).toBe("stretch_wrists");
    expect(animationFor({ animation: "back" })).toBe("stretch");
  });

  it("falls back to the original stretch when the word is missing or unknown", () => {
    expect(animationFor({})).toBe("stretch");
    expect(animationFor({ animation: "cartwheel" })).toBe("stretch");
  });
});
