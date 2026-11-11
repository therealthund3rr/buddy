// Reusable form pieces for the settings window and the guide.

import { h } from "./dom";
import type { ValueView } from "./api";
import { parseWholeNumber, rangeHint } from "./logic";

/** A line of feedback under a control: "ok" (saved), "error" or plain. */
export interface Message {
  show(kind: "ok" | "error" | "info", text: string): void;
  clear(): void;
  el: HTMLElement;
}

export function createMessage(): Message {
  const el = h("p", { class: "message", role: "status", hidden: true });
  return {
    el,
    show(kind, text) {
      el.className = `message ${kind}`;
      el.textContent = text;
      el.hidden = false;
    },
    clear() {
      el.hidden = true;
      el.textContent = "";
    },
  };
}

export interface NumberField {
  el: HTMLElement;
  /** Shows the value now in force; leaves alone what the user is in the middle of typing. */
  update(view: ValueView): void;
  /** Reads, checks and saves what is typed. */
  submit(): Promise<boolean>;
}

/**
 * A number with its range, a "Salva" button and a "Predefinito" button. The text typed is checked
 * here for a quick answer, and checked again by the backend, whose refusal is shown as it is.
 * `save` gets the number (or `null` for the default) and resolves when it is stored.
 */
export function createNumberField(opts: {
  id: string;
  label: string;
  unit: string;
  view: ValueView;
  save: (value: number | null) => Promise<void>;
  /** Hide the Save/Default buttons (the guide saves when the user moves on). */
  buttons?: boolean;
}): NumberField {
  let range = opts.view;
  let shown = String(range.value);
  const input = h("input", { id: opts.id, type: "text", inputMode: "numeric", value: shown, autocomplete: "off", size: 6 });
  const hint = h("span", { class: "hint", text: rangeHint(range, opts.unit) });
  const message = createMessage();

  async function submit(): Promise<boolean> {
    const parsed = parseWholeNumber(input.value, range, opts.unit);
    if (!parsed.ok) {
      message.show("error", parsed.error);
      return false;
    }
    try {
      await opts.save(parsed.value);
      message.show("ok", "Salvato.");
      return true;
    } catch (e) {
      message.show("error", String(e));
      return false;
    }
  }

  async function reset(): Promise<void> {
    try {
      await opts.save(null);
      message.show("ok", `Ripristinato il valore predefinito (${range.default}).`);
    } catch (e) {
      message.show("error", String(e));
    }
  }

  const form = h(
    "form",
    {
      class: "field-row",
      onsubmit: (event: Event) => {
        event.preventDefault();
        void submit();
      },
    },
    h("label", { for: opts.id, text: opts.label }),
    h("span", { class: "inputs" }, input, h("span", { class: "unit", text: opts.unit })),
    opts.buttons === false ? null : h("button", { type: "submit", text: "Salva" }),
    opts.buttons === false ? null : h("button", { type: "button", class: "secondary", text: "Predefinito", onclick: () => void reset() }),
  );
  const el = h("div", { class: "field" }, form, hint, message.el);

  return {
    el,
    submit,
    update(view) {
      range = view;
      hint.textContent = rangeHint(range, opts.unit);
      // Only replace the text if the user has not edited it since it was last shown.
      if (input.value === shown) input.value = String(view.value);
      shown = String(view.value);
    },
  };
}

/** A checkbox with a label and a help line under it. */
export function createCheckbox(opts: { id: string; label: string; help?: string; checked: boolean; onchange: (checked: boolean) => void }): { el: HTMLElement; input: HTMLInputElement } {
  const input = h("input", { id: opts.id, type: "checkbox", checked: opts.checked, onchange: () => opts.onchange(input.checked) });
  const el = h("div", { class: "check" }, h("label", {}, input, h("span", { text: opts.label })), opts.help ? h("p", { class: "help", text: opts.help }) : null);
  return { el, input };
}

export interface Stepper {
  el: HTMLElement;
  /** Shows the value now in force (the backend's answer). */
  update(view: ValueView): void;
}

/**
 * A number with − and + buttons that saves at once, within the range the backend sends. The value
 * can also be typed (saved on Enter or when leaving the box). "Ripristina" appears only when the
 * value is not the default. `save` gets the number, or `null` for the default.
 */
export function createStepper(opts: { id: string; label: string; help?: string; unit: string; step: number; view: ValueView; save: (value: number | null) => Promise<void> }): Stepper {
  let view = opts.view;
  const message = createMessage();
  const input = h("input", { id: opts.id, class: "stepper-value", type: "text", inputMode: "numeric", autocomplete: "off", value: String(view.value), "aria-describedby": `${opts.id}-range` });
  const minus = h("button", { type: "button", class: "round", "aria-label": `Meno ${opts.step} ${opts.unit}`, text: "−", onclick: () => void commit(view.value - opts.step) });
  const plus = h("button", { type: "button", class: "round", "aria-label": `Più ${opts.step} ${opts.unit}`, text: "+", onclick: () => void commit(view.value + opts.step) });
  const reset = h("button", { type: "button", class: "link", text: `Ripristina ${opts.view.default}`, onclick: () => void save(null) });
  const range = h("span", { id: `${opts.id}-range`, class: "range" });

  async function save(value: number | null): Promise<void> {
    message.clear();
    try {
      await opts.save(value);
    } catch (e) {
      message.show("error", String(e));
      input.value = String(view.value);
    }
  }

  function commit(value: number): Promise<void> {
    const clamped = Math.min(view.max, Math.max(view.min, value));
    if (clamped === view.value) {
      input.value = String(view.value);
      return Promise.resolve();
    }
    return save(clamped);
  }

  function typed(): void {
    const parsed = parseWholeNumber(input.value, view, opts.unit);
    if (parsed.ok) void commit(parsed.value);
    else if (input.value.trim() !== String(view.value)) {
      message.show("error", parsed.error);
      input.value = String(view.value);
    }
  }
  input.addEventListener("change", typed);
  input.addEventListener("keydown", (event) => {
    if (event.key === "Enter") input.blur();
  });

  function render(): void {
    input.value = String(view.value);
    minus.disabled = view.value <= view.min;
    plus.disabled = view.value >= view.max;
    reset.hidden = !view.custom;
    reset.textContent = `Ripristina ${view.default} ${opts.unit}`;
    range.textContent = `da ${view.min} a ${view.max}`;
  }
  render();

  const el = h(
    "div",
    { class: "stepper-field" },
    h("div", { class: "stepper-text" }, h("label", { for: opts.id, text: opts.label }), opts.help ? h("p", { class: "help", text: opts.help }) : null),
    h("div", { class: "stepper" }, minus, h("span", { class: "stepper-box" }, input, h("span", { class: "unit", text: opts.unit })), plus),
    h("div", { class: "stepper-meta" }, range, reset),
    message.el,
  );
  return {
    el,
    update(next) {
      view = next;
      render();
    },
  };
}

/** An on/off switch (a checkbox styled as a switch) with its label and an optional help line. */
export function createSwitch(opts: { id: string; label: string; help?: string; checked: boolean; onchange: (checked: boolean) => void }): { el: HTMLElement; input: HTMLInputElement } {
  const input = h("input", { id: opts.id, type: "checkbox", role: "switch", class: "switch-input", checked: opts.checked, onchange: () => opts.onchange(input.checked) });
  const el = h(
    "div",
    { class: "switch-field" },
    h("label", { class: "switch", for: opts.id }, h("span", { class: "switch-label", text: opts.label }), input, h("span", { class: "switch-track", "aria-hidden": "true" })),
    opts.help ? h("p", { class: "help", text: opts.help }) : null,
  );
  return { el, input };
}
