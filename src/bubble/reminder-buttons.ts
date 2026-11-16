import type { BubbleButton } from "./bubble";

/** The parts of a reminder that decide which buttons it gets. */
export interface ReminderButtonsView {
  /** Eyes reminder: seconds of the guided "look far" countdown; null when none is offered. */
  break_seconds: number | null;
  offers_stretch: boolean;
  postpone_minutes: number;
}

export interface ReminderActions {
  eyeBreak: () => void;
  done: () => void;
  stretch: () => void;
  postpone: () => void;
  ignore: () => void;
}

/** The buttons of a reminder, in order: Comincio (eyes), Fatto, Stretching, Tra N min, Ignora. Pure: no DOM, no backend. */
export function reminderButtons(view: ReminderButtonsView, actions: ReminderActions): BubbleButton[] {
  return [
    ...(view.break_seconds ? [{ label: "Comincio", onClick: actions.eyeBreak }] : []),
    { label: "Fatto", onClick: actions.done },
    ...(view.offers_stretch ? [{ label: "Stretching", onClick: actions.stretch }] : []),
    { label: `Tra ${view.postpone_minutes} min`, onClick: actions.postpone },
    { label: "Ignora", onClick: actions.ignore },
  ];
}
