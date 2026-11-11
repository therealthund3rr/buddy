// A sprite set is a folder assets/sprites/<name>/ with a manifest.json.
// Swapping skins later means adding a folder; no code changes.

export const STATES = [
  "idle",
  "walk",
  "wave",
  "drink",
  "stretch",
  "stretch_shoulders",
  "stretch_neck",
  "stretch_wrists",
  "look_far",
  "sad",
  "happy",
  "sleep",
] as const;

export type MascotState = (typeof STATES)[number];

/**
 * States a sprite set may leave out: they play another state's clip instead. A set made before the
 * per-exercise stretching animations only has `stretch` (the back stretch), which fits them all loosely.
 */
export const STATE_FALLBACK: Partial<Record<MascotState, MascotState>> = {
  stretch_shoulders: "stretch",
  stretch_neck: "stretch",
  stretch_wrists: "stretch",
};

export interface StateClip {
  /** Frame URLs, in playback order. */
  frames: string[];
  fps: number;
  /** How many times a one-shot state plays its frames before returning to idle. */
  repeat: number;
}

export interface SpriteSet {
  name: string;
  states: Record<MascotState, StateClip>;
}

interface RawManifest {
  name: string;
  states: Record<string, { fps: number; repeat?: number; frames: string[] }>;
}

// Vite resolves these globs at build time, so everything ships inside the app (no runtime network).
const manifests = import.meta.glob<RawManifest>("/assets/sprites/*/manifest.json", {
  eager: true,
  import: "default",
});
const imageUrls = import.meta.glob<string>("/assets/sprites/*/*.svg", {
  eager: true,
  query: "?url",
  import: "default",
});

/** Loads a set by folder name and checks that it defines every state. */
export function loadSpriteSet(name: string): SpriteSet {
  const dir = `/assets/sprites/${name}`;
  const raw = manifests[`${dir}/manifest.json`];
  if (!raw) throw new Error(`Sprite set not found: ${name}`);

  const states = {} as Record<MascotState, StateClip>;
  for (const state of STATES) {
    const fallback = STATE_FALLBACK[state];
    const clip = raw.states[state] ?? (fallback ? raw.states[fallback] : undefined);
    if (!clip || clip.frames.length === 0 || !(clip.fps > 0)) {
      throw new Error(`Sprite set "${name}": invalid state "${state}"`);
    }
    const frames = clip.frames.map((file) => {
      const url = imageUrls[`${dir}/${file}`];
      if (!url) throw new Error(`Sprite set "${name}": missing frame ${file}`);
      return url;
    });
    states[state] = { frames, fps: clip.fps, repeat: Math.max(1, clip.repeat ?? 1) };
  }
  return { name: raw.name, states };
}
