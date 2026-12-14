import { afterEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { loadPicture } from "../picture";
import { frostFrom } from "../print.svelte";
import SkyPrint from "../SkyPrint.svelte";

vi.mock("../picture", () => ({ loadPicture: vi.fn() }));

vi.mock("../print.svelte", async (original) => {
  const print = await original<typeof import("../print.svelte")>();
  return { ...print, frostFrom: vi.fn(print.frostFrom) };
});

const picture = { width: 1, height: 1, data: Uint8Array.of(48, 96, 164) };
const read = vi.mocked(loadPicture);

afterEach(() => {
  read.mockReset();
  vi.restoreAllMocks();
});

async function sky() {
  const ready = vi.fn();
  const screen = await render(SkyPrint, {
    scene: "day",
    width: 64,
    height: 48,
    sky: { x: 0, y: 0, w: 64, h: 48 },
    horizon: 32,
    pictureHorizon: 0.7,
    onready: ready,
  });
  const canvas = screen.container.querySelector("canvas")!;
  const painted = () =>
    canvas.width > 0 && canvas.getContext("2d")!.getImageData(0, 0, 1, 1).data[3] === 255;
  return { screen, ready, painted };
}

test("a failed theme change clears the old scene and a later draw can recover", async () => {
  read
    .mockResolvedValueOnce(picture)
    .mockRejectedValueOnce(new Error("decode"))
    .mockResolvedValue(picture);
  const { screen, ready, painted } = await sky();
  await expect.poll(painted).toBe(true);
  await screen.rerender({ scene: "night" });
  await expect.poll(() => ready.mock.calls.at(-1)).toEqual(["night"]);
  expect(painted()).toBe(false);
  await screen.rerender({ width: 72 });
  await expect.poll(painted).toBe(true);
  expect(ready.mock.calls).toEqual([["day"], ["night"], ["night"]]);
});

test("a rejected canvas write releases the page and leaves the paper visible", async () => {
  read.mockResolvedValue(picture);
  vi.spyOn(CanvasRenderingContext2D.prototype, "putImageData").mockImplementationOnce(() => {
    throw new DOMException("Canvas unavailable", "InvalidStateError");
  });
  const { ready, painted } = await sky();
  await expect.poll(() => ready.mock.calls).toEqual([["day"]]);
  expect(painted()).toBe(false);
});

test("a failed frost sample keeps the painted scene and releases the page", async () => {
  read.mockResolvedValue(picture);
  vi.mocked(frostFrom).mockImplementationOnce(() => {
    throw new DOMException("Readback unavailable", "InvalidStateError");
  });
  const { ready, painted } = await sky();
  await expect.poll(() => ready.mock.calls).toEqual([["day"]]);
  expect(painted()).toBe(true);
});

test("a late decode failure does not erase the next scene", async () => {
  let fail!: (error: Error) => void;
  read.mockReturnValueOnce(new Promise((_, reject) => (fail = reject))).mockResolvedValue(picture);
  const { screen, ready, painted } = await sky();
  await screen.rerender({ scene: "night" });
  await expect.poll(painted).toBe(true);
  fail(new Error("late"));
  await new Promise(requestAnimationFrame);
  expect(ready.mock.calls).toEqual([["night"]]);
  expect(painted()).toBe(true);
});
