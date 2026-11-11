# Security policy

## Reporting a vulnerability

Please report security problems **privately**, not in a public issue.

Use GitHub's private vulnerability reporting: open the repository's **Security** tab and choose **Report a vulnerability**. This reaches the maintainer without making the report public.

Include what you found, how to reproduce it, the Buddy version and Windows version, and what you think the impact is. Do not include webcam images or personal data. This is a one-person project, so a response may take a few days; reports about camera privacy are treated first.

## What is in scope

Buddy's promise is that it works entirely on your device. Reports are especially welcome about:

- **Camera privacy:** any way a camera frame could be saved to disk, kept beyond processing, or sent anywhere; the camera starting without consent or outside the chosen mode; a way around the check in `scripts/check-camera-privacy.mjs`.
- **Network:** any network request made at runtime, or a way to make the app contact a remote host (including through the bundled MediaPipe code).
- **Local data:** how `settings.json`, `buddy.db` and `camera.log` in the app's data folder are written and read, anything that exposes or corrupts them, or stores more than described in the README.
- **Strict mode:** any way the break overlay can trap the user with no exit.
- **The installer and packaging:** tampering, unexpected files or privileges (it is a per-user install).

## Out of scope

- The Windows SmartScreen warning: the installer is not code-signed yet, which is known.
- Problems that need an attacker who already controls your account or has administrator rights on your PC.
- Vulnerabilities in WebView2 or Windows themselves; report those to Microsoft.
- Inaccurate posture or distance estimates (open a normal bug report).

## Supported versions

Buddy is an early alpha with no published release yet. Only the latest code on the default branch is supported.
