// Static privacy checks for the camera code. Run with `npm run check:privacy` (after `npm run build`
// to include the dist/ checks). Exits 1 and lists every violation.
//
//  1. Exactly one call to getUserMedia in the whole frontend, and it is in src/vision/stream.ts.
//  2. No API that could persist or ship a frame anywhere in the frontend (toDataURL, toBlob,
//     MediaRecorder, ...), and no storage or network API at all inside src/vision/.
//  3. The Rust camera module touches no files, database or network and handles no byte buffers.
//  4. Every http(s):// string anywhere in dist/ (including dist/wasm/ and the .wasm binary) is on an
//     explicit allow-list of hosts, each with its reason. Nothing is allowed that Buddy could request.
//  5. dist/ (when built) holds neither the dev self-test page nor its synthetic frame, and still
//     has exactly one getUserMedia call.
// Comments are stripped before searching, so prose that names an API is not a violation.

import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import { join, relative } from "node:path";

const root = new URL("..", import.meta.url).pathname.replace(/^\/([A-Za-z]:)/, "$1");
const problems = [];

function walk(dir, accept) {
  if (!existsSync(dir)) return [];
  return readdirSync(dir).flatMap((name) => {
    const path = join(dir, name);
    if (statSync(path).isDirectory()) return walk(path, accept);
    return accept(path) ? [path] : [];
  });
}

const stripComments = (text) => text.replace(/\/\*[\s\S]*?\*\//g, "").replace(/(^|[^:"'])\/\/.*$/gm, "$1");
const read = (path) => stripComments(readFileSync(path, "utf8"));
const rel = (path) => relative(root, path).replaceAll("\\", "/");

const frontend = [...walk(join(root, "src"), (p) => /\.(ts|js)$/.test(p)), ...["index.html", "overlay.html", "settings.html", "vision-dev.html", "vision-debug.html"].map((f) => join(root, f)).filter(existsSync)];

// 1. One getUserMedia call, in stream.ts.
const callPattern = /(get|webkitGet|mozGet)UserMedia\s*\(|getDisplayMedia\s*\(/g;
const calls = frontend.flatMap((file) => [...read(file).matchAll(callPattern)].map(() => rel(file)));
if (calls.length !== 1 || calls[0] !== "src/vision/stream.ts") problems.push(`expected exactly one getUserMedia call, in src/vision/stream.ts; found ${calls.length}: ${calls.join(", ") || "none"}`);

// 2. Frame persistence and exfiltration.
const everywhere = /\b(toDataURL|toBlob|convertToBlob|MediaRecorder|takePhoto|grabFrame|getImageData|readAsDataURL|createObjectURL|showSaveFilePicker|ImageCapture)\b/;
const inVision = /\b(localStorage|sessionStorage|indexedDB|caches|fetch|XMLHttpRequest|WebSocket|sendBeacon|BroadcastChannel|writeFile|writeTextFile|plugin-fs)\b/;
for (const file of frontend) {
  const text = read(file);
  const hit = text.match(everywhere);
  if (hit) problems.push(`${rel(file)}: uses ${hit[0]}`);
  // worker.ts names these APIs only to replace them with versions that refuse remote origins.
  if (rel(file).startsWith("src/vision/") && rel(file) !== "src/vision/worker.ts") {
    const hit2 = text.match(inVision);
    if (hit2) problems.push(`${rel(file)}: vision code uses ${hit2[0]}`);
  }
}

// 3. Rust camera module.
const rust = walk(join(root, "src-tauri/src/camera"), (p) => p.endsWith(".rs"));
const rustForbidden = /\b(std::fs|std::net|File::|OpenOptions|rusqlite|reqwest|ureq|TcpStream|UdpSocket|Vec<u8>|\[u8\]|Bytes)\b/;
for (const file of rust) {
  // Tests are exempt from nothing here: the module has none that need files.
  const hit = read(file).match(rustForbidden);
  if (hit) problems.push(`${rel(file)}: uses ${hit[0]}`);
}

// 4. Remote URL strings in dist/. Each allowed host is text that is never requested at runtime;
// the vendored bundle's logging endpoint (odml.pa.googleapis.com) is deliberately NOT on the list.
const allowedHosts = {
  "www.w3.org": "SVG namespace string in the indicator markup",
  "www.apache.org": "licence text in the metadata of efficientnet_lite0.tflite (a model file is data: nothing in it is ever requested)",
  "storage.googleapis.com": "default model URLs inside vision_bundle.js; unused (Buddy passes its own bundled paths) and the worker refuses remote fetches",
  "en.wikipedia.org": "comment/doc link inside Emscripten code",
  "kripken.github.io": "comment/doc link inside Emscripten code",
  "pubs.opengroup.org": "comment/doc link inside Emscripten code",
  "server.com": "example host in an Emscripten comment",
  "unicode.org": "comment/doc link inside Emscripten code",
  "bugzil.la": "comment/doc link inside Emscripten code",
  "developer.mozilla.org": "comment/doc link inside Emscripten code",
  "github.com": "issue/PR links in comments of Emscripten and MediaPipe code",
  "tools.ietf.org": "RFC link in a comment",
  "www.ietf.org": "RFC link in a comment",
  "webkit.org": "bug link in a comment",
  "www.tensorflow.org": "doc links inside strings of the native wasm runtime (TFLite error messages)",
  "go": "internal short-link inside a proto comment string of the native wasm runtime",
  "goto": "internal short-link inside a proto comment string of the native wasm runtime",
  "www.khronos.org": "WebGL spec link in a comment",
};
// 5. dist/.
const dist = join(root, "dist");
if (existsSync(dist)) {
  const files = walk(dist, () => true);
  for (const file of files) {
    // latin1 reads every byte as one character, so URL strings inside the .wasm binary are found too.
    for (const [url] of readFileSync(file, "latin1").matchAll(/https?:\/\/[^\s"'`)<>\x00--ÿ]+/g)) {
      const host = url.replace(/^https?:\/\//, "").split(/[/:?#]/)[0];
      if (!(host in allowedHosts)) problems.push(`${rel(file)}: remote URL not on the allow-list: ${url}`);
    }
  }
  const devNames = files.filter((f) => /vision-dev|vision-debug|debug-view|selftest/i.test(rel(f)));
  if (devNames.length) problems.push(`dist/ contains dev files: ${devNames.map(rel).join(", ")}`);
  const scripts = files.filter((f) => f.endsWith(".js") && rel(f).startsWith("dist/assets/"));
  let distCalls = 0;
  for (const file of scripts) {
    const text = readFileSync(file, "utf8");
    if (/Vision self-test|syntheticFrame|bitmapDetachedHere/.test(text)) problems.push(`${rel(file)}: contains the dev self-test code`);
    distCalls += [...text.matchAll(callPattern)].length;
  }
  if (distCalls !== 1) problems.push(`dist/assets has ${distCalls} getUserMedia calls, expected 1`);
  console.log(`dist/ checked (${files.length} files)`);
} else {
  console.log("dist/ not built: skipped the dist checks");
}

if (problems.length) {
  console.error("PRIVACY CHECK FAILED:\n  " + problems.join("\n  "));
  process.exit(1);
}
console.log(`OK: ${frontend.length} frontend files, ${rust.length} Rust camera files; one getUserMedia call; no frame persistence API.`);
