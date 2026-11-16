import { afterEach, describe, expect, it, vi } from "vitest";
import { limitButtons, MAX_BUTTONS, type BubbleButton } from "./bubble";

const buttons = (n: number): BubbleButton[] =>
  Array.from({ length: n }, (_, i) => ({ label: `b${i + 1}`, onClick: () => {} }));
const names = (list: BubbleButton[]) => list.map((b) => b.label);

describe("limitButtons", () => {
  afterEach(() => vi.restoreAllMocks());

  it("keeps every button when they fit", () => {
    const error = vi.spyOn(console, "error").mockImplementation(() => {});
    expect(names(limitButtons(buttons(MAX_BUTTONS)))).toEqual(["b1", "b2", "b3", "b4", "b5"]);
    expect(error).not.toHaveBeenCalled();
  });

  it("when too many, logs an error and keeps the first ones plus the last two", () => {
    const error = vi.spyOn(console, "error").mockImplementation(() => {});
    expect(names(limitButtons(buttons(MAX_BUTTONS + 2)))).toEqual(["b1", "b2", "b3", "b6", "b7"]);
    expect(error).toHaveBeenCalledTimes(1);
  });
});
