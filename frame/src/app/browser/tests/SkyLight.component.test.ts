import { expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import SkyLight from "../SkyLight.svelte";

const renderer = vi.hoisted(() => ({ loaded: false }));
vi.mock("$shared/sky/dither", async (original) => {
  renderer.loaded = true;
  return original<typeof import("$shared/sky/dither")>();
});
vi.mock("$shared/sky/picture", () => ({
  loadPicture: async () => ({ width: 1, height: 1, data: Uint8Array.of(48, 96, 164) }),
}));

test("the sidebar reads the light from the first print without loading the renderer at startup", async () => {
  const sidebar = await render(SkyLight, { shown: false });
  const edge = () => sidebar.container.querySelector<HTMLElement>(".sky-edge");
  expect(edge()).toBeNull();
  expect(renderer.loaded).toBe(false);

  const { SkyPrint, placeSkyInWindow, scene } = await import("$shared/sky");
  expect(renderer.loaded).toBe(true);
  await sidebar.rerender({ shown: true });
  placeSkyInWindow({ left: 220, top: 8, height: 120, y: 0, h: 120 });
  const sky = await render(SkyPrint, {
    scene: scene(),
    width: 160,
    height: 120,
    sky: { x: 0, y: 0, w: 160, h: 120 },
    horizon: 80,
    pictureHorizon: 0.7,
  });
  await expect.poll(() => edge()?.style.backgroundImage).toContain("linear-gradient");
  expect(edge()?.style.width).toBe("220px");
  expect(edge()?.style.top).toBe("8px");
  await sky.unmount();
  await sidebar.rerender({ shown: false });
  // Keep the last light through the fade back to a web page.
  expect(edge()?.style.backgroundImage).toContain("linear-gradient");
});
