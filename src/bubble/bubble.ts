export interface BubbleButton {
  label: string;
  onClick: () => void;
}

export interface BubbleOptions {
  text: string;
  /** A second, smaller line under the text (e.g. "ti guardo: quando bevi lo segno io"). */
  note?: string;
  /** At most MAX_BUTTONS; with more, the last two are kept (see `limitButtons`). Pressing one closes the bubble, then runs its action. */
  buttons?: BubbleButton[];
  /** A persistent bubble ignores clicks on its body: only its buttons close it (used for reminders). */
  persistent?: boolean;
  /** Hides itself after this many milliseconds (for a passing remark nobody has to answer). */
  autoHideMs?: number;
}

export interface Bubble {
  show(options: BubbleOptions): void;
  /** Replaces the text of the open bubble without rebuilding its buttons (used by the stretching countdown). */
  setText(text: string): void;
  /** A large line under the text, for a countdown ("3", "0:20"); empty hides it. `show` clears it. */
  setBig(value: string): void;
  hide(): void;
}

export const MAX_BUTTONS = 5;

/**
 * Fits a button list into MAX_BUTTONS. Too many is a bug in the caller: it is logged, and the last two
 * (postpone and ignore on a reminder) are kept together with the first ones that fit, so they never vanish.
 */
export function limitButtons(list: BubbleButton[]): BubbleButton[] {
  if (list.length <= MAX_BUTTONS) return list;
  console.error(`bubble: ${list.length} buttons, at most ${MAX_BUTTONS} fit; dropping from the middle`);
  return [...list.slice(0, MAX_BUTTONS - 2), ...list.slice(-2)];
}

/**
 * A speech bubble. The ✕, or a click anywhere on it, dismisses it (unless persistent); a button closes it and runs its action.
 * The element carries data-hit-region so clicks land on it while the rest of the window is click-through.
 */
export function createBubble(container: HTMLElement): Bubble {
  const root = document.createElement("div");
  root.className = "bubble";
  root.dataset.hitRegion = "";
  root.hidden = true;
  const text = document.createElement("p");
  const big = document.createElement("p");
  big.className = "bubble-big";
  const note = document.createElement("p");
  note.className = "bubble-note";
  const buttons = document.createElement("div");
  buttons.className = "bubble-buttons";
  // An evident way out for the bubbles that may be dismissed (a reminder is answered with its buttons instead).
  const close = document.createElement("button");
  close.className = "bubble-close";
  close.type = "button";
  close.textContent = "✕";
  close.title = "Chiudi";
  close.setAttribute("aria-label", "Chiudi");
  close.addEventListener("click", (event) => {
    event.stopPropagation();
    hide();
  });
  root.append(close, text, big, note, buttons);
  container.appendChild(root);

  let persistent = false;
  let autoHide: number | undefined;
  root.addEventListener("click", () => {
    if (!persistent) hide();
  });

  function hide(): void {
    window.clearTimeout(autoHide);
    root.hidden = true;
  }

  function show(options: BubbleOptions): void {
    // A new bubble takes over: the previous one's timer must not close it.
    window.clearTimeout(autoHide);
    if (options.autoHideMs) autoHide = window.setTimeout(hide, options.autoHideMs);
    persistent = options.persistent ?? false;
    close.hidden = persistent;
    root.classList.toggle("closable", !persistent);
    text.textContent = options.text;
    big.textContent = "";
    note.textContent = options.note ?? "";
    buttons.replaceChildren(
      ...limitButtons(options.buttons ?? []).map((b) => {
        const el = document.createElement("button");
        el.textContent = b.label;
        el.addEventListener("click", (event) => {
          event.stopPropagation();
          hide();
          b.onClick();
        });
        return el;
      }),
    );
    root.hidden = false;
  }

  function setText(value: string): void {
    text.textContent = value;
  }

  function setBig(value: string): void {
    big.textContent = value;
  }

  return { show, setText, setBig, hide };
}
