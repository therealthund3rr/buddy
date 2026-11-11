// Writes the static frames of the "coral" skin (assets/sprites/coral) from the same rig the app
// animates live (src/mascot/coral-rig.ts): one SVG per keyframe, plus a manifest so the set also
// works as a plain sprite set. The guide and the settings page use these still images.
//   node scripts/gen-sprites-coral.mjs        (Node 24 runs the .ts rig directly)

import { mkdirSync, rmSync, writeFileSync } from "node:fs";
import { CLIPS, renderSvg } from "../src/mascot/coral-rig.ts";

const OUT = "assets/sprites/coral";
rmSync(OUT, { recursive: true, force: true });
mkdirSync(OUT, { recursive: true });

const states = {};
let count = 0;
for (const [state, clip] of Object.entries(CLIPS)) {
  const frames = clip.keys.map((key, i) => {
    const file = `${state}-${i + 1}.svg`;
    writeFileSync(`${OUT}/${file}`, renderSvg(key.pose) + "\n");
    count++;
    return file;
  });
  const avgMs = clip.keys.reduce((s, k) => s + k.ms, 0) / clip.keys.length;
  states[state] = { fps: Math.round((1000 / avgMs) * 100) / 100, repeat: clip.repeat, frames };
}
writeFileSync(`${OUT}/manifest.json`, JSON.stringify({ name: "coral", states }, null, 2) + "\n");
console.log(`wrote ${count} frames to ${OUT}`);
