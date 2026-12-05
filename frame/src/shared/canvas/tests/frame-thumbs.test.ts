import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { mockBindings } from "$shared/testing/bindings";

vi.mock("$shared/ipc/bindings", () => mockBindings({ workReleaseMemory: vi.fn(async () => true) }));

const frame = (generation: number) =>
  `http://zephium-media.localhost/frame/attempt/step/${generation}`;
const pending = new Map<string, Promise<void>>();
let bitmaps: Array<{ width: number; height: number; close: ReturnType<typeof vi.fn> }>;
let images: string[];
let scratch: ReturnType<typeof vi.fn>;
const canvas = () => {
  const drawImage = vi.fn();
  return {
    width: 0,
    height: 0,
    isConnected: false,
    getContext: vi.fn(() => ({ drawImage, imageSmoothingQuality: "low" })),
    drawImage,
  };
};
const settle = async () => {
  for (let turn = 0; turn < 8; turn += 1) await Promise.resolve();
};

beforeEach(() => {
  vi.resetModules();
  vi.useFakeTimers();
  pending.clear();
  bitmaps = [];
  images = [];
  scratch = vi.fn(canvas);
  vi.stubGlobal("devicePixelRatio", 1);
  vi.stubGlobal("document", { createElement: scratch, addEventListener: vi.fn() });
  vi.stubGlobal(
    "Image",
    class {
      src = "";
      decoding = "";
      naturalWidth = 640;
      naturalHeight = 512;
      decode() {
        images.push(this.src);
        return pending.get(this.src) ?? Promise.resolve();
      }
    },
  );
  vi.stubGlobal(
    "createImageBitmap",
    vi.fn(
      async (source: {
        width?: number;
        height?: number;
        naturalWidth?: number;
        naturalHeight?: number;
      }) => {
        const bitmap = {
          width: source.width ?? source.naturalWidth ?? 640,
          height: source.height ?? source.naturalHeight ?? 512,
          close: vi.fn(),
        };
        bitmaps.push(bitmap);
        return bitmap;
      },
    ),
  );
});
afterEach(() => {
  vi.clearAllTimers();
  vi.useRealTimers();
});

test("only ordinary media pictures request a width; native frames retain their PNG address", async () => {
  const { thumbSrc } = await import("../frame-thumbs");
  const media = "zephium-media://localhost/01M3CTWDG20GFZPACD7905RSRJ/" + "b".repeat(64);
  expect(thumbSrc(media, 224)).toBe(`${media}?w=224`);
  expect(thumbSrc(`${media}?v=2`, 224)).toBe(`${media}?v=2&w=224`);
  expect(thumbSrc(frame(1), 288)).toBe(frame(1));
  const desk = "zephium-media://localhost/desk/profile/desk/name?v=1";
  const link = "http://zephium-media.localhost/link/profile/desk/5";
  expect(thumbSrc(desk, 288)).toBe(desk);
  expect(thumbSrc(link, 288)).toBe(link);
  expect(thumbSrc("zephium-media://localhost/frame/a/b/1", 288)).toBe(
    "zephium-media://localhost/frame/a/b/1",
  );
  expect(thumbSrc("data:image/png;base64,AAAA", 224)).toBe("data:image/png;base64,AAAA");
  expect(thumbSrc("https://example.com/a.png", 224)).toBe("https://example.com/a.png");
});

test("a link retry is neither drawn nor cached as a missing picture", async () => {
  const link = "zephium-media://localhost/link/profile/desk/7";
  let busy = true;
  vi.stubGlobal(
    "Image",
    class {
      src = "";
      naturalWidth = 0;
      naturalHeight = 0;
      async decode() {
        this.naturalWidth = busy ? 481 : 16;
        this.naturalHeight = 1;
      }
    },
  );
  const { thumbnail } = await import("../frame-thumbs");
  const target = canvas();
  const element = target as unknown as HTMLCanvasElement;
  const onmissing = vi.fn();
  const onretry = vi.fn();
  const action = thumbnail(element, { url: link, width: 40, onmissing, onretry });
  await settle();
  expect(onretry).toHaveBeenCalledOnce();
  expect(onmissing).not.toHaveBeenCalled();
  expect(target.drawImage).not.toHaveBeenCalled();
  expect(scratch).not.toHaveBeenCalled();

  busy = false;
  action.destroy();
  const again = thumbnail(element, { url: link, width: 40, onmissing, onretry });
  await settle();
  expect(scratch).not.toHaveBeenCalled();
  expect(target.width).toBe(16);
  expect(target.drawImage).toHaveBeenCalledOnce();
  again.destroy();
});

test("a native generation decodes once across display widths, without scratch or JPEG resize", async () => {
  const { thumbnail, thumbSrc } = await import("../frame-thumbs");
  const small = canvas();
  const large = canvas();
  thumbnail(small as unknown as HTMLCanvasElement, { url: frame(1), width: 288 });
  thumbnail(large as unknown as HTMLCanvasElement, { url: frame(1), width: 360 });
  await settle();
  expect(images).toEqual([frame(1)]);
  expect(scratch).not.toHaveBeenCalled();
  expect(bitmaps).toHaveLength(1);
  expect(small.width).toBe(288);
  expect(large.width).toBe(360);
  expect(small.drawImage.mock.calls[0]?.[0]).toBe(bitmaps[0]);
  expect(large.drawImage.mock.calls[0]?.[0]).toBe(bitmaps[0]);
  vi.stubGlobal("devicePixelRatio", 2);
  expect(thumbSrc(frame(1), 360)).toBe(frame(1));
  const sharp = canvas();
  thumbnail(sharp as unknown as HTMLCanvasElement, { url: frame(1), width: 360 });
  await settle();
  expect(sharp.width).toBe(640);
  expect(bitmaps).toHaveLength(1);
  expect(thumbSrc("http://zephium-media.localhost/photo", 360)).toMatch(/\?w=720$/u);
});

test("a late older generation cannot draw over the newest page pixels", async () => {
  let release!: () => void;
  pending.set(frame(1), new Promise<void>((resolve) => (release = resolve)));
  const { thumbnail } = await import("../frame-thumbs");
  const shown = canvas();
  const action = thumbnail(shown as unknown as HTMLCanvasElement, { url: frame(1), width: 360 });
  action.update({ url: frame(2), width: 288 });
  await settle();
  const newest = bitmaps[0];
  expect(shown.drawImage).toHaveBeenCalledOnce();
  release();
  await settle();
  expect(shown.drawImage).toHaveBeenCalledOnce();
  expect(shown.drawImage.mock.calls[0]?.[0]).toBe(newest);
  expect(shown.width).toBe(288);
});

test("bitmap eviction closes the least recently used generation within 16 MiB", async () => {
  const { thumbnail } = await import("../frame-thumbs");
  for (let generation = 0; generation < 13; generation += 1) {
    thumbnail(canvas() as unknown as HTMLCanvasElement, { url: frame(generation), width: 360 });
    await settle();
  }
  expect(bitmaps).toHaveLength(13);
  // Twelve 640 x 512 RGBA bitmaps fit; the thirteenth exceeds the byte bound.
  expect(bitmaps[0]?.close).toHaveBeenCalledOnce();
  expect(bitmaps[12]?.close).not.toHaveBeenCalled();
  thumbnail(canvas() as unknown as HTMLCanvasElement, { url: frame(12), width: 288 });
  await settle();
  expect(bitmaps).toHaveLength(13);
  thumbnail(canvas() as unknown as HTMLCanvasElement, { url: frame(0), width: 360 });
  await settle();
  expect(bitmaps).toHaveLength(14);
  expect(bitmaps[1]?.close).toHaveBeenCalledOnce();
});

test("an updated width wins while the same generation is still decoding", async () => {
  let release!: () => void;
  pending.set(frame(1), new Promise<void>((resolve) => (release = resolve)));
  const { thumbnail } = await import("../frame-thumbs");
  const shown = canvas();
  const action = thumbnail(shown as unknown as HTMLCanvasElement, { url: frame(1), width: 360 });
  action.update({ url: frame(1), width: 288 });
  release();
  await settle();
  expect(bitmaps).toHaveLength(1);
  expect(shown.drawImage).toHaveBeenCalledOnce();
  expect(shown.width).toBe(288);
});

test("holds at most two pending decodes and drops superseded or unmounted requests", async () => {
  let first!: () => void;
  let second!: () => void;
  pending.set(frame(1), new Promise<void>((resolve) => (first = resolve)));
  pending.set(frame(2), new Promise<void>((resolve) => (second = resolve)));
  const { thumbnail } = await import("../frame-thumbs");
  const targets = [canvas(), canvas(), canvas(), canvas()];
  const actions = targets.map((target, i) =>
    thumbnail(target as unknown as HTMLCanvasElement, { url: frame(i + 1), width: 80 }),
  );
  expect(images).toEqual([frame(1), frame(2)]);
  actions[0]!.destroy();
  actions[2]!.update({ url: frame(5), width: 80 });
  actions[3]!.destroy();
  first();
  await settle();
  expect(images).toEqual([frame(1), frame(2), frame(5)]);
  expect(bitmaps[0]!.close).toHaveBeenCalledOnce();
  expect(targets[0]!.drawImage).not.toHaveBeenCalled();
  second();
  await settle();
  const bitmap = targets[2]!.drawImage.mock.calls[0]![0];
  actions[2]!.destroy();
  await settle();
  expect(bitmap.close).toHaveBeenCalledOnce();
  expect([targets[2]!.width, targets[2]!.height]).toEqual([0, 0]);
  actions[1]!.destroy();
});

test("last consumer closes a shared bitmap and invalid display sizes never decode", async () => {
  const { thumbnail } = await import("../frame-thumbs");
  const make = (width: number, onmissing = vi.fn()) =>
    thumbnail(canvas() as unknown as HTMLCanvasElement, { url: frame(1), width, onmissing });
  const a = make(160);
  const b = make(80);
  await settle();
  a.destroy();
  await settle();
  expect(bitmaps[0]!.close).not.toHaveBeenCalled();
  b.destroy();
  await settle();
  expect(bitmaps[0]!.close).toHaveBeenCalledOnce();
  for (const width of [NaN, Infinity, 0, -1]) {
    const refused = vi.fn();
    const invalid = make(width, refused);
    await settle();
    expect(refused).toHaveBeenCalledOnce();
    invalid.destroy();
  }
  expect(images).toHaveLength(1);
});

test("a picture on show is never left blank: a copy let go before it is drawn is made again", async () => {
  const { thumbnail } = await import("../frame-thumbs");
  const first = canvas();
  thumbnail(first as unknown as HTMLCanvasElement, { url: frame(1), width: 360 });
  await settle();
  // The copy is let go (trimmed or closed) before the next card on show draws it.
  bitmaps[0]!.width = 0;
  bitmaps[0]!.height = 0;
  const next = canvas();
  const onmissing = vi.fn();
  thumbnail(next as unknown as HTMLCanvasElement, { url: frame(1), width: 360, onmissing });
  await settle();
  await settle();
  expect(bitmaps).toHaveLength(2);
  expect(next.drawImage.mock.calls[0]?.[0]).toBe(bitmaps[1]);
  expect(onmissing).not.toHaveBeenCalled();

  // A sheet the webview will not give stands as missing, never as an empty picture.
  const refused = { ...canvas(), getContext: vi.fn(() => null) };
  thumbnail(refused as unknown as HTMLCanvasElement, { url: frame(2), width: 360, onmissing });
  await settle();
  await settle();
  expect(onmissing).toHaveBeenCalledOnce();
});
