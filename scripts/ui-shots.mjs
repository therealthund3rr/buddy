// Dev tool: screenshots of Buddy's pages with a fake backend, for reviewing the interface without
// running the app. Opens the Vite dev server's pages in headless Edge, replaces Tauri's IPC with
// canned answers (no camera, no real data) and saves one PNG per view.
//
// Needs the Vite dev server on port 1420 (`npm run dev`).
// Usage: node scripts/ui-shots.mjs <output-dir> [theme: light|dark] [path-to-msedge.exe]

import { spawn } from "node:child_process";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const out = process.argv[2] ?? "ui-shots";
const theme = process.argv[3] ?? "light";
const edge = process.argv[4] ?? "C:/Program Files (x86)/Microsoft/EdgeCore/157.0.4341.42/msedge.exe";
const port = 9334;
const profile = mkdtempSync(join(tmpdir(), "buddy-shots-"));
mkdirSync(out, { recursive: true });

// The fake backend, injected before any page script runs. `SCENE` picks the mascot's bubble.
const fake = (scene) => `
(() => {
  const range = (value, def, min, max) => ({ value, default: def, min, max, custom: value !== def });
  const panel = {
    eyes_interval: range(20, 20, 20, 60), hydration_interval: range(60, 60, 30, 120), movement_interval: range(60, 60, 30, 60),
    eyes_break_seconds: 20, water_goal: range(2000, 2000, 1000, 4000), strict_mode: false,
    call_apps: ["zoom", "teams", "webex", "meet"], calibrated: true, onboarding_done: true,
    stats: { drinks: 4, ml: 1000, eye_breaks: 6, movement_breaks: 2, stretch_sessions: 1, postponed: 1, ignored: 0 },
    sources: [
      { rule: "Pausa occhi", basis: "Regola 20-20-20", discrepancy: null, sources: [{ organisation: "American Academy of Ophthalmology", title: "Computers, Digital Devices and Eye Strain", url: "https://www.aao.org/" }] },
      { rule: "Acqua", basis: "Assunzione adeguata EFSA", discrepancy: null, sources: [{ organisation: "EFSA", title: "Dietary reference values for water", url: "https://www.efsa.europa.eu/" }] },
    ],
  };
  const camera = { mode: "sometimes", consent: true, available: true, active: false, testing: false, suggested: "always", tests_done: 1 };
  const reminder = { id: 1, text: "Ehi, è ora di un sorso d'acqua. E già che ci sei, guarda lontano per 20 secondi.", mascot: "drink", bubble_only: false, insistent: false, offers_stretch: false, postpone_minutes: 5, watch_drink: true, break_seconds: null };
  const eyes = { id: 2, text: "Guarda lontano per 20 secondi: rilassa gli occhi.", mascot: "look_far", bubble_only: false, insistent: false, offers_stretch: false, postpone_minutes: 5, watch_drink: false, break_seconds: 20 };
  const answers = {
    get_panel: panel, change_setting: panel, camera_status: camera, get_paused: false,
    get_ui_state: { user_idle: false, reminder: ${scene === "reminder" ? "reminder" : scene === "eyes" ? "eyes" : "null"} },
    get_progress: { text: "Oggi hai bevuto 1000 ml su 2000 ml.", ml: 1000, goal_ml: 2000, glass_ml: 250 },
    get_vision_config: null, camera_report_available: camera, set_hit_regions: null,
  };
  let next = 1;
  window.__TAURI_INTERNALS__ = {
    metadata: { currentWindow: { label: "main" }, currentWebview: { windowLabel: "main", label: "main" } },
    transformCallback: (cb) => { const id = next++; window["_" + id] = cb; return id; },
    unregisterCallback: () => {},
    invoke: async (cmd) => (cmd.startsWith("plugin:") ? next++ : answers[cmd] ?? null),
    convertFileSrc: (p) => p,
  };
})();`;

const views = [
  { name: "settings", url: "settings.html", width: 620, height: 780 },
  { name: "settings-reminders", url: "settings.html", width: 620, height: 780, press: [".nav-item:nth-of-type(2)", 1] },
  { name: "settings-camera", url: "settings.html", width: 620, height: 780, press: [".nav-item:nth-of-type(3)", 1] },
  { name: "onboarding-1", url: "settings.html?view=onboarding", width: 560, height: 780 },
  { name: "onboarding-2", url: "settings.html?view=onboarding", width: 560, height: 780, press: ["#onboarding-next", 1] },
  { name: "onboarding-3", url: "settings.html?view=onboarding", width: 560, height: 780, press: ["#onboarding-next", 2] },
  { name: "onboarding-4", url: "settings.html?view=onboarding", width: 560, height: 780, press: ["#onboarding-next", 3] },
  { name: "mascot-reminder", url: "index.html", width: 320, height: 420, scene: "reminder" },
  { name: "mascot-eyes", url: "index.html", width: 320, height: 420, scene: "eyes", wait: 1500 },
  { name: "mascot-eyes-lead-in", url: "index.html", width: 320, height: 420, scene: "eyes", press: [".bubble-buttons button", 1] },
  { name: "mascot-eyes-timer", url: "index.html", width: 320, height: 420, scene: "eyes", press: [".bubble-buttons button", 1], wait: 4500 },
  { name: "mascot-progress", url: "index.html", width: 320, height: 420, scene: "progress", click: "#mascot" },
  { name: "overlay", url: "overlay.html", width: 1280, height: 720 },
];

const child = spawn(edge, ["--headless=new", "--no-first-run", `--user-data-dir=${profile}`, `--remote-debugging-port=${port}`, "--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE localhost", "about:blank"], { stdio: "ignore" });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
try {
  let target;
  for (let i = 0; i < 50 && !target; i++) {
    await sleep(200);
    target = await fetch(`http://127.0.0.1:${port}/json/list`).then((r) => r.json()).then((l) => l.find((t) => t.type === "page")).catch(() => undefined);
  }
  if (!target) throw new Error("Edge did not start");
  const ws = new WebSocket(target.webSocketDebuggerUrl);
  await new Promise((resolve, reject) => ((ws.onopen = resolve), (ws.onerror = reject)));
  let nextId = 0;
  const waiting = new Map();
  ws.onmessage = (e) => {
    const msg = JSON.parse(e.data);
    if (msg.id && waiting.has(msg.id)) waiting.get(msg.id)(msg.result);
    if (msg.method === "Runtime.exceptionThrown") console.log("page exception:", msg.params.exceptionDetails.exception?.description ?? msg.params.exceptionDetails.text);
  };
  const send = (method, params = {}) => new Promise((resolve) => { const id = ++nextId; waiting.set(id, resolve); ws.send(JSON.stringify({ id, method, params })); });
  await send("Page.enable");
  await send("Runtime.enable");
  await send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-color-scheme", value: theme }] });
  let script = null;
  for (const view of views) {
    if (script) await send("Page.removeScriptToEvaluateOnNewDocument", { identifier: script });
    script = (await send("Page.addScriptToEvaluateOnNewDocument", { source: fake(view.scene) })).identifier;
    await send("Emulation.setDeviceMetricsOverride", { width: view.width, height: view.height, deviceScaleFactor: 1, mobile: false });
    await send("Page.navigate", { url: `http://localhost:1420/${view.url}` });
    await sleep(1500);
    if (view.press) {
      const [selector, times] = view.press;
      for (let i = 0; i < times; i++) {
        await send("Runtime.evaluate", { expression: `document.querySelector(${JSON.stringify(selector)}).click()` });
        await sleep(300);
      }
    }
    if (view.click) {
      await send("Runtime.evaluate", { expression: `(() => { const el = document.querySelector(${JSON.stringify(view.click)}); const r = el.getBoundingClientRect(); const o = { bubbles: true, button: 0, clientX: r.x + 5, clientY: r.y + 5, screenX: r.x + 5, screenY: r.y + 5 }; el.dispatchEvent(new MouseEvent("mousedown", o)); window.dispatchEvent(new MouseEvent("mouseup", o)); })()` });
      await sleep(600);
    }
    if (view.wait) await sleep(view.wait);
    const shot = await send("Page.captureScreenshot", { format: "png", captureBeyondViewport: false });
    writeFileSync(join(out, `${view.name}-${theme}.png`), Buffer.from(shot.data, "base64"));
    console.log("saved", view.name);
  }
} finally {
  child.kill();
  await sleep(500);
  rmSync(profile, { recursive: true, force: true });
}
