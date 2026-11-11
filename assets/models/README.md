# Vision models and runtime (MediaPipe Tasks Vision)

Everything the camera analysis needs is bundled here, so Buddy makes no network request at runtime.
Vite serves this folder as the web root (`publicDir` in `vite.config.ts`) and copies it to the root of `dist/`.

| File | What | Size | Source |
|---|---|---|---|
| `pose_landmarker_lite.task` | Pose model, the lightest official one (float16) | 5,777,746 B | https://storage.googleapis.com/mediapipe-models/pose_landmarker/pose_landmarker_lite/float16/latest/pose_landmarker_lite.task |
| `face_landmarker.task` | Face model with iris landmarks (float16); Google publishes no lighter variant | 3,758,596 B | https://storage.googleapis.com/mediapipe-models/face_landmarker/face_landmarker/float16/latest/face_landmarker.task |
| `efficientdet_lite2.tflite` | Object detector EfficientDet-Lite2 (int8, 448 px input, COCO, 80 classes; Buddy keeps only `cup`, `wine glass`, `bottle`). Loaded only on the first drink watch | 7,515,971 B | https://storage.googleapis.com/mediapipe-models/object_detector/efficientdet_lite2/int8/latest/efficientdet_lite2.tflite (downloaded 2026-11-10) |
| `efficientnet_lite0.tflite` | Image classifier EfficientNet-Lite0 (int8, 224 px input, ImageNet, 1000 classes; Buddy reads only the names of things to drink from). The second opinion on a drink, loaded with the object detector | 5,434,517 B | https://storage.googleapis.com/mediapipe-models/image_classifier/efficientnet_lite0/int8/latest/efficientnet_lite0.tflite (downloaded 2026-11-11) |
| `wasm/vision_wasm_internal.js` | MediaPipe wasm loader (SIMD build) | 334,128 B | npm `@mediapipe/tasks-vision` 1.2.2, folder `wasm/` |
| `wasm/vision_wasm_internal.wasm` | MediaPipe runtime (SIMD build) | 14,603,354 B | same package |
| `wasm/vision_bundle.js` | MediaPipe JS API, classic (non-module) build, **patched** (see below) | 156,073 B | same package, file `vision_bundle.js` |

Total about 37.3 MB, in git as plain files (no Git LFS: every file is far below GitHub's 100 MB limit).

SHA-256:

```
59929e1d1ee95287735ddd833b19cf4ac46d29bc7afddbbf6753c459690d574a  pose_landmarker_lite.task
64184e229b263107bc2b804c6625db1341ff2bb731874b0bcc2fe6544e0bc9ff  face_landmarker.task
b3f50554cb0ea559e90328845f7d9ba4d13c8bff372914d24e06bc8bb72fa896  efficientdet_lite2.tflite
bc2ffe19c1118de0c0c2a9088992da5589722656e0fba81421385300a4a34b16  efficientnet_lite0.tflite
f2b9c17131ea79716ec6bf07b117a087b2749a6f8a1e2f1f2e77a9382092db5b  wasm/vision_wasm_internal.js
f5bd25147ac89d506074293ce2675969b10e827180db95a0d9689c2ed80764ab  wasm/vision_wasm_internal.wasm
44683d5c186a743c0da1054b52a9a2ff30555be28a449b3238c3345743246669  wasm/vision_bundle.js   (patched; original a8c95ebecb9efca4ef79ce32f7b77fa5cb61b809e7e21a2f3d792d181ca0b822)
```

## Licence

- The `@mediapipe/tasks-vision` package (the three `wasm/` files) is **Apache License 2.0** (its `package.json` says so).
- `efficientdet_lite2.tflite`: same situation as the two `.task` files. The official Object Detector page
  (ai.google.dev/edge/mediapipe/solutions/vision/object_detector, read 2026-11-09) gives the download links and says it was
  trained on COCO, but states no licence for the model file (the page's own CC BY 4.0 / Apache 2.0 notice covers the page
  text and code samples). **Da verificare** with the others before distributing Buddy.
- `efficientnet_lite0.tflite`: the file's own metadata says "Apache License. Version 2.0" (author: MediaPipe), read from
  the file on 2026-11-11. It was trained on ImageNet, whose terms of use for trained weights were not checked:
  that part is still **da verificare**. (The other three model files carry no licence text in their metadata.)
- The two `.task` model files are published by Google in the MediaPipe model repository. Checked on 2026-11-08: the official
  pages for the Pose Landmarker and Face Landmarker (developers.google.com/edge/mediapipe/solutions/vision/...) state **no licence** for the
  model files and only link model cards (BlazePose GHUM 3D; BlazeFace Short Range, Face Mesh V2, Blendshape V2, all PDFs on
  storage.googleapis.com/mediapipe-assets). The PDFs could not be read as text by the tools available (compressed/image content), so
  the licence is **still "da verificare"**: the maintainer (or whoever distributes Buddy) must open the four model cards before Buddy is given to other people.

## Patches to `wasm/vision_bundle.js` (no remote origin at runtime)

The stock bundle contains a usage-logging client that POSTs to the endpoint `odml.pa.googleapis.com/v1/log` (https) and flushes on a 60 s timer. Buddy sends nothing anywhere, so two edits were made to the vendored copy (nothing else was changed):

1. In the logging client's `flush(t,e){...}`: inserted `return void(t&&t());` as the first statement, so a flush calls its callback and returns without sending anything.
   Original start: `flush(t,e){if(this.error)e?.("net-send-failed");`
   Patched start:  `flush(t,e){return void(t&&t());if(this.error)e?.("net-send-failed");`
2. The endpoint string literal (`odml.pa.googleapis.com/v1/log` with its `https://` prefix, as the `url:` of the `send` call) was replaced by `""`.

Second line of defence: `src/vision/worker.ts` replaces `fetch`, `XMLHttpRequest`, `WebSocket` and `sendBeacon` inside the worker with versions that refuse any origin other than the worker's own, before the bundle loads (Tauri sets a CSP on HTML responses only, so the classic worker has none of its own).
`scripts/check-camera-privacy.mjs` scans all of `dist/` (including `dist/wasm/`) for `http(s)://` strings against an explicit allow-list. After upgrading the package, re-apply both patches and re-run `npm run check:privacy`; the other allow-listed strings are comments or unused defaults.

## Keeping the `wasm/` files in step

The three `wasm/` files must come from the same `@mediapipe/tasks-vision` version (pinned in `package-lock.json`).
When that package is upgraded, copy `node_modules/@mediapipe/tasks-vision/vision_bundle.js` (then re-apply the patches above) and
`node_modules/@mediapipe/tasks-vision/wasm/vision_wasm_internal.{js,wasm}` over these files and update the hashes above.
Only the SIMD build is bundled: WebView2 (Chromium) always supports it.

## Why a classic worker

MediaPipe's wasm loader publishes a global (`ModuleFactory`) that only a classic `importScripts` can see; in a
module worker it fails with "ModuleFactory not set". `src/vision/worker.ts` is therefore a classic, import-free worker.
