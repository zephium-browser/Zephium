import { createRawSnippet } from "svelte";
import { expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import Sheet from "../components/nodes/Sheet.svelte";

const PIXEL =
  "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAAAAAA6fptVAAAACklEQVR4nGNgAAAAAgABSK+kcQAAAABJRU5ErkJggg==";

const CAPTURE =
  "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAQAAAACCAIAAADwyuo0AAAAEElEQVR4nGOQi6qAIwZkDgBeygeBs/M5KQAAAABJRU5ErkJggg==";

test("shows the declared preview and uses the captured picture if it fails", async () => {
  const props = {
    picture: CAPTURE,
    preview: PIXEL,
    width: 80,
    height: 50,
    children: createRawSnippet(() => ({ render: () => "<span></span>" })),
  };
  const screen = await render(Sheet, props);
  const width = () => screen.container.querySelector<HTMLCanvasElement>("canvas")?.width;
  await expect.poll(width).toBe(1);
  await screen.rerender({ ...props, preview: "/missing-desk-picture.jpg" });
  await expect.poll(width).toBe(4);
  await screen.unmount();
});

test("tries a temporarily unavailable preview again on pointer entry", async () => {
  const ticket = "zephium-media://localhost/link/profile/desk/184";
  const retry =
    "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAeEAAAABCAAAAADMEknkAAAADklEQVR4nGNgGAXDGwAAAeIAAV0S48oAAAAASUVORK5CYII=";
  let requests = 0;
  vi.stubGlobal("Image", function () {
    const image = document.createElement("img");
    Object.defineProperty(image, "src", {
      set(url: string) {
        image.setAttribute("src", url === ticket ? (++requests === 1 ? retry : PIXEL) : url);
      },
    });
    return image;
  });
  try {
    const screen = await render(Sheet, {
      picture: CAPTURE,
      preview: ticket,
      width: 80,
      height: 50,
      children: createRawSnippet(() => ({ render: () => "<span></span>" })),
    });
    const width = () => screen.container.querySelector<HTMLCanvasElement>("canvas")?.width;
    await expect.poll(width).toBe(4);
    expect(requests).toBe(1);
    screen.container.querySelector(".sheet")?.dispatchEvent(new PointerEvent("pointerenter"));
    await expect.poll(width).toBe(1);
    expect(requests).toBe(2);
    await screen.unmount();
  } finally {
    vi.unstubAllGlobals();
  }
});
