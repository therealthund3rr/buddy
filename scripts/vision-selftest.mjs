// Runs the dev-only vision self-test (vision-dev.html) in headless Edge and checks the outcome.
// It needs the Vite dev server on port 1420 (`npm run dev`) and never touches the camera: the page
// it opens has no media-device call, and headless Edge has no camera to grant anyway.
//
// Usage: node scripts/vision-selftest.mjs [path-to-msedge.exe]
// Checks: the page reports ok, the models loaded and ran on the synthetic frame, and no request made
// by the page or by its worker (both are watched through the DevTools Network domain) goes anywhere
// but localhost. Edge's own background chatter (updates, experiments) is not the page and is not counted.

import { spawn } from "node:child_process";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const edge = process.argv[2] ?? "C:/Program Files (x86)/Microsoft/EdgeCore/157.0.4341.42/msedge.exe";
const page = "http://localhost:1420/vision-dev.html";
const port = 9333;
const profile = mkdtempSync(join(tmpdir(), "buddy-vision-"));

const child = spawn(
  edge,
  [
    "--headless=new",
    "--disable-gpu",
    "--no-first-run",
    `--user-data-dir=${profile}`,
    `--remote-debugging-port=${port}`,
    // Belt and braces: anything that is not localhost cannot even resolve.
    "--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE localhost",
    "about:blank",
  ],
  { stdio: "ignore" },
);

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let failure = null;
try {
  let target;
  for (let i = 0; i < 50 && !target; i++) {
    await sleep(200);
    target = await fetch(`http://127.0.0.1:${port}/json/list`)
      .then((r) => r.json())
      .then((list) => list.find((t) => t.type === "page"))
      .catch(() => undefined);
  }
  if (!target) throw new Error("Edge did not start");

  const ws = new WebSocket(target.webSocketDebuggerUrl);
  await new Promise((resolve, reject) => {
    ws.onopen = resolve;
    ws.onerror = reject;
  });
  let nextId = 0;
  const waiting = new Map();
  const logs = [];
  const requested = new Set();
  let workers = 0;
  ws.onmessage = (event) => {
    const msg = JSON.parse(event.data);
    if (msg.id && waiting.has(msg.id)) waiting.get(msg.id)(msg.result);
    if (msg.method === "Network.requestWillBeSent") requested.add(msg.params.request.url);
    if (msg.method === "Target.attachedToTarget") {
      // A worker starts paused: switch its network watching on, then let it run.
      workers++;
      const sessionId = msg.params.sessionId;
      send("Network.enable", {}, sessionId).then(() => send("Runtime.runIfWaitingForDebugger", {}, sessionId));
    }
    if (msg.method === "Runtime.consoleAPICalled") logs.push(`${msg.params.type}: ${msg.params.args.map((a) => a.value ?? a.description).join(" ")}`);
    if (msg.method === "Runtime.exceptionThrown") logs.push(`exception: ${msg.params.exceptionDetails.text}`);
    if (msg.method === "Log.entryAdded") logs.push(`${msg.params.entry.level}: ${msg.params.entry.text} ${msg.params.entry.url ?? ""}`);
  };
  const send = (method, params = {}, sessionId) =>
    new Promise((resolve) => {
      const id = ++nextId;
      waiting.set(id, resolve);
      ws.send(JSON.stringify({ id, method, params, ...(sessionId ? { sessionId } : {}) }));
    });
  await send("Runtime.enable");
  await send("Log.enable");
  await send("Network.enable");
  await send("Target.setAutoAttach", { autoAttach: true, waitForDebuggerOnStart: true, flatten: true });
  await send("Page.navigate", { url: page });

  let text = "";
  for (let i = 0; i < 600; i++) {
    await sleep(500);
    const r = await send("Runtime.evaluate", { expression: "document.body && document.body.dataset.done === '1' ? document.getElementById('result').textContent : ''", returnByValue: true });
    text = r.result.value;
    if (text) break;
  }
  if (!text) throw new Error("the self-test did not finish in 300 s");
  console.log("page result:", text);
  const result = JSON.parse(text);
  if (!result.ok) throw new Error(`self-test failed: ${result.error}`);
  if (result.metrics?.present !== false) throw new Error("a synthetic frame without a person must report present=false");
  if (!Array.isArray(result.drinkMetrics?.drink?.objects)) throw new Error("a drink-watch frame must carry drink cues (object detector loaded and ran)");
  if (typeof result.drinkMetrics.drink.vessel !== "number") throw new Error("a drink-watch frame must carry the classifier's vessel score (image classifier loaded and ran)");
  if (!(result.aliveMs >= 70_000)) throw new Error(`the worker must stay alive past 70 s; it lived ${result.aliveMs} ms`);
  if (!result.bitmapDetachedHere) throw new Error("the bitmap was not transferred to the worker");
  const problems = logs.filter((l) => /^(error|exception)/.test(l) && !/favicon|XNNPACK/.test(l));
  if (problems.length) throw new Error(`browser errors: ${problems.join(" | ")}`);

  const remote = [...requested].filter((u) => /^(https?|wss?|ftp):/.test(u) && !/^(https?|wss?):\/\/(localhost|127\.0\.0\.1)(:|\/)/.test(u));
  console.log(`requests seen by the page and ${workers} worker(s): ${requested.size}, not on localhost: ${remote.length}`);
  if (workers === 0) throw new Error("the worker was never observed, so its requests were not checked");
  if (remote.length) throw new Error(`remote requests found: ${remote.join(" | ")}`);
  console.log("OK: models loaded, inference ran on the synthetic frame, no remote request.");
} catch (e) {
  failure = e;
} finally {
  child.kill();
  await sleep(500);
  rmSync(profile, { recursive: true, force: true });
}
if (failure) {
  console.error("FAIL:", failure.message);
  process.exit(1);
}
