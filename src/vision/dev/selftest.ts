// Dev-only self-test (reached through vision-dev.html, never part of the production build).
// It loads the bundled models in the real worker and runs inference on a synthetic canvas frame.
// It never touches the camera: there is no media-device call anywhere in this file.

import { createVisionClient } from "../client";

/** The worker must live longer than this (the bundle's logging flush runs every 60 s). */
const KEEP_ALIVE_MS = 75_000;

const out = document.getElementById("result")!;

/** A plain gradient with a few shapes: not a person, so the expected result is "nobody found". */
function syntheticFrame(): HTMLCanvasElement {
  const canvas = document.createElement("canvas");
  canvas.width = 640;
  canvas.height = 480;
  const g = canvas.getContext("2d")!;
  const gradient = g.createLinearGradient(0, 0, 640, 480);
  gradient.addColorStop(0, "#335");
  gradient.addColorStop(1, "#ccd");
  g.fillStyle = gradient;
  g.fillRect(0, 0, 640, 480);
  g.fillStyle = "#c96";
  g.beginPath();
  g.ellipse(320, 200, 70, 90, 0, 0, Math.PI * 2);
  g.fill();
  g.fillRect(200, 300, 240, 180);
  return canvas;
}

async function run(): Promise<Record<string, unknown>> {
  const started = performance.now();
  const client = await createVisionClient();
  const loaded = performance.now();
  const bitmap = await createImageBitmap(syntheticFrame());
  const metrics = await client.analyze(bitmap);
  const done = performance.now();
  // A drink-watch frame: loads the object detector on first use and runs all three models.
  const drinkMetrics = await client.analyze(await createImageBitmap(syntheticFrame()), { drink: "always" });
  const drinkDone = performance.now();
  // Keep the worker alive past the 60 s flush timer of the vendored bundle's logging client, still
  // analysing a frame every 5 s, so the script can assert that nothing remote was requested meanwhile.
  while (performance.now() - started < KEEP_ALIVE_MS) {
    await new Promise((resolve) => setTimeout(resolve, 5000));
    await client.analyze(await createImageBitmap(syntheticFrame()));
  }
  client.close();
  return {
    ok: true,
    // A transferred bitmap is detached in this page (width 0): the worker owns, and closes, the only copy.
    bitmapDetachedHere: bitmap.width === 0,
    metrics,
    drinkMetrics,
    drinkFirstFrameMs: Math.round(drinkDone - done),
    aliveMs: Math.round(performance.now() - started),
    modelLoadMs: Math.round(loaded - started),
    inferenceMs: Math.round(done - loaded),
  };
}

run().then(
  (result) => {
    out.textContent = JSON.stringify(result);
    document.body.dataset.done = "1";
  },
  (e: unknown) => {
    out.textContent = JSON.stringify({ ok: false, error: String(e) });
    document.body.dataset.done = "1";
  },
);
