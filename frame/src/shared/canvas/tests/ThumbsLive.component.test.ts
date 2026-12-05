import { expect, test, vi } from "vitest";

const release = vi.hoisted(() => vi.fn(async () => true));
vi.mock("$shared/ipc/bindings", () => ({ commands: { workReleaseMemory: release } }));

import { thumbnail } from "../frame-thumbs";

/** A distinct picture of `side`² pixels: each decodes to side² × 4 bytes. */
function picture(side: number, hue: number): string {
  const canvas = document.createElement("canvas");
  canvas.width = side;
  canvas.height = side;
  const context = canvas.getContext("2d")!;
  context.fillStyle = `hsl(${hue} 60% 50%)`;
  context.fillRect(0, 0, side, side);
  return canvas.toDataURL("image/png");
}

test("a page that keeps sending new looks empties the webview's cache while it is still on screen", async () => {
  const canvas = document.createElement("canvas");
  document.body.append(canvas);
  const live = thumbnail(canvas, { url: picture(1200, 0), width: 1200 });
  for (let look = 1; look < 4; look++) {
    live.update({ url: picture(1200, look * 60), width: 1200 });
    await vi.waitFor(() => expect(canvas.width).toBeGreaterThan(0));
    await new Promise((done) => setTimeout(done, 200));
  }
  // About 23 MB decoded with the canvas still shown: emptied now, not after the screen goes still.
  await vi.waitFor(() => expect(release).toHaveBeenCalledWith(true));
  await vi.waitFor(() => expect(release).toHaveBeenLastCalledWith(false));
  live.destroy();
  canvas.remove();
}, 15_000);
