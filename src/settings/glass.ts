// The water glass of the "Oggi" page: it fills with what was drunk today against the daily goal.
// Plain SVG built in code: no image file, no network.

const NS = "http://www.w3.org/2000/svg";

function svg<K extends keyof SVGElementTagNameMap>(tag: K, attrs: Record<string, string | number>): SVGElementTagNameMap[K] {
  const el = document.createElementNS(NS, tag);
  for (const [k, v] of Object.entries(attrs)) el.setAttribute(k, String(v));
  return el;
}

export interface Glass {
  el: SVGSVGElement;
  /** Fills the glass to `ml / goal` (capped at full). */
  set(ml: number, goal: number): void;
}

export function createGlass(): Glass {
  // A tumbler a little wider at the top: the clip path is the inside of the glass.
  const inside = "M22 14 L98 14 L90 150 Q89 160 79 160 L41 160 Q31 160 30 150 Z";
  const el = svg("svg", { viewBox: "0 0 120 172", class: "glass", role: "img" });
  const clip = svg("clipPath", { id: "glass-inside" });
  clip.append(svg("path", { d: inside }));
  const defs = svg("defs", {});
  defs.append(clip);
  const water = svg("rect", { x: 0, y: 160, width: 120, height: 0, class: "glass-water", "clip-path": "url(#glass-inside)" });
  const shine = svg("path", { d: "M32 26 L38 140", class: "glass-shine" });
  const outline = svg("path", { d: "M16 8 L104 8 L95 152 Q93 166 79 166 L41 166 Q27 166 25 152 Z", class: "glass-outline" });
  el.append(defs, water, shine, outline);
  return {
    el,
    set(ml, goal) {
      const share = goal > 0 ? Math.min(1, Math.max(0, ml / goal)) : 0;
      // The water surface moves between the bottom (y 160) and the brim (y 14).
      const top = 160 - share * 146;
      water.setAttribute("y", String(top));
      water.setAttribute("height", String(160 - top));
      el.setAttribute("aria-label", `Bicchiere pieno al ${Math.round(share * 100)}%`);
    },
  };
}
