// Draws Buddy's brand pictures from the same rig the app animates (src/mascot/coral-rig.ts), so the
// icon and the installer always show the current mascot:
//   src-tauri/icons/icon.svg          the app icon (desktop, taskbar, tray, the .exe, the installer)
//   src-tauri/installer/sidebar.svg   the picture on the installer's first and last page (164x314)
//   src-tauri/installer/header.svg    the strip at the top of the installer's other pages (150x57)
//
//   node scripts/gen-brand.mjs
//   npx tauri icon src-tauri/icons/icon.svg      (writes every icon size and the .ico)
// The installer (NSIS) only takes .bmp pictures: sidebar.bmp and header.bmp next to the .svg files
// are those two rendered at their exact size (any browser screenshot, saved as 24-bit BMP).

import { mkdirSync, writeFileSync } from "node:fs";
import { CLIPS, pose, renderInner } from "../src/mascot/coral-rig.ts";

// Palette "agrumi" (src/theme.css).
const PAPER = "#fbf6ee";
const INK = "#2b2340";
const PEACH = "#ffe1c7";
const ORANGE = "#ff8a3d";
const SUN = "#ffd166";

const mascot = (p) => renderInner({ ...p, shadow: 0 }).replaceAll("coral-head", "brand-head");

// The icon: the mascot alone, cropped close so it stays readable at 16 px next to the clock.
// The arms are tucked in so the body can fill the square: at that size every pixel of face counts.
const icon = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="24 58 152 152" width="1024" height="1024">${mascot(pose({ armLl: 9, armRl: 9, footLx: -2, footRx: 2 }))}</svg>\n`;

// Installer sidebar: peach sky, a low sun, the mascot waving on an orange hill, the name on top.
const waving = CLIPS.wave.keys[0].pose;
const sidebar = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 164 314" width="164" height="314">
<defs><linearGradient id="sky" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="${PEACH}"/><stop offset="1" stop-color="${PAPER}"/></linearGradient></defs>
<rect width="164" height="314" fill="url(#sky)"/>
<circle cx="122" cy="118" r="34" fill="${SUN}" opacity="0.8"/>
<ellipse cx="82" cy="322" rx="150" ry="74" fill="${ORANGE}" opacity="0.32"/>
<text x="82" y="52" text-anchor="middle" font-family="Fredoka, 'Segoe UI', sans-serif" font-weight="600" font-size="34" fill="${INK}">Buddy</text>
<text x="82" y="72" text-anchor="middle" font-family="'Segoe UI', sans-serif" font-size="10.5" fill="${INK}" opacity="0.7">il tuo amico sul desktop</text>
<g transform="translate(14 126) scale(0.68)">${mascot(waving)}</g>
</svg>\n`;

// Installer header: a cream strip with the mascot's face peeking in from the right.
const header = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 150 57" width="150" height="57">
<rect width="150" height="57" fill="${PAPER}"/>
<circle cx="132" cy="6" r="22" fill="${SUN}" opacity="0.7"/>
<g transform="translate(78 -14) scale(0.36)">${mascot(pose({ eyes: "happy" }))}</g>
</svg>\n`;

mkdirSync("src-tauri/installer", { recursive: true });
writeFileSync("src-tauri/icons/icon.svg", icon);
writeFileSync("src-tauri/installer/sidebar.svg", sidebar);
writeFileSync("src-tauri/installer/header.svg", header);
console.log("wrote src-tauri/icons/icon.svg, src-tauri/installer/sidebar.svg, src-tauri/installer/header.svg");
