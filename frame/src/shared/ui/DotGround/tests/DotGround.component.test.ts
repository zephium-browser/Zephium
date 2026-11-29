import { expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { ALPHA_STEPS, groundDots } from "$shared/canvas/dots";
import DotGroundHost from "./DotGroundHost.svelte";

test("uses the desk's dot positions, opacities, and ink at a fixed size", async () => {
  const expected = groundDots({
    width: 320,
    height: 220,
    focus: { x: 160, y: 110, rx: 160, ry: 110 },
  });
  const arcs = vi.spyOn(CanvasRenderingContext2D.prototype, "arc");
  const fills = vi.spyOn(CanvasRenderingContext2D.prototype, "fill");
  const painted = new Promise<CanvasRenderingContext2D>((resolve) => {
    void render(DotGroundHost, {
      props: {
        onpaint: () => resolve(fills.mock.contexts.at(-1) as CanvasRenderingContext2D),
      },
    });
  });
  try {
    const context = await painted;
    expect(arcs.mock.calls).toHaveLength(expected.length / 3);
    expect(fills.mock.calls).toHaveLength(ALPHA_STEPS);
    expect(context.fillStyle).toBe("#101820");
    const dots = new Set(arcs.mock.calls.map(([x, y]) => `${x},${y}`));
    for (let index = 0; index < expected.length; index += 3)
      expect(dots.has(`${expected[index]},${expected[index + 1]}`)).toBe(true);
  } finally {
    arcs.mockRestore();
    fills.mockRestore();
  }
});
