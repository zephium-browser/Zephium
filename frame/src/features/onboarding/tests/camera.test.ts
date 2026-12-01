import { describe, expect, it } from "vitest";
import {
  cover,
  frame,
  land,
  FOOT_INSET,
  NEWTAB,
  PAGE,
  SHOTS,
  STAGE,
  WINDOW,
  type Shot,
} from "../lib/camera";

const parse = (transform: string) => transform.match(/-?\d+(\.\d+)?/gu)!.map(Number);

describe("camera", () => {
  it("puts a shot's focus exactly where the shot says", () => {
    for (const shot of Object.values(SHOTS)) {
      const [x, y, scale] = parse(frame(shot));
      // The window scales about its centre, then moves.
      const landed = (point: number, centre: number, offset: number) =>
        centre + offset + scale! * (point - centre);
      expect(landed(shot.focus[0], WINDOW.width / 2, x!)).toBeCloseTo(shot.at[0], 0);
      expect(landed(shot.focus[1], WINDOW.height / 2, y!)).toBeCloseTo(shot.at[1], 0);
    }
  });

  it("keeps the window of every scene clear of the controls below it", () => {
    const controls = STAGE.height - FOOT_INSET;
    for (const step of ["import", "essentials", "basics", "desk", "agents", "ready"] as const) {
      const shot: Shot = SHOTS[step];
      const drawn = shot.fade ?? WINDOW.height;
      const [, top] = land(shot, [0, 0]);
      expect(top, step).toBeGreaterThan(160);
      const [, bottom] = land(shot, [0, drawn]);
      if (step === "agents" || step === "basics") {
        expect(bottom).toBeGreaterThan(controls);
        expect(land(shot, [0, step === "agents" ? 60 : 528])[1]).toBeLessThan(controls);
      } else {
        expect(bottom, step).toBeLessThanOrEqual(controls);
      }
    }
  });

  it("moves the window between importing and keeping", () => {
    expect(frame(SHOTS.import)).not.toBe(frame(SHOTS.essentials));
    expect(SHOTS.import.at[0]).toBeLessThan(STAGE.width / 2);
    expect(SHOTS.essentials.at[0]).toBeGreaterThan(STAGE.width / 2);
  });

  it("covers any view with the page's sky, corners and all", () => {
    for (const view of [STAGE, { width: 1240, height: 980 }, { width: 1600, height: 780 }]) {
      const shot = cover(view);
      const [left, top] = land(shot, [PAGE.x, PAGE.y]);
      const [right, bottom] = land(shot, [PAGE.x + PAGE.width, PAGE.y + PAGE.height]);
      const [cx, cy] = [STAGE.width / 2, STAGE.height / 2];
      expect(left).toBeLessThan(cx - view.width / 2);
      expect(right).toBeGreaterThan(cx + view.width / 2);
      expect(top).toBeLessThan(cy - view.height / 2);
      expect(bottom).toBeGreaterThan(cy + view.height / 2);
    }
  });

  it("sets the name at the desk's empty Today position", () => {
    expect(NEWTAB.name.x * 2 + NEWTAB.name.w).toBeCloseTo(PAGE.width, 0);
    expect(NEWTAB.name.y).toBe(Math.round(PAGE.height * 0.34));
  });
});
