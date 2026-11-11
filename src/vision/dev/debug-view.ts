// Dev-only camera debug window (vision-debug.html, never part of the production build). While it is
// open the backend sends the camera windows here instead of to the mascot, so the live picture can be
// shown with the MediaPipe points over it. The stream is opened by the same session code as the
// mascot's (one getUserMedia, in stream.ts, behind the backend's gate); frames stay in memory and
// are only shown: nothing here reads pixels back or stores anything.

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { drinkAnalysis, monitoringAnalysis, type WindowAnalysis } from "../analysis";
import { createVisionClient, type VisionClient } from "../client";
import type { Decision } from "../decision";
import { estimateDistanceCm } from "../distance";
import { drinkChecks, isDrinkingFrame } from "../drink";
import { isPostureBad, postureScore } from "../posture";
import { startWindow, type Running } from "../session";
import type { CameraStatus, Grant, Metrics, VisionConfig } from "../types";

const stage = document.getElementById("stage")!;
const canvas = document.getElementById("points") as HTMLCanvasElement;
const ctx = canvas.getContext("2d")!;
const table = document.getElementById("frame")!;
const log = document.getElementById("log")!;
const note = document.getElementById("note")!;
const drinkState = document.getElementById("drink-state")!;
document.getElementById("watch-drink")!.addEventListener("click", () => {
  invoke<boolean>("vision_debug_watch_drink")
    .then((ok) => {
      drinkState.textContent = ok ? "in attesa della finestra..." : "rifiutato: serve consenso e una modalità diversa da Spenta, senza pausa";
    })
    .catch((e) => (drinkState.textContent = String(e)));
});

// Pose landmark pairs drawn as the skeleton (MediaPipe pose indexes: 0 nose, 2/5 eyes, 7/8 ears,
// 11/12 shoulders, 13/14 elbows, 15/16 wrists, 23/24 hips).
const BONES: [number, number][] = [
  [11, 12], [11, 13], [13, 15], [12, 14], [14, 16], [11, 23], [12, 24], [23, 24], [0, 2], [0, 5], [2, 7], [5, 8],
];
/** Face model indexes of the two iris centres (the ones the distance uses). */
const IRISES = [468, 473];

let client: Promise<VisionClient> | null = null;
let running: Running | null = null;
let config: VisionConfig | null = null;
let frames = 0;

const getClient = (): Promise<VisionClient> => {
  client ??= createVisionClient().catch((e) => {
    client = null;
    throw e;
  });
  return client;
};

function line(text: string): void {
  const time = new Date().toLocaleTimeString("it-IT");
  log.textContent = `${time}  ${text}\n${log.textContent ?? ""}`.split("\n").slice(0, 200).join("\n");
  // The same line (numbers only) goes to the dev terminal, so the thresholds can be tuned from it.
  invoke("vision_debug_log", { text }).catch(() => {});
}

const fmt = (n: number | null | undefined, digits = 3): string => (n === null || n === undefined ? "-" : n.toFixed(digits));
const flag = (ok: boolean, yes = "sì", no = "no"): string => `<span class="${ok ? "yes" : "no"}">${ok ? yes : no}</span>`;

function drawPoints(m: Metrics): void {
  ctx.clearRect(0, 0, canvas.width, canvas.height);
  const px = (p: { x: number; y: number }): [number, number] => [p.x * canvas.width, p.y * canvas.height];
  const pose = m.points?.pose;
  if (pose) {
    ctx.strokeStyle = "#4cf";
    ctx.lineWidth = 3;
    for (const [a, b] of BONES) {
      if (!pose[a] || !pose[b]) continue;
      ctx.beginPath();
      ctx.moveTo(...px(pose[a]));
      ctx.lineTo(...px(pose[b]));
      ctx.stroke();
    }
    ctx.fillStyle = "#4cf";
    pose.slice(0, 25).forEach((p) => {
      ctx.beginPath();
      ctx.arc(...px(p), 4, 0, Math.PI * 2);
      ctx.fill();
    });
  }
  const drink = m.drink;
  if (drink) {
    // Cups, glasses and bottles found, with their label and score; the mouth as a green dot.
    ctx.lineWidth = 2;
    ctx.font = "14px Segoe UI";
    for (const o of drink.objects) {
      ctx.strokeStyle = "#7f7";
      ctx.strokeRect(o.x * canvas.width, o.y * canvas.height, o.w * canvas.width, o.h * canvas.height);
    }
    if (drink.mouth) {
      ctx.fillStyle = "#7f7";
      ctx.beginPath();
      ctx.arc(...px(drink.mouth), 6, 0, Math.PI * 2);
      ctx.fill();
    }
  }
  const face = m.points?.face;
  if (face) {
    ctx.fillStyle = "rgba(255, 200, 80, 0.6)";
    face.forEach((p) => ctx.fillRect(...px(p), 1.5, 1.5));
    ctx.fillStyle = "#f44";
    IRISES.forEach((i) => {
      if (!face[i]) return;
      ctx.beginPath();
      ctx.arc(...px(face[i]), 5, 0, Math.PI * 2);
      ctx.fill();
    });
  }
}

function showFrame(m: Metrics, ms: number): void {
  frames++;
  drawPoints(m);
  const rows: [string, string][] = [
    ["fotogramma", String(frames)],
    ["analisi", `${ms.toFixed(0)} ms`],
    ["presente", flag(m.present)],
    ["corpo (pose)", flag(m.points?.pose != null)],
    ["volto (face)", flag(m.points?.face != null)],
    ["distanza occhi", fmt(m.eyeDistance)],
    ["distanza orecchie", fmt(m.headWidth)],
    ["larghezza spalle", fmt(m.shoulderWidth)],
    ["inclinazione spalle", `${fmt(m.shoulderTiltDeg, 1)}°`],
    ["collo (naso/spalle)", fmt(m.neckRatio)],
  ];
  const baseline = config?.baseline ?? null;
  if (config && baseline) {
    const score = postureScore(m, baseline);
    const cm = estimateDistanceCm(m, baseline, config.assumedDistanceCm);
    const bad = score ? isPostureBad(score, config) : null;
    rows.push(
      ["testa avanti", `${fmt(score?.headForward)} (soglia ${config.headForwardRatio})`],
      ["spalle curve", `${fmt(score?.rounded)} (soglia ${config.roundedShouldersDrop})`],
      ["postura", bad === null ? "-" : flag(!bad, "ok", "scorretta")],
      ["distanza stimata", cm === null ? "-" : `${cm.toFixed(0)} cm (troppo vicino sotto ${config.tooCloseCm.toFixed(0)})`],
    );
  } else {
    rows.push(["calibrazione", '<span class="muted">non fatta: postura e distanza non calcolate</span>']);
  }
  if (m.drink) {
    const d = m.drink;
    rows.push(
      ["oggetti", d.objects.map((o) => `${o.label} ${(o.score * 100).toFixed(0)}%`).join(", ") || "nessuno"],
      ["bocca / polsi", `${d.mouth ? "sì" : "no"} / ${d.wrists.length}`],
      ["classificatore (bottiglia, tazza...)", `${d.vessel == null ? "-" : (d.vessel * 100).toFixed(0) + "%"}, mano sopra le spalle: ${d.handUp ? "sì" : "no"}`],
      ["sta bevendo", flag(isDrinkingFrame(d))],
    );
  }
  table.innerHTML = rows.map(([k, v]) => `<tr><td>${k}</td><td>${v}</td></tr>`).join("");
  const missing = [m.points?.pose ? "" : "corpo", m.points?.face ? "" : "volto"].filter(Boolean).join(" e ");
  const score = config?.baseline ? postureScore(m, config.baseline) : null;
  line(
    `${m.present ? "presente" : "ASSENTE "}  ${ms.toFixed(0).padStart(4)} ms  ${missing ? `manca ${missing}` : "corpo e volto"}` +
      `  occhi=${fmt(m.eyeDistance)} orecchie=${fmt(m.headWidth)} spalle=${fmt(m.shoulderWidth)} collo=${fmt(m.neckRatio)} incl=${fmt(m.shoulderTiltDeg, 1)}` +
      `  avanti=${fmt(score?.headForward)} curve=${fmt(score?.rounded)}` +
      (m.drink
        ? `  oggetti=${m.drink.objects.map((o) => `${o.label}:${(o.score * 100).toFixed(0)}`).join(",") || "-"} bocca=${m.drink.mouth ? 1 : 0} polsi=${m.drink.wrists.length} vaso=${m.drink.vessel == null ? "-" : (m.drink.vessel * 100).toFixed(0)} su=${m.drink.handUp ? 1 : 0} beve=${isDrinkingFrame(m.drink) ? 1 : 0}` +
          // One group per object: N near the mouth, R raised above the shoulders, H held by a hand; lower case = test failed.
          ` prove=${drinkChecks(m.drink).map((t) => (t.near ? "N" : "n") + (t.raised ? "R" : "r") + (t.held ? "H" : "h")).join(",") || "-"} dist=${drinkDistances(m.drink)} t=${Math.round(performance.now())}`
        : ""),
  );
}

function showVideo(video: HTMLVideoElement | null): void {
  stage.querySelector("video")?.remove();
  if (video) stage.prepend(video);
  else ctx.clearRect(0, 0, canvas.width, canvas.height);
}

async function sendDecision(decision: Decision): Promise<void> {
  line(`DECISIONE presente=${decision.present} postura scorretta=${decision.postureBad} troppo vicino=${decision.tooClose} distanza=${fmt(decision.distanceCm, 0)}`);
  // Still reported to the backend: the app keeps behaving as it would with the mascot holding the camera.
  await invoke("camera_report_metrics", { report: decision }).catch((e) => line(`camera_report_metrics: ${String(e)}`));
}

/**
 * For the terminal: for every object, how far the mouth and the nearest wrist are from its box, in
 * head widths (0 = inside), and how far the box's top is above (+) the shoulder line. The numbers behind N, R and H.
 */
function drinkDistances(d: NonNullable<Metrics["drink"]>): string {
  const head = d.headWidth;
  if (!head || d.objects.length === 0) return "-";
  const gap = (p: { x: number; y: number }, o: { x: number; y: number; w: number; h: number }): number => {
    const dx = Math.max(o.x - p.x, 0, p.x - (o.x + o.w));
    // y is in frame heights: divide by the aspect to get frame widths, like the head width.
    const dy = Math.max(o.y - p.y, 0, p.y - (o.y + o.h)) / d.aspect;
    return Math.hypot(dx, dy) / head;
  };
  return d.objects
    .map((o) => {
      const mouth = d.mouth ? gap(d.mouth, o).toFixed(1) : "?";
      const wrist = d.wrists.length ? Math.min(...d.wrists.map((w) => gap(w, o))).toFixed(1) : "?";
      const above = d.shoulderY === null ? "?" : ((d.shoulderY - o.y) / d.aspect / head).toFixed(1);
      return `m${mouth}/w${wrist}/s${above}/${(o.w / head).toFixed(1)}x${(o.h / d.aspect / head).toFixed(1)}`;
    })
    .join(",");
}

const windowListener = listen<Grant>("camera-window", (event) => {
  const grant = event.payload;
  running?.stop();
  line(`finestra ${grant.id} (${grant.purpose}) aperta`);
  let analysis: WindowAnalysis | null = null;
  const ready = invoke<VisionConfig>("get_vision_config").then((c) => {
    config = c;
    // A calibration asked by the mascot is only shown here, not saved: close this window to calibrate.
    // The drink watcher also runs in monitoring windows that watch for drinks ("always on" mode).
    analysis =
      grant.purpose === "calibration"
        ? null
        : grant.watch_drink
          ? drinkAnalysis(c, sendDecision, () =>
              invoke<{ text: string } | null>("camera_report_drink").then(
                (p) => {
                  if (!p) {
                    line("bevuta vista di nuovo: stessa bevuta, non contata");
                    return;
                  }
                  drinkState.textContent = `BEVUTA VISTA: ${p.text}`;
                  line("BEVUTA VISTA (registrata come «Ho bevuto»)");
                },
                (e) => line(`camera_report_drink: ${String(e)}`),
              ),
            )
          : grant.purpose === "monitoring"
            ? monitoringAnalysis(c, sendDecision)
            : null;
    if (grant.purpose === "drink") drinkState.textContent = "ti guardo: bevi un sorso...";
  });
  running = startWindow(grant, {
    client: getClient,
    onMetrics: (metrics, ms) => {
      showFrame(metrics, ms);
      void ready.then(() => analysis?.add(metrics, ms));
    },
    onEnd: () => ready.then(() => analysis?.end()).finally(() => line(`finestra ${grant.id} chiusa`)),
    debug: { onVideo: showVideo },
  });
  // `target`: only windows sent to this page (a bare listen() also hears the mascot's).
}, { target: "vision-debug" });
void listen<number>("camera-stop", (event) => {
  if (running?.id === event.payload) running.stop();
});
window.addEventListener("pagehide", () => running?.stop());
// Listening now: ask the backend to hand the camera over (a window sent before this point was lost).
// A calibration still goes to the mascot, which saves it; this page stays dark for those seconds.
void windowListener.then(() => invoke("vision_debug_ready")).catch((e) => line(`vision_debug_ready: ${String(e)}`));

invoke<CameraStatus>("camera_status")
  .then((s) => {
    if (!s.consent) note.textContent = "Manca il consenso alla camera: dallo nelle Impostazioni.";
    else if (s.mode !== "always") note.textContent = "Per vedere la camera di continuo scegli «Sempre attiva» nelle Impostazioni (con «Ogni tanto» la vedi solo durante le rilevazioni).";
  })
  .catch((e) => line(`camera_status: ${String(e)}`));
