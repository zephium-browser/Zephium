import { describe, expect, it } from "vitest";
import { SidebarMotion, parseCubicBezier } from "../sidebar-motion.svelte";

const CURVE = "cubic-bezier(0.25, 0.46, 0.45, 0.94)";

function harness(reduced = false) {
  let now = 1000;
  let nextId = 1;
  const pending = new Map<number, (time: number) => void>();
  const samples: { phase: string; progress: number }[] = [];
  const clock = {
    now: () => now,
    request(callback: (time: number) => void) {
      const id = nextId++;
      pending.set(id, callback);
      return id;
    },
    cancel(id: number) {
      pending.delete(id);
    },
  };
  const motion = new SidebarMotion(
    clock,
    () => ({ open: 350, close: 290, reduced: 90, ease: parseCubicBezier(CURVE) }),
    () => reduced,
    (sample) => samples.push({ ...sample }),
  );
  return {
    motion,
    samples,
    at(time: number) {
      now = time;
    },
    frame(time: number) {
      now = time;
      const callbacks = [...pending.values()];
      pending.clear();
      for (const callback of callbacks) callback(time);
    },
    pending: () => pending.size,
  };
}

describe("sidebar motion state machine", () => {
  it("walks Closed -> Opening -> Open and back on directional durations", () => {
    const h = harness();
    expect(h.motion.sample()).toEqual({ phase: "closed", progress: 0 });
    h.motion.open();
    expect(h.motion.sample().phase).toBe("opening");
    // Halfway through the 350ms open, the calm curve has covered roughly half.
    h.frame(1000 + 175);
    const half = h.motion.sample().progress;
    expect(half).toBeGreaterThan(0.4);
    expect(half).toBeLessThan(0.8);
    // Still opening at 349ms; arrived at 350ms.
    h.frame(1000 + 349);
    expect(h.motion.sample().phase).toBe("opening");
    h.frame(1000 + 350);
    expect(h.motion.sample()).toEqual({ phase: "open", progress: 1 });
    expect(h.pending()).toBe(0);

    h.motion.close();
    expect(h.motion.sample().phase).toBe("closing");
    // Closing is brisker: done at 290ms after it started, not 350ms.
    h.frame(1000 + 350 + 290);
    expect(h.motion.sample()).toEqual({ phase: "closed", progress: 0 });
  });

  it("reverses mid-flight from the exact openness currently on screen", () => {
    const h = harness();
    h.motion.open();
    h.frame(1000 + 175);
    const midway = h.motion.sample().progress;
    expect(midway).toBeGreaterThan(0.3);
    expect(midway).toBeLessThan(0.9);
    h.motion.close();
    expect(h.motion.sample().phase).toBe("closing");
    expect(h.motion.sample().progress).toBe(midway);
    // The next frame continues from `midway`, never jumping to 0 or 1.
    h.frame(1000 + 175 + 20);
    const reversing = h.motion.sample().progress;
    expect(reversing).toBeLessThan(midway);
    expect(reversing).toBeGreaterThan(midway * 0.5);
    // Reversing again mid-close returns smoothly toward open.
    h.motion.open();
    expect(h.motion.sample().progress).toBe(reversing);
    h.frame(1000 + 175 + 20 + 10);
    expect(h.motion.sample().progress).toBeGreaterThan(reversing);
  });

  it("keeps repeated opens or closes idempotent", () => {
    const h = harness();
    h.motion.open();
    h.motion.open();
    h.frame(1000 + 350);
    h.motion.open();
    expect(h.motion.sample()).toEqual({ phase: "open", progress: 1 });
    h.motion.close();
    h.motion.close();
    h.frame(1000 + 350 + 290);
    h.motion.close();
    expect(h.motion.sample()).toEqual({ phase: "closed", progress: 0 });
  });

  it("shortens to a micro-fade under reduced motion", () => {
    const h = harness(true);
    h.motion.open();
    h.frame(1000 + 45);
    expect(h.motion.sample().progress).toBeCloseTo(0.5, 5);
    h.frame(1000 + 90);
    expect(h.motion.sample()).toEqual({ phase: "open", progress: 1 });
    h.motion.close();
    h.frame(1000 + 180);
    expect(h.motion.sample()).toEqual({ phase: "closed", progress: 0 });
  });

  it("snaps without scheduling frames", () => {
    const h = harness();
    h.motion.snap(true);
    expect(h.motion.sample()).toEqual({ phase: "open", progress: 1 });
    h.motion.snap(false);
    expect(h.motion.sample()).toEqual({ phase: "closed", progress: 0 });
    expect(h.pending()).toBe(0);
  });
});

describe("sidebar curve", () => {
  it("is evenly paced rather than front-loaded", () => {
    const ease = parseCubicBezier(CURVE);
    expect(ease(0)).toBe(0);
    expect(ease(1)).toBe(1);
    // Much less front-loaded than the old emphasized curve (~0.96 at half).
    expect(ease(0.2)).toBeLessThan(0.5);
    const half = ease(0.5);
    expect(half).toBeGreaterThan(0.6);
    expect(half).toBeLessThan(0.85);
    expect(ease(0.75)).toBeLessThan(1);
  });
});
