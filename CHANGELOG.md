# Changelog

All notable changes to this project are documented in this file.
The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [Unreleased]

Early alpha, version 0.1.0 in `package.json`. No release has been published yet.

### Added

- Animated mascot in a transparent, always-on-top window: draggable, click-through outside the mascot, tray icon, right-click menu, speech bubble.
- Reminders for eyes (20-20-20, guided countdown), water (daily goal, "I drank" button), movement and guided stretching (each exercise has its own mascot movement: shoulders, neck, wrists, back), with Done / Postpone / Ignore and a tone change after repeated postponements.
- Activity awareness: idle time, foreground program, full screen and call apps; reminders wait for a natural moment and are limited to the speech bubble if they have to be shown during a full-screen app or a call.
- Optional strict break overlay with an always-available exit.
- Rules in an editable `guidelines.toml` with cited sources, and exercises in `exercises.toml`.
- Local SQLite storage of today's events and a small daily statistic.
- Optional webcam analysis (off by default, explicit consent): posture, distance from the screen, presence and drink detection, with three modes (off, sometimes, always), calibration, and bundled MediaPipe models. Frames are never saved or sent.
- `npm run check:privacy` static checks, and a network guard in the vision worker.
- Settings window, first-run guide, Windows NSIS installer (per user, unsigned).

### Known limitations

- Interface in Italian only.
- Camera thresholds are tuned on one person and one webcam.
- Windows only.
