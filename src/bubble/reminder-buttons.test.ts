import { describe, expect, it } from "vitest";
import { MAX_BUTTONS } from "./bubble";
import { reminderButtons, type ReminderButtonsView } from "./reminder-buttons";

const actions = {
  eyeBreak: () => {},
  done: () => {},
  stretch: () => {},
  postpone: () => {},
  ignore: () => {},
};

const view = (over: Partial<ReminderButtonsView> = {}): ReminderButtonsView => ({
  break_seconds: null,
  offers_stretch: false,
  postpone_minutes: 5,
  ...over,
});

const labels = (v: ReminderButtonsView) => reminderButtons(v, actions).map((b) => b.label);

describe("reminderButtons", () => {
  it("lists all five buttons in order, ending with Ignora", () => {
    expect(labels(view({ break_seconds: 20, offers_stretch: true }))).toEqual([
      "Comincio",
      "Fatto",
      "Stretching",
      "Tra 5 min",
      "Ignora",
    ]);
  });

  it("has only the always-present buttons when no optional one is offered", () => {
    expect(labels(view())).toEqual(["Fatto", "Tra 5 min", "Ignora"]);
  });

  it("uses the postpone minutes of the view", () => {
    expect(labels(view({ postpone_minutes: 10 }))).toContain("Tra 10 min");
  });

  it("never returns more buttons than the bubble holds, whatever the combination", () => {
    for (const break_seconds of [null, 20]) {
      for (const offers_stretch of [false, true]) {
        expect(reminderButtons(view({ break_seconds, offers_stretch }), actions).length).toBeLessThanOrEqual(MAX_BUTTONS);
      }
    }
  });

  it("wires each button to its own action", () => {
    const calls: string[] = [];
    const wired = {
      eyeBreak: () => calls.push("eyeBreak"),
      done: () => calls.push("done"),
      stretch: () => calls.push("stretch"),
      postpone: () => calls.push("postpone"),
      ignore: () => calls.push("ignore"),
    };
    reminderButtons(view({ break_seconds: 20, offers_stretch: true }), wired).forEach((b) => b.onClick());
    expect(calls).toEqual(["eyeBreak", "done", "stretch", "postpone", "ignore"]);
  });
});
