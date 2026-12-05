import { expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";

const drawn = vi.hoisted(() => [] as string[]);
vi.mock("$shared/canvas", async (original) => ({
  ...(await original<typeof import("$shared/canvas")>()),
  thumbnail: (_canvas: HTMLCanvasElement, frame: { url: string }) => {
    drawn.push(frame.url);
    return { update: (next: { url: string }) => drawn.push(next.url), destroy() {} };
  },
}));

import PageFace from "../components/run/PageFace.svelte";

const page = { url: "https://www.nvidia.com/rtx-5090/", title: "RTX 5090", host: "nvidia.com" };

test("a live page shows a new look at most every few seconds, always ending on the newest", async () => {
  drawn.length = 0;
  const screen = await render(PageFace, { ...page, frame: "frame-1", live: true });
  await screen.rerender({ ...page, frame: "frame-2", live: true });
  await screen.rerender({ ...page, frame: "frame-3", live: true });
  await new Promise((done) => setTimeout(done, 200));
  expect(drawn).toEqual(["frame-1"]);
  await vi.waitFor(() => expect(drawn).toEqual(["frame-1", "frame-3"]), { timeout: 4000 });
  await screen.unmount();
});

test("a settled page shows its last look at once", async () => {
  drawn.length = 0;
  const screen = await render(PageFace, { ...page, frame: "frame-1" });
  await screen.rerender({ ...page, frame: "frame-2" });
  await vi.waitFor(() => expect(drawn).toEqual(["frame-1", "frame-2"]));
  await screen.unmount();
});
