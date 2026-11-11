// The settings window: a sidebar of topics and one page at a time. Every change goes to the backend,
// which checks it against the ranges of guidelines.toml and answers with the whole panel, so what is
// shown is always what is saved.

import mascotUrl from "../../assets/sprites/coral/idle-1.svg?url";
import { changeSetting, drinkNow, getPanel, openRuleSource, type Change, type IntervalRule, type PanelView, type RuleSourcesView } from "./api";
import { createCameraSection } from "./camera-section";
import { h } from "./dom";
import { createMessage, createStepper, createSwitch } from "./fields";
import { createGlass } from "./glass";
import { parseCallApps } from "./logic";
import { CALL_APPS_HELP, DISCLAIMER, PRIVACY_PROMISE, STRICT_MODE_HELP } from "./texts";

/** One rule's sources: who says it, the page, and where the sources disagree with the first idea. */
function sourcesBlock(rule: RuleSourcesView): HTMLElement {
  const message = createMessage();
  return h(
    "details",
    { class: "rule-sources" },
    h("summary", { text: rule.rule }),
    h("p", { class: "help", text: rule.basis }),
    rule.discrepancy ? h("p", { class: "help warn", text: `Differenze rispetto all'idea iniziale: ${rule.discrepancy}` }) : null,
    h(
      "ul",
      {},
      ...rule.sources.map((source) =>
        h(
          "li",
          {},
          h("span", { text: `${source.organisation}: ` }),
          // A button, not an <a href>: nothing is loaded or prefetched; a click asks the backend to open the page.
          h("button", {
            type: "button",
            class: "link",
            text: source.title,
            title: source.url,
            onclick: () => {
              message.clear();
              openRuleSource(source.url).catch((e) => message.show("error", `Non riesco ad aprire il link: ${String(e)}`));
            },
          }),
        ),
      ),
    ),
    message.el,
  );
}

interface Page {
  id: string;
  title: string;
  el: HTMLElement;
}

const page = (id: string, title: string, intro: string | null, ...children: (Node | null)[]): Page => ({
  id,
  title,
  el: h("section", { class: "page", id: `page-${id}`, "aria-labelledby": `title-${id}` }, h("h1", { id: `title-${id}`, text: title }), intro ? h("p", { class: "intro", text: intro }) : null, ...children),
});

export function renderSettings(root: HTMLElement, initial: PanelView): void {
  const updaters: ((panel: PanelView) => void)[] = [];
  const refresh = (panel: PanelView): void => updaters.forEach((update) => update(panel));
  const apply = async (change: Change): Promise<void> => refresh(await changeSetting(change));

  // Oggi: the glass, the goal next to it, and the rest of the day.
  const glass = createGlass();
  const amount = h("p", { class: "amount" });
  const ofGoal = h("p", { class: "of-goal" });
  const drinkMessage = createMessage();
  const drinkButton = h("button", {
    type: "button",
    class: "primary water",
    text: "Ho bevuto un bicchiere",
    onclick: () => {
      drinkMessage.clear();
      drinkNow()
        .then(() => getPanel())
        .then(refresh)
        .catch((e) => drinkMessage.show("error", String(e)));
    },
  });
  const goal = createStepper({ id: "water-goal", label: "Obiettivo del giorno", unit: "ml", step: 250, view: initial.water_goal, save: (ml) => apply({ kind: "water_goal", ml }) });
  const counts = h("ul", { class: "counts" });
  const renderToday = (panel: PanelView): void => {
    glass.set(panel.stats.ml, panel.water_goal.value);
    amount.textContent = `${Math.round(panel.stats.ml)} ml`;
    const left = Math.max(0, panel.water_goal.value - panel.stats.ml);
    ofGoal.textContent = left > 0 ? `di ${panel.water_goal.value} ml: ne mancano ${Math.round(left)}` : `obiettivo di ${panel.water_goal.value} ml raggiunto`;
    const s = panel.stats;
    const items: [number, string, string][] = [
      [s.eye_breaks, "pausa per gli occhi", "pause per gli occhi"],
      [s.movement_breaks, "pausa di movimento", "pause di movimento"],
      [s.stretch_sessions, "sessione di stretching", "sessioni di stretching"],
      [s.postponed, "promemoria rimandato", "promemoria rimandati"],
      [s.ignored, "promemoria ignorato", "promemoria ignorati"],
    ];
    counts.replaceChildren(...items.map(([n, one, many]) => h("li", { class: n === 0 ? "zero" : "" }, h("strong", { text: String(n) }), h("span", { text: n === 1 ? one : many }))));
    goal.update(panel.water_goal);
  };
  renderToday(initial);
  updaters.push(renderToday);
  const today = page(
    "today",
    "Oggi",
    null,
    h("div", { class: "water" }, glass.el, h("div", { class: "water-text" }, amount, ofGoal, drinkButton, drinkMessage.el)),
    goal.el,
    h("h2", { text: "Le pause di oggi" }),
    counts,
  );

  // Promemoria: the three intervals and the call apps.
  const interval = (id: string, label: string, help: string, rule: IntervalRule, pick: (p: PanelView) => PanelView["eyes_interval"]): HTMLElement => {
    const stepper = createStepper({ id, label, help, unit: "min", step: 5, view: pick(initial), save: (minutes) => apply({ kind: "interval", rule, minutes }) });
    updaters.push((panel) => stepper.update(pick(panel)));
    return stepper.el;
  };
  const appsInput = h("textarea", { id: "call-apps", rows: 4, spellcheck: false, value: initial.call_apps.join("\n") });
  const appsMessage = createMessage();
  let appsShown = appsInput.value;
  updaters.push((panel) => {
    if (appsInput.value === appsShown) appsInput.value = panel.call_apps.join("\n");
    appsShown = panel.call_apps.join("\n");
  });
  // Saved when the box is left, like the steppers: no separate button.
  appsInput.addEventListener("change", () => {
    appsMessage.clear();
    apply({ kind: "call_apps", apps: parseCallApps(appsInput.value) }).then(
      () => appsMessage.show("ok", "Salvato."),
      (e) => appsMessage.show("error", String(e)),
    );
  });
  const reminders = page(
    "reminders",
    "Promemoria",
    "Conto il tempo che passi al PC. Se ti alzi per un po', il conteggio riparte da zero.",
    interval("interval-eyes", "Pausa per gli occhi", `Guarda lontano per ${initial.eyes_break_seconds} secondi.`, "eyes", (p) => p.eyes_interval),
    interval("interval-hydration", "Un sorso d'acqua", "Con la camera accesa, ti vedo bere da solo.", "hydration", (p) => p.hydration_interval),
    interval("interval-movement", "Alzati e muoviti", "Con lo stretching guidato, se ti va.", "movement", (p) => p.movement_interval),
    h("h2", { text: "Durante le chiamate" }),
    h("p", { class: "help", text: CALL_APPS_HELP }),
    h("label", { for: "call-apps", class: "visually-hidden", text: "App di chiamata, una per riga" }),
    appsInput,
    appsMessage.el,
  );

  // Camera
  const camera = createCameraSection({ withCalibration: true, calibrated: initial.calibrated });
  updaters.push((panel) => camera.setCalibrated(panel.calibrated));
  const cameraPage = page("camera", "Camera", "Facoltativa. Mi aiuta a capire come sei seduto, quanto sei vicino allo schermo e quando bevi.", camera.el);

  // Pausa rigida
  const strictMessage = createMessage();
  const strict = createSwitch({
    id: "strict-mode",
    label: "Pausa rigida",
    checked: initial.strict_mode,
    onchange: (on) => {
      strictMessage.clear();
      apply({ kind: "strict_mode", on }).catch((e) => {
        strictMessage.show("error", String(e));
        strict.input.checked = !on;
      });
    },
  });
  updaters.push((panel) => (strict.input.checked = panel.strict_mode));
  const strictPage = page("strict", "Pausa rigida", "Per chi da solo non si alza mai.", strict.el, h("p", { class: "help", text: STRICT_MODE_HELP }), strictMessage.el);

  // Info
  const info = page(
    "info",
    "Info",
    null,
    h("p", { class: "disclaimer", text: DISCLAIMER }),
    h("h2", { text: "Privacy" }),
    ...PRIVACY_PROMISE.map((text) => h("p", { text })),
    h("h2", { text: "Da dove vengono i consigli" }),
    h("p", { class: "help", text: "Ogni intervallo viene da una fonte pubblica (in inglese). Il link si apre nel browser solo se lo clicchi." }),
    ...initial.sources.map(sourcesBlock),
  );

  const pages = [today, reminders, cameraPage, strictPage, info];
  const nav = h("nav", { class: "sidebar", "aria-label": "Sezioni" });
  const content = h("main", { class: "content" });
  const tabs = pages.map((p) =>
    h("button", {
      type: "button",
      class: "nav-item",
      text: p.title,
      "aria-controls": `page-${p.id}`,
      onclick: () => show(p),
    }),
  );
  function show(p: Page): void {
    tabs.forEach((tab, i) => tab.setAttribute("aria-current", pages[i] === p ? "page" : "false"));
    content.replaceChildren(p.el);
    content.scrollTop = 0;
  }
  nav.append(h("div", { class: "brand" }, h("img", { src: mascotUrl, alt: "", width: 40, height: 40 }), h("span", { text: "Buddy" })), ...tabs);
  root.replaceChildren(h("div", { class: "shell" }, nav, content));
  show(today);

  // The numbers of "Oggi" change while the window is open; ask again now and then.
  window.setInterval(() => {
    getPanel().then(refresh, (e) => console.error("get_panel failed", e));
  }, 30_000);
}
