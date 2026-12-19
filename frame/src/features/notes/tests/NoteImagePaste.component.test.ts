import { expect, test, vi } from "vitest";
import { userEvent } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import type { NoteReader } from "$domain/notes";
import NoteEditor from "../components/editor/NoteEditor.svelte";

async function openNote(source = "Before\n", editable = true) {
  const change = vi.fn<(read: NoteReader) => void>();
  const screen = await render(NoteEditor, {
    source,
    editable,
    onchange: change,
    onopenlink: vi.fn(),
    onopennote: vi.fn(),
    resolve: async () => ({}),
    find: async () => [],
  });
  const text = screen.getByRole("textbox", { name: "Note" });
  const body = text.element() as HTMLElement;
  if (editable) {
    await text.click();
    const selection = document.getSelection()!;
    selection.selectAllChildren(body.querySelector("p") ?? body);
    selection.collapseToEnd();
    document.dispatchEvent(new Event("selectionchange"));
  }
  return { screen, change, body, read: () => change.mock.calls.at(-1)?.[0]() ?? source };
}

async function photo(type: string, width = 40, height = 20) {
  if (type === "image/webp") {
    // A solid 40 × 20 lossless WebP. WebKit's canvas can't always write WebP.
    const bytes = Uint8Array.from(atob("UklGRhwAAABXRUJQVlA4TBAAAAAvJ8AEAAdQuChw/wMR0f8A"), (c) =>
      c.charCodeAt(0),
    );
    return new File([bytes], "photo.webp", { type });
  }
  const canvas = document.createElement("canvas");
  canvas.width = width;
  canvas.height = height;
  const context = canvas.getContext("2d")!;
  context.fillStyle = "#0070c0";
  context.fillRect(0, 0, width, height);
  const bytes = await new Promise<Blob | null>((resolve) => canvas.toBlob(resolve, type));
  expect(bytes?.type).toBe(type);
  return new File([bytes!], `photo.${type.slice(6)}`, { type });
}

const png = (width = 40, height = 20) => photo("image/png", width, height);

function imageIn(body: HTMLElement) {
  return body.querySelector<HTMLImageElement>("img:not(.ProseMirror-separator)");
}

function paste(body: HTMLElement, file: File) {
  const data = new DataTransfer();
  data.items.add(file);
  return clipboard(body, "paste", data);
}

function clipboard(body: HTMLElement, type: "copy" | "paste", data: DataTransfer) {
  const event = new Event(type, { bubbles: true, cancelable: true });
  Object.defineProperty(event, "clipboardData", { value: data });
  body.dispatchEvent(event);
  return event.defaultPrevented;
}

test.each(["image/png", "image/jpeg", "image/webp"])(
  "a pasted %s survives save, undo and reopen as a PNG",
  async (type) => {
    const note = await openNote();
    const file = await photo(type);
    expect(paste(note.body, file)).toBe(true);
    await expect.poll(() => imageIn(note.body)?.naturalWidth).toBe(40);
    const saved = note.read();
    expect(saved).toMatch(/^Before!\[\]\(data:image\/png;base64,[A-Za-z0-9+/=]+\)\n$/u);
    expect(saved).not.toContain(file.name);
    // The keymap uses navigator.platform, which can differ from WebKit's user agent.
    await userEvent.keyboard(
      navigator.platform.includes("Mac") ? "{Meta>}z{/Meta}" : "{Control>}z{/Control}",
    );
    await expect.poll(note.read).toBe("Before\n");
    expect(imageIn(note.body)).toBeNull();
    await note.screen.unmount();

    const reopened = await openNote(saved, false);
    await expect.poll(() => imageIn(reopened.body)?.naturalHeight).toBe(20);
    expect(reopened.change).not.toHaveBeenCalled();
    await reopened.screen.unmount();
  },
);

test("copying the paragraph to another note keeps the picture", async () => {
  const original = await openNote();
  paste(original.body, await png());
  await expect.poll(() => imageIn(original.body)?.naturalWidth).toBe(40);
  const saved = original.read();
  const data = new DataTransfer();
  await userEvent.keyboard(
    navigator.platform.includes("Mac") ? "{Meta>}a{/Meta}" : "{Control>}a{/Control}",
  );
  expect(clipboard(original.body, "copy", data)).toBe(true);
  expect(data.getData("text/plain")).toContain(saved.trim());
  await original.screen.unmount();

  const target = await openNote("After\n");
  expect(clipboard(target.body, "paste", data)).toBe(true);
  await expect.poll(() => imageIn(target.body)?.naturalWidth).toBe(40);
  expect(target.read()).toContain(saved.trim());
  await target.screen.unmount();
});

test("a broken embedded picture falls back to the original Markdown", async () => {
  const note = await openNote();
  paste(note.body, await png());
  await expect.poll(() => imageIn(note.body)?.naturalWidth).toBe(40);
  const saved = note.read();
  await note.screen.unmount();
  const source = saved.replace(
    /base64,([^)]*)/u,
    (_match, raw: string) => "base64," + btoa(atob(raw).slice(0, -12)),
  );
  const broken = await openNote(source, false);
  await expect.poll(() => broken.body.textContent).toBe(source.trim());
  expect(imageIn(broken.body)).toBeNull();
  expect(broken.change).not.toHaveBeenCalled();
  await broken.screen.unmount();
});

test("plain text and HTML keep using the normal paste handlers", async () => {
  const note = await openNote();
  const data = new DataTransfer();
  data.setData("text/plain", "with emphasis");
  data.setData("text/html", "<strong>with emphasis</strong>");
  expect(clipboard(note.body, "paste", data)).toBe(true);
  await expect.poll(note.read).toContain("**with emphasis**");
  await note.screen.unmount();
});

test("ordinary Markdown images remain literal and never request an external file", async () => {
  const source =
    "![remote](https://images.example.test/photo.png) ![local](pic.png) " +
    "![broken](data:image/png;base64,AAAA) ![vector](data:image/svg+xml;base64,PHN2Zz4=)\n";
  const note = await openNote(source, false);
  expect(imageIn(note.body)).toBeNull();
  expect(note.body.textContent).toBe(source.trim());
  await note.screen.unmount();
});

test("a corrupt picture leaves the note intact and can be followed by a valid paste", async () => {
  const note = await openNote();
  paste(note.body, new File(["invalid"], "bad.png", { type: "image/png" }));
  await expect
    .element(note.screen.getByRole("alert"))
    .toHaveTextContent("Couldn’t paste this image.");
  expect(note.change).not.toHaveBeenCalled();
  paste(note.body, await png(1500, 750));
  await expect.poll(() => imageIn(note.body)?.naturalWidth).toBe(1024);
  expect(imageIn(note.body)?.naturalHeight).toBe(512);
  expect(note.screen.container.querySelector('[role="alert"]')).toBeNull();
  await note.screen.unmount();
});

test("an oversized bitmap header is refused before decode", async () => {
  const note = await openNote();
  const bytes = await (await png()).arrayBuffer();
  new DataView(bytes).setUint32(16, 100000);
  const decode = vi.spyOn(window, "createImageBitmap");
  try {
    paste(note.body, new File([bytes], "wide.png", { type: "image/png" }));
    await expect.element(note.screen.getByRole("alert")).toBeVisible();
    expect(decode).not.toHaveBeenCalled();
    expect(note.change).not.toHaveBeenCalled();
  } finally {
    decode.mockRestore();
    await note.screen.unmount();
  }
});

async function detailedPng(width: number, height: number) {
  const canvas = document.createElement("canvas");
  canvas.width = width;
  canvas.height = height;
  const context = canvas.getContext("2d")!;
  const pixels = context.createImageData(width, height);
  // Reproducible noise keeps the PNG from compressing to a few bytes.
  let seed = 42;
  for (let index = 0; index < pixels.data.length; index++) {
    seed = (1664525 * seed + 1013904223) >>> 0;
    pixels.data[index] = seed >>> 24;
  }
  context.putImageData(pixels, 0, 0);
  const bytes = await new Promise<Blob | null>((resolve) => canvas.toBlob(resolve));
  return new File([bytes!], "large.png", { type: "image/png" });
}

test("a detailed picture is reduced to fit the note without stretching", async () => {
  const note = await openNote();
  const file = await detailedPng(640, 480);
  expect(file.size).toBeGreaterThan(512 * 1024);
  paste(note.body, file);
  await expect.poll(() => imageIn(note.body)?.naturalWidth).toBeGreaterThan(0);
  const image = imageIn(note.body)!;
  expect(image.naturalWidth).toBeLessThan(640);
  expect(image.naturalWidth * 3).toBe(image.naturalHeight * 4);
  expect(atob(image.src.split(",")[1]!).length).toBeLessThanOrEqual(512 * 1024);
  await note.screen.unmount();
});

test("a second picture fits the remaining bytes without rewriting the first", async () => {
  const note = await openNote();
  const file = await detailedPng(392, 294);
  const widths = (body: HTMLElement) =>
    Array.from(
      body.querySelectorAll<HTMLImageElement>(".note-picture img"),
      (img) => img.naturalWidth,
    );
  paste(note.body, file);
  await expect.poll(() => widths(note.body)).toEqual([392]);
  const first = note.read();
  expect(first.length).toBeGreaterThan(512 * 1024);
  paste(note.body, file);
  await expect.poll(() => widths(note.body)).toEqual([392, 320]);
  const both = note.read();
  expect(both.startsWith(first.trimEnd())).toBe(true);
  expect(new TextEncoder().encode(both).byteLength).toBeLessThanOrEqual(1024 * 1024);

  // Replacing both pictures frees their space before the next encode.
  await userEvent.keyboard(
    navigator.platform.includes("Mac") ? "{Meta>}a{/Meta}" : "{Control>}a{/Control}",
  );
  paste(note.body, file);
  await expect.poll(() => widths(note.body)).toEqual([392]);
  expect(note.read()).not.toContain("Before");
  await note.screen.unmount();

  const reopened = await openNote(both, false);
  await expect.poll(() => widths(reopened.body)).toEqual([392, 320]);
  expect(reopened.change).not.toHaveBeenCalled();
  await reopened.screen.unmount();
});

test("read-only notes and code blocks leave image data out of the document", async () => {
  const picture = await png();
  for (const [source, editable] of [
    ["Frozen\n", false],
    ["    code\n", true],
  ] as const) {
    const note = await openNote(source, editable);
    paste(note.body, picture);
    await new Promise((resolve) => requestAnimationFrame(resolve));
    expect(imageIn(note.body)).toBeNull();
    expect(note.change).not.toHaveBeenCalled();
    await note.screen.unmount();
  }
});

test.each([20, 512])("refusing a paste with %i bytes free keeps the note", async (room) => {
  // The editor keeps the file's line endings even when only one paragraph is visible.
  const source = "Before" + "\n".repeat(1024 * 1024 - 6 - room);
  const note = await openNote(source);
  paste(note.body, await detailedPng(48, 36));
  await expect
    .element(note.screen.getByRole("alert"))
    .toHaveTextContent("The image won’t fit in this note.");
  expect(note.change).not.toHaveBeenCalled();
  expect(imageIn(note.body)).toBeNull();
  await note.screen.unmount();
});

test("an unavailable worker falls back to the original file and releases the worker", async () => {
  const note = await openNote();
  const file = await png(52, 26);
  const terminate = vi.fn();
  const started = vi.fn();
  class UnavailableWorker {
    onerror?: () => void;
    terminate = terminate;
    postMessage({ bitmap }: { bitmap: ImageBitmap }) {
      started();
      bitmap.close();
      queueMicrotask(() => this.onerror?.());
    }
  }
  vi.stubGlobal("OffscreenCanvas", class {});
  vi.stubGlobal("Worker", UnavailableWorker);
  try {
    paste(note.body, file);
    await expect.poll(() => imageIn(note.body)?.naturalWidth).toBe(52);
    expect(started).toHaveBeenCalledTimes(1);
    expect(terminate).toHaveBeenCalledTimes(1);
    expect(note.change).toHaveBeenCalledTimes(1);
  } finally {
    vi.unstubAllGlobals();
    await note.screen.unmount();
  }
});

test("a paste retired before the image reader loads never reads the file", async () => {
  const note = await openNote();
  const first = await png();
  const second = await png(60);
  const read = vi.spyOn(File.prototype, "arrayBuffer");
  try {
    expect(paste(note.body, first)).toBe(true);
    note.body.blur();
    note.body.focus();
    expect(paste(note.body, second)).toBe(true);
    await expect.poll(() => imageIn(note.body)?.naturalWidth).toBe(60);
    expect(read).toHaveBeenCalledTimes(1);
    expect(note.change).toHaveBeenCalledTimes(1);
  } finally {
    read.mockRestore();
    await note.screen.unmount();
  }
});

test("a second paste waits for a retired decode and uses the new caret", async () => {
  const note = await openNote();
  const first = await png();
  const second = await png(60, 30);
  const bitmap = await createImageBitmap(first);
  let finish!: (bitmap: ImageBitmap) => void;
  const pending = new Promise<ImageBitmap>((resolve) => {
    finish = resolve;
  });
  const decode = vi.spyOn(window, "createImageBitmap").mockReturnValueOnce(pending);
  try {
    expect(paste(note.body, first)).toBe(true);
    await expect.poll(() => decode.mock.calls.length).toBe(1);
    await userEvent.keyboard("{ArrowLeft}");
    expect(paste(note.body, second)).toBe(true);
    expect(decode).toHaveBeenCalledTimes(1);
    finish(bitmap);
    await expect.poll(() => imageIn(note.body)?.naturalWidth).toBe(60);
    expect(note.read()).toMatch(/^Befor!\[\]\(data:image\/png;base64,[A-Za-z0-9+/=]+\)e\n$/u);
    expect(note.change).toHaveBeenCalledTimes(1);
  } finally {
    finish(bitmap);
    decode.mockRestore();
    await note.screen.unmount();
  }
});

test.each(["typing", "caret", "blur", "read only", "closed"] as const)(
  "a pending paste is retired when the note changes (%s)",
  async (change) => {
    const note = await openNote();
    const file = await png();
    const bitmap = await createImageBitmap(file);
    const released = vi.spyOn(bitmap, "close");
    let finish!: (bitmap: ImageBitmap) => void;
    const pending = new Promise<ImageBitmap>((resolve) => {
      finish = resolve;
    });
    const decode = vi.spyOn(window, "createImageBitmap").mockReturnValueOnce(pending);
    try {
      paste(note.body, file);
      await expect.poll(() => decode.mock.calls.length).toBe(1);
      if (change === "typing") await userEvent.keyboard("!");
      if (change === "caret") await userEvent.keyboard("{ArrowLeft}{ArrowRight}");
      if (change === "blur") {
        note.body.blur();
        note.body.focus();
      }
      if (change === "read only") {
        await note.screen.rerender({ editable: false });
        await note.screen.rerender({ editable: true });
      }
      if (change === "closed") await note.screen.unmount();
      finish(bitmap);
      await expect.poll(() => released.mock.calls.length).toBe(1);
      expect(note.read()).toBe(change === "typing" ? "Before!\n" : "Before\n");
      expect(imageIn(note.body)).toBeNull();
    } finally {
      finish(bitmap);
      decode.mockRestore();
      released.mockRestore();
      if (change !== "closed") await note.screen.unmount();
    }
  },
);
