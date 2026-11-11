import { describe, expect, it } from "vitest";
import { createDrinkWatcher, isDrinkingFrame, type DrinkCues, type DrinkObject } from "./drink";

// A 640x480 frame (aspect 4:3): a head 0.2 frames wide, mouth at the centre, shoulders lower down.
const cup = (over: Partial<DrinkObject> = {}): DrinkObject => ({ label: "cup", score: 0.7, x: 0.45, y: 0.45, w: 0.1, h: 0.15, ...over });
const cues = (over: Partial<DrinkCues> = {}): DrinkCues => ({
  aspect: 4 / 3,
  mouth: { x: 0.5, y: 0.45 },
  headWidth: 0.2,
  wrists: [{ x: 0.5, y: 0.62 }],
  shoulderY: 0.7,
  objects: [cup()],
  ...over,
});

describe("isDrinkingFrame with the classifier's second opinion", () => {
  it("lets the classifier veto an object at the mouth when it sees no vessel at all", () => {
    expect(isDrinkingFrame(cues({ vessel: 0.01 }))).toBe(false);
  });

  it("keeps the object when the classifier sees a vessel, even faintly", () => {
    expect(isDrinkingFrame(cues({ vessel: 0.04 }))).toBe(true);
  });

  it("has no say when it did not run", () => {
    expect(isDrinkingFrame(cues({ vessel: null }))).toBe(true);
    expect(isDrinkingFrame(cues())).toBe(true);
  });

  it("counts a frame on the classifier alone when it is sure and a hand is above the shoulders", () => {
    expect(isDrinkingFrame(cues({ objects: [], vessel: 0.3, handUp: true }))).toBe(true);
  });

  it("does not count a sure classifier without a hand up: a bottle standing in view is no drink", () => {
    expect(isDrinkingFrame(cues({ objects: [], vessel: 0.8, handUp: false }))).toBe(false);
    expect(isDrinkingFrame(cues({ objects: [], vessel: 0.8 }))).toBe(false);
  });

  it("does not count a faint classifier alone, hand up or not", () => {
    expect(isDrinkingFrame(cues({ objects: [], vessel: 0.1, handUp: true }))).toBe(false);
  });
});

describe("isDrinkingFrame", () => {
  it("sees a cup held at the mouth", () => {
    expect(isDrinkingFrame(cues())).toBe(true);
  });

  it("ignores a bottle standing on the desk below the shoulders", () => {
    expect(isDrinkingFrame(cues({ objects: [cup({ label: "bottle", y: 0.75, h: 0.25 })], wrists: [] }))).toBe(false);
  });

  it("ignores a cup far from the mouth, even if held up", () => {
    expect(isDrinkingFrame(cues({ objects: [cup({ x: 0.05, y: 0.3 })], wrists: [{ x: 0.1, y: 0.45 }] }))).toBe(false);
  });

  it("needs a hand on the object when the wrists are visible", () => {
    expect(isDrinkingFrame(cues({ wrists: [{ x: 0.95, y: 0.95 }] }))).toBe(false);
  });

  it("accepts the cup at the mouth when the hands are out of the frame", () => {
    expect(isDrinkingFrame(cues({ wrists: [] }))).toBe(true);
  });

  it("says nothing without a mouth, a head size or an object", () => {
    expect(isDrinkingFrame(cues({ mouth: null }))).toBe(false);
    expect(isDrinkingFrame(cues({ headWidth: null }))).toBe(false);
    expect(isDrinkingFrame(cues({ objects: [] }))).toBe(false);
  });
});

describe("createDrinkWatcher", () => {
  it("counts a drink after two drinking frames close together, once", () => {
    const w = createDrinkWatcher();
    expect(w.add(true, 0)).toBe(false);
    expect(w.add(true, 800)).toBe(true);
    expect(w.add(true, 1600)).toBe(false);
  });

  it("reports one drink for a whole continuous episode of drinking frames", () => {
    const w = createDrinkWatcher();
    const results = [0, 800, 1600, 2400, 3200, 4000, 4800, 5600, 6400, 7200].map((t) => w.add(true, t));
    expect(results.filter(Boolean)).toHaveLength(1);
  });

  it("re-arms after a gap longer than withinMs and reports the next drink", () => {
    const w = createDrinkWatcher();
    expect(w.add(true, 0)).toBe(false);
    expect(w.add(true, 800)).toBe(true);
    expect(w.add(false, 6000)).toBe(false);
    expect(w.add(true, 60_000)).toBe(false); // needs fresh frames again
    expect(w.add(true, 60_800)).toBe(true);
  });

  it("does not re-arm after a gap shorter than withinMs", () => {
    const w = createDrinkWatcher();
    expect(w.add(true, 0)).toBe(false);
    expect(w.add(true, 800)).toBe(true);
    expect(w.add(false, 3000)).toBe(false);
    expect(w.add(true, 4000)).toBe(false);
    expect(w.add(true, 4800)).toBe(false);
  });

  it("does not join two drinking frames too far apart", () => {
    const w = createDrinkWatcher();
    expect(w.add(true, 0)).toBe(false);
    expect(w.add(false, 2000)).toBe(false);
    expect(w.add(true, 10_000)).toBe(false);
    expect(w.add(true, 10_400)).toBe(true);
  });
});
