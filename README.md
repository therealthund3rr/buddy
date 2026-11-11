# Buddy

[![Platform: Windows](https://img.shields.io/badge/platform-Windows-0078D4)](#download-for-windows)
[![Built with Tauri](https://img.shields.io/badge/built%20with-Tauri%202-24C8DB)](https://tauri.app)
[![License: MIT](https://img.shields.io/badge/license-MIT-green)](LICENSE)

**A small animated mascot that lives on your desktop and nudges you to rest your eyes, drink, move and stretch, without getting in the way of your game or your call.**

<!-- HERO: replace the static image below with docs/media/hero.gif (mascot on a real desktop with a reminder bubble, under 10 MB, about 800 px wide, 5-10 s loop). See docs/media/README.md. -->
<p align="center">
  <img src="src-tauri/icons/icon.svg" alt="Buddy, a round coral-coloured mascot" width="160">
</p>

## Download for Windows

**[Go to the Releases page](https://github.com/therealthund3rr/buddy/releases)**

The first release is **not published yet**. Until it is, the only way to run Buddy is to [build it from source](#build-from-source). The installer is per-user (no administrator rights needed).

## Status: early alpha

Buddy is an early alpha built by one person. Be realistic about what that means.

What works (it runs, and the author has been testing it on Windows 11):

- the mascot window, dragging, the tray icon, the speech bubble;
- timed reminders for eyes, water and movement, guided stretching, the daily water counter and the strict break;
- the camera analysis (posture, distance, presence, drink) runs end to end on a real webcam.

What is rough or not proven:

- **The interface is in Italian only** (bubbles, settings, first-run guide, reminder texts). There is no language switch yet. The code and its comments are in English.
- The camera thresholds (posture, distance, drink detection) were tuned on one person, one webcam and one desk. Expect false alarms and misses.
- The unsigned installer has been built, and installed and used by the author, but not tried by anyone else yet.
- Behaviour with two monitors, with a display scale other than 100%, and during a long real gaming session is not fully tested.
- Windows only. There is no macOS or Linux build.
- Call detection looks at the name of the foreground program (Zoom, Teams, Webex, ...). A call in a browser tab (for example Google Meet in Chrome) is not recognised as a call.
- Memory use is noticeable because the interface runs in WebView2 and MediaPipe is heavy: expect roughly a couple of hundred MB with the camera off and several hundred MB with it always on (rough figures from informal checks on the author's PC, not a benchmark; they vary with the machine and the build).

## Features

**The mascot**
- A transparent, borderless, always-on-top window that stays out of the taskbar; clicks pass through the empty areas.
- Drag it around; it remembers its place. While you carry it the mascot is kept on your screens (the border between two monitors is not a wall, only the outer edge of the desktop stops it), and a saved position that is no longer on any screen is not restored. Right-click for a small menu ("Ho bevuto", "Pausa"/"Riprendi", "Impostazioni"). Tray icon with "Pausa"/"Riprendi", "Impostazioni" and "Esci" (the labels are Italian like the rest of the interface).
- Animated live (idle, walk, wave, drink, stretch, look far away, happy, sad, sleep). Sprite sets are swappable folders under `assets/sprites/`.

**Reminders** (rules and sources: [`guidelines.toml`](src-tauri/resources/guidelines.toml))
- Eyes: the 20-20-20 rule, with a guided 20-second countdown.
- Water: daily goal and a one-tap "I drank" (the mascot's menu or the reminder).
- Movement and guided stretching: a short sequence of exercises from [`exercises.toml`](src-tauri/resources/exercises.toml), with a countdown. Each exercise has its own slow movement for the mascot (shoulders, neck, wrists or back, set by the optional `animation` field; a missing or unknown value means back, and a sprite set without the clip falls back to its plain stretch).
- Every reminder can be done, postponed or ignored. After a few postponements the mascot changes tone (more insistent), it does not become more blocking.
- Optional strict break: a full-screen overlay on every monitor during the stretch break. It always has an exit (hold Esc for 3 seconds, or hold the on-screen button for 3 seconds, and a timer ends it anyway). Buddy never locks the operating system.

**Camera (optional, off by default)**
- Posture, distance from the screen, presence, and recognising when you take a drink. See [Camera modes](#camera-modes).

**Your data**
- Settings window with the reminder intervals, water goal, strict mode, camera consent and mode, recalibration, call apps, today's statistics, the health sources and a short disclaimer.
- A first-run guide.

## Privacy

Buddy is built so that you do not have to trust a promise. What the code does:

- **No account, no server, no telemetry.** No sync, no analytics, no update check. The app makes no network request at runtime. The Content Security Policy in [`src-tauri/tauri.conf.json`](src-tauri/tauri.conf.json) only allows the app's own files. The only network use around Buddy: the installer downloads Microsoft's WebView2 runtime *if it is missing* (Windows 11 already has it), and the links to health sources open in your browser only when you click them.
- **The camera is off unless you say yes.** No code path starts it without your explicit consent in the settings, and you can revoke the consent at any time. The camera mode (off / sometimes / always) is yours to choose, and the settings window shows whether it is on. Buddy answers the WebView2 permission requests itself: the camera is denied outside a camera window it opened, and only inside such a window is the request passed on to WebView2's own prompt (Buddy never answers "allow" on its own); the microphone and every other permission kind are always denied. There is deliberately no indicator on the mascot; the webcam's own light and Windows' camera icon are the signal.
- **Camera images are never saved and never leave the process.** Frames are analysed in memory by MediaPipe models running inside the app, in a web worker. What leaves the worker is numbers: present or not, posture good or bad, estimated distance, drink seen. Only those derived values reach the database.
- **Enforced in the repository, not only promised.** `npm run check:privacy` ([`scripts/check-camera-privacy.mjs`](scripts/check-camera-privacy.mjs)) fails if: there is more than one `getUserMedia` call, or it is outside `src/vision/stream.ts`; any API that could persist or ship a frame appears (`toDataURL`, `toBlob`, `MediaRecorder`, ...); the vision code touches storage or network APIs; the Rust `camera` module uses files, the database, the network or byte buffers; or the built `dist/` contains a web address that is not on an explicit allow-list of strings that are never requested.
- **The vision worker refuses remote addresses.** Inside `src/vision/worker.ts`, `fetch`, `XMLHttpRequest`, `WebSocket` and `sendBeacon` are replaced with versions that refuse any origin but the worker's own. The vendored MediaPipe bundle also had its usage-logging client disabled (the exact patch is documented in [`assets/models/README.md`](assets/models/README.md)).
- **Local files, in the app's data folder (`%LOCALAPPDATA%\thund3rr.buddy`):** `settings.json`, `buddy.db` (SQLite: reminder answers, water, and camera-derived numbers; events of earlier days are deleted at start-up and at each day change, so Buddy keeps only today), and `camera.log` (plain text: when camera windows opened, closed or failed, never anything the camera saw). WebView2 also keeps its own profile folder.

This is a description of the code at this commit, not an audit. If you find a way to break any of it, see [SECURITY.md](SECURITY.md).

## Windows SmartScreen

The installer is **not code-signed** yet, because signing is not available to the project at the moment. Windows SmartScreen will therefore show a warning like "Windows protected your PC". It means the file has no reputation yet, not that Windows found something wrong with it.

To install anyway: click **More info**, then **Run anyway**.

SHA-256 checksums will be published with each release so you can verify the file you downloaded. Do not run an installer from anywhere other than the Releases page of this repository.

## How the reminders decide when to appear

1. Every 5 seconds Buddy samples what you are doing: how long since the last keyboard or mouse input, which program is in the foreground, whether it is full screen, and whether it looks like a call app.
2. Counters (minutes at the PC, time since the last drink, last eye break, last movement) run while you are active. If you are idle long enough (5 minutes by default) you are assumed to have left the desk and the eye and movement counters restart (when the camera is on, its presence result can correct what the input alone says). The water counter is not reset by an absence, because walking away does not mean you drank; pausing Buddy does restart all counters.
3. When a threshold is reached a reminder becomes *pending*. The scheduler decides when to show it: one at a time, and reminders that are due together are merged into one ("drink and, meanwhile, look away").
4. If a full-screen app or a call is in front, the reminder waits for a natural moment (you leave the full-screen app or the call, or there is a pause of 30 seconds in your input), for at most 45 minutes by default. Whether it is shown at a natural moment or after the 45 minutes, while the full-screen app or call is still in front it appears only as the small speech bubble, never as anything bigger. The strict overlay is only used for a stretch break shown when no full-screen app or call is in front at that moment; otherwise the reminder is the plain bubble.
5. You answer Done, Postpone (5 minutes) or Ignore; the answer goes back to the counters and into the local database.

All the numbers are in [`guidelines.toml`](src-tauri/resources/guidelines.toml), and the intervals can be changed in the settings within the ranges set there. Reminder texts are fixed sentences in that file: health advice does not come from a language model.

## Camera modes

Choose in the settings (and only after giving consent):

| Mode | What happens |
|---|---|
| **Off** (default) | The camera is not used for monitoring. Reminders are based on time and activity only. (With consent you can still ask for a calibration; nothing keeps running afterwards.) |
| **Sometimes** | At random intervals (a random gap of 10 to 30 minutes, the first look about 30 seconds after start) the camera opens for at most 12 seconds, takes 3 readings about 3.5 seconds apart, decides by majority so one odd movement does not raise an alarm, and closes. Looking for a drink happens only after a water reminder (a separate window of up to 90 seconds, not started when the reminder is shown during a full-screen app or call). |
| **Always** | Continuous analysis at low frame rate (a reading about every 0.7 seconds, plus the time the analysis takes; the camera stream is renewed every 30 minutes). A posture reminder only appears if at least 60% of the posture judgements of the last 90 seconds were bad. A drink is looked for all the time (the object detector only runs on readings where a wrist is up at chest height or higher). |

Posture and distance use a personal calibration ("sit well and press OK"): the numbers saved are a small set of ratios, never an image. Distance is an estimate, good for "you are too close", not for centimetres. After you give consent Buddy runs a calibration that doubles as a speed test and suggests a mode. If there is no camera, the camera features simply hide.

## Health sources and disclaimer

The rules (eyes, water, movement, screen distance and height) are in [`src-tauri/resources/guidelines.toml`](src-tauri/resources/guidelines.toml). Each one has a default, an allowed range and the sources it comes from (American Optometric Association, EFSA, HSE, WHO, OSHA, AAO), with the date they were checked and a short quote. Where a source does *not* support a number, the file says so, and every value that is just a design choice is marked as such. A few citations (notably the OSHA page) were taken from a summary rather than the raw page and still need a human check.

**Buddy gives general wellness suggestions. It is not a medical device and does not diagnose, treat or prevent anything.** If you have pain, eye or posture problems, talk to a health professional.

## Build from source

Windows only for now.

Prerequisites: [Rust](https://rustup.rs) (MSVC toolchain), the Visual Studio C++ Build Tools, Node.js with npm, and the WebView2 runtime (present on Windows 11). See the [Tauri prerequisites](https://tauri.app/start/prerequisites/).

```
git clone https://github.com/therealthund3rr/buddy.git
cd buddy
npm install
npm run tauri dev          # run the app in development mode
```

Checks and tests:

```
npm test                   # frontend unit tests (vitest)
npm run build              # type-check and build the frontend into dist/
npm run check:privacy      # static camera-privacy checks (run after the build)
cd src-tauri
cargo test                 # backend tests
cargo clippy --all-targets -- -D warnings
```

Build the installer:

```
npm run package            # writes release/Buddy-Setup-<version>.exe (NSIS)
```

Development builds have a few extras that release builds switch off (they are guarded by `debug_assertions`): a camera debug view and an animation preview in the tray menu, and the environment variables `BUDDY_DATA_DIR` (another data folder), `BUDDY_TIME_SCALE` (shorter intervals) and `BUDDY_DEV_BREAK_SECS` (opens a strict break after N seconds). The debug pages are not part of the built `dist/` either (`npm run check:privacy` checks that). `node scripts/vision-selftest.mjs` runs the model self-test in headless Edge (needs `npm run dev` running).

## Project layout

```
src-tauri/        Rust backend: activity, rules, scheduler, camera state, storage, settings, overlay, tray
  resources/      guidelines.toml and exercises.toml (editable data)
src/              TypeScript frontend (vanilla): mascot, bubble, overlay, settings, vision, stretch
assets/           sprites, fonts, MediaPipe models and runtime (see assets/models/README.md)
scripts/          packaging, privacy check, sprite and icon generators, vision self-test
```

## Roadmap

Nothing here is a promise.

- A real test by people other than the author: installer, first-run guide, camera calibration.
- An English interface.
- Tuning of the posture, distance and drink thresholds; lower camera cost.
- More natural moments to interrupt (for example detecting calls in a browser).
- Code signing for the installer.
- A final name and character design are still open.

## Contributing

Issues and pull requests are welcome. Read [CONTRIBUTING.md](CONTRIBUTING.md) first, especially the privacy rules. Please be kind: see the [Code of Conduct](CODE_OF_CONDUCT.md).

## License

Buddy's own code is released under the MIT license, see [LICENSE](LICENSE). Bundled third-party components (models, runtime, font) keep their own licences, see [Credits](#credits).

## Credits

Buddy is made by THUND3RR.

- [MediaPipe Tasks Vision](https://ai.google.dev/edge/mediapipe) (`@mediapipe/tasks-vision`): pose and face landmark models, an object detector (EfficientDet-Lite2) and an image classifier (EfficientNet-Lite0), all bundled and run locally. The MediaPipe runtime is Apache-2.0; `efficientnet_lite0.tflite` declares Apache-2.0 in its own metadata; the other three model files (pose, face, object detector) are published by Google for MediaPipe but their files state no licence, so this is being confirmed. Details and checksums: [`assets/models/README.md`](assets/models/README.md).
- [Fredoka](https://github.com/hafontia/Fredoka-One) font, SIL Open Font License 1.1 ([`assets/fonts/OFL.txt`](assets/fonts/OFL.txt)).
- [Tauri](https://tauri.app), [Vite](https://vite.dev), [rusqlite](https://github.com/rusqlite/rusqlite) and the other dependencies listed in `package.json` and `src-tauri/Cargo.toml`.
- The mascot sprites are placeholders generated by `scripts/gen-sprites-coral.mjs`; a final character design is still to be decided.
