import { invoke } from "@tauri-apps/api/core";

/**
 * Tells Rust which parts of the window must receive clicks (everything else is click-through).
 * Any visible element with a data-hit-region attribute counts. Rects are sent in CSS pixels,
 * which are the window's logical pixels, and only when they actually change.
 */
export function trackHitRegions(): void {
  let last = "";
  let queued = false;

  function collect(): void {
    queued = false;
    const regions = [...document.querySelectorAll<HTMLElement>("[data-hit-region]")]
      .filter((el) => !el.hidden)
      .map((el) => el.getBoundingClientRect())
      .map((r) => ({ x: r.x, y: r.y, width: r.width, height: r.height }));
    const json = JSON.stringify(regions);
    if (json === last) return;
    last = json;
    invoke("set_hit_regions", { regions }).catch((err) => console.error("set_hit_regions failed", err));
  }

  // Coalesce bursts of changes into one measurement per frame.
  function schedule(): void {
    if (queued) return;
    queued = true;
    requestAnimationFrame(collect);
  }

  new MutationObserver(schedule).observe(document.body, {
    subtree: true,
    childList: true,
    attributes: true,
    attributeFilter: ["hidden", "class", "style"],
  });
  window.addEventListener("resize", schedule);
  collect();
}
