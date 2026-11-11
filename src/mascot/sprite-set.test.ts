import { describe, expect, it } from "vitest";
import { loadSpriteSet, STATES } from "./sprite-set";

describe("sprite sets", () => {
  it("both skins define every state the code can ask for", () => {
    for (const name of ["coral", "default"]) {
      const set = loadSpriteSet(name);
      for (const state of STATES) expect(set.states[state].frames.length, `${name}/${state}`).toBeGreaterThan(0);
    }
  });

  it("a skin without the per-exercise stretches plays its plain stretch instead", () => {
    const set = loadSpriteSet("default");
    expect(set.states.stretch_neck).toEqual(set.states.stretch);
    expect(set.states.stretch_wrists).toEqual(set.states.stretch);
    expect(set.states.stretch_shoulders).toEqual(set.states.stretch);
  });
});
