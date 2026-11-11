// The first-run guide: who Buddy is, the water goal, the camera choice (default "Spenta") and how to
// use the mascot. It can be skipped at every step; both "Inizia" and "Salta" save that the guide is
// done (the backend does, and never shows it again).

import { createRigPlayer } from "../mascot/rig-player";
import type { MascotState } from "../mascot/sprite-set";
import { changeSetting, finishOnboarding, type PanelView } from "./api";
import { createCameraSection } from "./camera-section";
import { h } from "./dom";
import { createMessage, createStepper } from "./fields";
import { createGlass } from "./glass";
import { DISCLAIMER } from "./texts";

interface Step {
  title: string;
  /** What the live mascot on the stage does during this step. */
  mascot: MascotState;
  build(): { el: HTMLElement; dispose?: () => void };
}

// Small line icons for the first step (drawn here: nothing is fetched).
const icon = (paths: string): string =>
  `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${paths}</svg>`;
const ICON_EYE = icon('<path d="M2.5 12s3.5-6.5 9.5-6.5S21.5 12 21.5 12 18 18.5 12 18.5 2.5 12 2.5 12z"/><circle cx="12" cy="12" r="2.8"/>');
const ICON_DROP = icon('<path d="M12 3.2c3.2 3.9 6 7 6 10.3a6 6 0 0 1-12 0c0-3.3 2.8-6.4 6-10.3z"/>');
const ICON_STEP = icon('<circle cx="13" cy="4.5" r="1.8"/><path d="M9 21l2.2-6-2.7-2.6 1.3-4.6 3.6 1.2 2 2.6 2.8.6M6.5 13.5l1.4-4.2 2-1.5M13.6 15.2l2.4 5.8"/>');

function promise(iconSvg: string, tone: string, text: string): HTMLElement {
  const badge = h("span", { class: `badge ${tone}` });
  badge.innerHTML = iconSvg;
  return h("li", {}, badge, h("span", { text }));
}

export function renderOnboarding(root: HTMLElement, panel: PanelView): void {
  let index = 0;
  const feedback = createMessage();
  // The stage and its live mascot are built once and stay while the steps change under them.
  const mascotEl = h("div", { class: "guide-mascot" });
  const mascot = createRigPlayer(mascotEl);
  const main = h("div", { class: "guide-main" });
  root.replaceChildren(
    h(
      "div",
      { class: "guide" },
      h("div", { class: "guide-stage" }, mascotEl, h("button", { type: "button", class: "link guide-skip", text: "Salta la guida", onclick: () => void finish() })),
      main,
    ),
  );

  const steps: Step[] = [
    {
      title: "Ciao, sono Buddy",
      mascot: "wave",
      build: () => ({
        el: h(
          "div",
          {},
          h("p", { class: "intro", text: "Vivo sul tuo desktop e, mentre lavori o giochi, ti ricordo tre cose:" }),
          h(
            "ul",
            { class: "promises" },
            promise(ICON_EYE, "", `Riposare gli occhi, ogni ${panel.eyes_interval.value} minuti`),
            promise(ICON_DROP, "blue", "Bere un sorso d'acqua"),
            promise(ICON_STEP, "", "Alzarti e muoverti un po'"),
          ),
          h("p", { text: "Non ti interrompo durante una partita o una chiamata, e ogni promemoria si può rimandare. Tutto resta sul tuo PC: niente account, niente internet." }),
          h("p", { class: "help", text: DISCLAIMER }),
        ),
      }),
    },
    {
      title: "Quanta acqua al giorno?",
      mascot: "drink",
      build: () => {
        const glass = createGlass();
        glass.set(panel.water_goal.value, panel.water_goal.max);
        const goal = createStepper({
          id: "onboarding-goal",
          label: "Il tuo obiettivo",
          help: "Un punto di partenza: decidi tu. Lo cambi quando vuoi.",
          unit: "ml",
          step: 250,
          view: panel.water_goal,
          save: async (ml) => {
            panel = await changeSetting({ kind: "water_goal", ml });
            goal.update(panel.water_goal);
            glass.set(panel.water_goal.value, panel.water_goal.max);
          },
        });
        return { el: h("div", { class: "water" }, glass.el, h("div", {}, goal.el)) };
      },
    },
    {
      title: "La camera, se vuoi",
      mascot: "look_far",
      build: () => {
        const camera = createCameraSection({ withCalibration: false, calibrated: panel.calibrated });
        return {
          el: h(
            "div",
            {},
            h("p", { class: "intro", text: "Con la camera mi accorgo se sei curvo, troppo vicino allo schermo, e ti vedo bere senza che tu debba dirmelo. Resta spenta finché non acconsenti." }),
            camera.el,
          ),
          dispose: () => camera.dispose(),
        };
      },
    },
    {
      title: "Come usarmi",
      mascot: "happy",
      build: () => ({
        el: h(
          "ul",
          { class: "how" },
          h("li", {}, h("strong", { text: "Trascinami " }), h("span", { text: "dove vuoi: mi ricordo il posto." })),
          h("li", {}, h("strong", { text: "Cliccami " }), h("span", { text: "per vedere quanta acqua hai bevuto oggi." })),
          h("li", {}, h("strong", { text: "Tasto destro " }), h("span", { text: "per «Ho bevuto», «Pausa» e «Impostazioni»." })),
          h("li", {}, h("strong", { text: "«Esci» " }), h("span", { text: "sta nell'icona di Buddy vicino all'orologio." })),
        ),
      }),
    },
  ];

  let current: ReturnType<Step["build"]> | null = null;

  async function finish(): Promise<void> {
    feedback.clear();
    try {
      await finishOnboarding();
    } catch (e) {
      feedback.show("error", `Non sono riuscito a salvare che la guida è finita: ${String(e)} Puoi chiudere la finestra: la guida tornerà al prossimo avvio.`);
    }
  }

  function go(delta: number): void {
    feedback.clear();
    current?.dispose?.();
    index += delta;
    draw();
  }

  function draw(): void {
    const step = steps[index];
    current = step.build();
    const last = index === steps.length - 1;
    mascot.playState(step.mascot, true);
    main.replaceChildren(
      h("h1", { text: step.title }),
      h("div", { class: "guide-body" }, current.el),
      feedback.el,
      h(
        "nav",
        { class: "wizard-nav" },
        h("div", { class: "dots", role: "img", "aria-label": `Passo ${index + 1} di ${steps.length}` }, ...steps.map((_, i) => h("span", i === index ? { "aria-current": "step" } : {}))),
        h("span", { class: "spacer" }),
        index > 0 ? h("button", { type: "button", class: "secondary", text: "Indietro", onclick: () => go(-1) }) : null,
        h("button", { type: "button", id: "onboarding-next", text: last ? "Inizia!" : "Avanti", onclick: () => (last ? void finish() : go(1)) }),
      ),
    );
  }

  draw();
}
