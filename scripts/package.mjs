// Builds the Windows installer and gives it a plain name: release/Buddy-Setup-<version>.exe
// (Tauri names it Buddy_<version>_x64-setup.exe and offers no setting for that).
//   npm run package

import { execSync } from "node:child_process";
import { copyFileSync, mkdirSync, readFileSync, statSync } from "node:fs";

const { version } = JSON.parse(readFileSync("src-tauri/tauri.conf.json", "utf8"));
execSync("npm run tauri build -- --features tauri/custom-protocol", { stdio: "inherit" });
const built = `src-tauri/target/release/bundle/nsis/Buddy_${version}_x64-setup.exe`;
const named = `release/Buddy-Setup-${version}.exe`;
mkdirSync("release", { recursive: true });
copyFileSync(built, named);
console.log(`\n${named} (${(statSync(named).size / 1024 / 1024).toFixed(1)} MiB)`);
