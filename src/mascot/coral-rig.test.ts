import { describe, expect, it } from "vitest";
import { BASE, blend, CLIPS, hangPose, pose, renderSvg, type Hang } from "./coral-rig";
import { STATE_FALLBACK, STATES } from "./sprite-set";

describe("coral rig", () => {
  it("has a playable clip for every mascot state", () => {
    for (const state of STATES) {
      const clip = CLIPS[state];
      expect(clip.keys.length).toBeGreaterThan(0);
      expect(clip.repeat).toBeGreaterThanOrEqual(1);
      for (const key of clip.keys) expect(key.ms).toBeGreaterThan(0);
    }
  });

  it("has the three exercise stretches next to the back stretch, all wearing the headband", () => {
    for (const state of ["stretch_shoulders", "stretch_neck", "stretch_wrists"] as const) {
      expect(STATES).toContain(state);
      expect(STATE_FALLBACK[state]).toBe("stretch");
      const keys = [...(CLIPS[state].intro ?? []), ...CLIPS[state].keys];
      expect(keys.every((key) => key.pose.band), state).toBe(true);
      // They are held and looped for the length of an exercise, so they must be slow enough to read.
      expect(CLIPS[state].keys.reduce((sum, key) => sum + key.ms, 0), state).toBeGreaterThan(4000);
    }
  });

  it("the neck stretch leans both ways and the wrist stretch keeps the body still", () => {
    const tilts = CLIPS.stretch_neck.keys.map((key) => key.pose.tilt);
    expect(Math.min(...tilts)).toBeLessThan(-5);
    expect(Math.max(...tilts)).toBeGreaterThan(5);
    for (const key of CLIPS.stretch_wrists.keys) {
      expect(key.pose.tilt).toBe(0);
      expect(key.pose.dy).toBe(0);
    }
  });

  it("blends numbers and keeps the switches of the first pose", () => {
    const a = pose({ dy: 0, eyes: "happy" });
    const b = pose({ dy: -10, eyes: "closed" });
    expect(blend(a, b, 0.5).dy).toBe(-5);
    expect(blend(a, b, 0.5).eyes).toBe("happy");
    expect(blend(a, b, 1).dy).toBe(-10);
  });

  it("renders one self-contained svg with no external references", () => {
    const svg = renderSvg(BASE);
    expect(svg.startsWith("<svg")).toBe(true);
    expect(svg).not.toMatch(/href|http:\/\/(?!www\.w3\.org)|https:/);
  });

  const hang = (over: Partial<Hang> = {}): Hang => ({ swing: 0, bob: 0, pushX: 0, pushY: 0, phase: 0, startled: false, ...over });

  it("held in the air it has no shadow, and a sleeping one opens its eyes", () => {
    const held = hangPose(pose({ eyes: "closed", zzz: 3 }), hang());
    expect(held.shadow).toBe(0);
    expect(held.eyes).toBe("open");
    expect(held.zzz).toBe(0);
    expect(renderSvg(held)).not.toContain("rgba(60,20,10");
    expect(hangPose(BASE, hang({ startled: true })).eyes).toBe("wide");
  });

  it("carried sideways both feet trail the same way, further the harder the swing", () => {
    const still = hangPose(BASE, hang());
    const left = hangPose(BASE, hang({ swing: -1 }));
    const little = hangPose(BASE, hang({ swing: -0.3 }));
    expect(left.footLx).toBeLessThan(little.footLx);
    expect(little.footLx).toBeLessThan(still.footLx);
    expect(left.footRx).toBeLessThan(still.footRx);
  });

  it("pushed against an edge it strains, squeezes on that axis and reaches for the edge", () => {
    const pushed = hangPose(BASE, hang({ pushX: 1 }));
    expect(pushed.eyes).toBe("strain");
    expect(pushed.sx).toBeLessThan(1);
    expect(pushed.armRl).toBeGreaterThan(BASE.armRl);
    expect(hangPose(BASE, hang({ pushX: 0.2 })).eyes).toBe("open");
    expect(hangPose(BASE, hang({ pushY: 1 })).sy).toBeLessThan(1);
  });

  it("every keyframe of every clip stays inside the picture, so no limb is cut off", () => {
    for (const state of STATES) {
      for (const key of [...(CLIPS[state].intro ?? []), ...CLIPS[state].keys]) {
        const p = key.pose;
        const tilt = (p.tilt * Math.PI) / 180;
        for (const [shoulder, angle, len] of [[[52, 130], p.armLa, p.armLl], [[148, 126], p.armRa, p.armRl]] as const) {
          // The hand's centre, then leaned around the feet like the whole body.
          const x = shoulder[0] + Math.cos((angle * Math.PI) / 180) * len - 100;
          const y = shoulder[1] + Math.sin((angle * Math.PI) / 180) * len - 206;
          const leaned = 100 + x * Math.cos(tilt) - y * Math.sin(tilt);
          expect(leaned - 14, `${state}: hand cut off on the left`).toBeGreaterThanOrEqual(0);
          expect(leaned + 14, `${state}: hand cut off on the right`).toBeLessThanOrEqual(200);
        }
      }
    }
  });

  it("shows the headband only when the pose wears it", () => {
    expect(renderSvg(pose({ band: true }))).toContain("coral-head)");
    expect(renderSvg(BASE)).not.toContain("url(#coral-head)");
  });
});
