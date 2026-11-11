// Entry point of settings.html. The backend opens this page either as the settings window or, at the
// first start, with `?view=onboarding` to show the first-run guide.

import { finishOnboarding, getPanel } from "./api";
import { createCameraSection, type CameraSection } from "./camera-section";
import { h } from "./dom";
import { renderOnboarding } from "./onboarding";
import { renderSettings } from "./settings-view";
import "./settings.css";
import { blockBrowserMenu } from "../no-browser-menu";

blockBrowserMenu();

const root = document.getElementById("app")!;
const firstRun = new URLSearchParams(window.location.search).get("view") === "onboarding";

/** Nothing could be read (guidelines.toml missing, or the backend not answering): say so, and offer to retry. */
/** The error page's camera section polls the backend; it is stopped when the page is replaced. */
let errorCamera: CameraSection | null = null;

function renderError(reason: string): void {
  errorCamera?.dispose();
  // Without the guidelines the camera stays off, but a saved consent must still be revocable here.
  const camera = (errorCamera = createCameraSection({ withCalibration: false, calibrated: false, noGuidelines: true }));
  root.replaceChildren(
    h(
      "section",
      { class: "card error-card" },
      h("h1", { text: "Non riesco a leggere le impostazioni" }),
      h("p", { text: "Senza il file delle linee guida Buddy non può mostrare né cambiare i promemoria." }),
      h("p", { class: "help", text: reason }),
      h(
        "div",
        { class: "buttons" },
        h("button", { type: "button", text: "Riprova", onclick: () => void start() }),
        firstRun ? h("button", { type: "button", class: "secondary", text: "Salta la guida", onclick: () => void finishOnboarding().catch(() => undefined) }) : null,
      ),
    ),
    h("section", { class: "card" }, h("h2", { text: "Camera" }), camera.el),
  );
}

async function start(): Promise<void> {
  try {
    const panel = await getPanel();
    errorCamera?.dispose();
    errorCamera = null;
    if (firstRun) renderOnboarding(root, panel);
    else renderSettings(root, panel);
  } catch (e) {
    renderError(String(e));
  }
}

void start();
