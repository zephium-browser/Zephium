import { commands } from "$shared/ipc/bindings";

/**
 * Native page frames retain their bounded original pixels for screen DPI and
 * canvas zoom; photos have small copies at the size the canvas shows them.
 * The canvas keeps decoded copies within a byte budget, and the
 * webview's own cache of pictures is emptied once the works that used them
 * are left or the screen has been still.
 */
const BUDGET = 16 * 1024 * 1024;
const MEDIA = /^(?:zephium-media:\/\/localhost|http:\/\/zephium-media\.localhost(?::\d+)?)\//u;
const FRAME =
  /^(?:zephium-media:\/\/localhost|http:\/\/zephium-media\.localhost(?::\d+)?)\/frame\//u;
const FIXED =
  /^(?:zephium-media:\/\/localhost|http:\/\/zephium-media\.localhost)\/(?:desk|link)\//u;
const LINK = /^(?:zephium-media:\/\/localhost|http:\/\/zephium-media\.localhost)\/link\//u;
const RETRY = Symbol("link picture retry");
type Decoded = ImageBitmap | typeof RETRY | null;

/** A picture's address asking for the copy `width` CSS pixels wide, as sharp as the screen shows it. */
export function thumbSrc(url: string, width: number): string {
  if (!MEDIA.test(url) || FRAME.test(url) || FIXED.test(url)) return url;
  return `${url}${url.includes("?") ? "&" : "?"}w=${pixelsOf(width)}`;
}
const pixelsOf = (width: number) =>
  Math.ceil(width * Math.min(2, globalThis.devicePixelRatio || 1));

type Kept = { bitmap: Promise<Decoded>; bytes: number };
const kept = new Map<string, Kept>();
let held = 0;
const consumers = new Map<string, number>();
const keyOf = (url: string, width: number) => (FRAME.test(url) ? url : `${width}|${url}`);
const pending = new Set<() => Promise<void>>();
let drawing = 0;

function pump() {
  while (drawing < 2 && pending.size) {
    const next = pending.values().next().value!;
    pending.delete(next);
    drawing++;
    void next().finally(() => {
      drawing--;
      pump();
    });
  }
}

function leave(key: string) {
  const count = consumers.get(key)! - 1;
  if (count) {
    consumers.set(key, count);
    return;
  }
  consumers.delete(key);
  const entry = kept.get(key);
  if (!entry) return;
  kept.delete(key);
  held -= entry.bytes;
  void entry.bitmap.then(closeBitmap);
}

/**
 * Drawn in memory, not on the GPU: an accelerated canvas is a compositing
 * layer of its own, and one on the canvas turns the whole transformed canvas
 * into a layer with a backing store the size of everything on it.
 */
const SOFT: CanvasRenderingContext2DSettings = { willReadFrequently: true };

/** Lets go of a canvas's pixels now rather than whenever the collector gets to it. */
function drop(canvas: HTMLCanvasElement) {
  canvas.width = 0;
  canvas.height = 0;
}

async function decode(url: string, width: number): Promise<Decoded> {
  const image = new Image();
  image.decoding = "async";
  image.src = thumbSrc(url, width);
  let scratch: HTMLCanvasElement | null = null;
  try {
    await image.decode();
    if (!image.naturalWidth) return null;
    if (LINK.test(url) && image.naturalWidth === 481 && image.naturalHeight === 1) return RETRY;
    // The native frame is already bounded to 640 pixels and 1 MiB. Decode it
    // once per generation, without a second resize or a lossy JPEG round trip.
    if (FRAME.test(url)) return await createImageBitmap(image);
    const scale = Math.min(1, pixelsOf(width) / image.naturalWidth);
    if (scale === 1) return await createImageBitmap(image);
    scratch = document.createElement("canvas");
    scratch.width = Math.max(1, Math.round(image.naturalWidth * scale));
    scratch.height = Math.max(1, Math.round(image.naturalHeight * scale));
    const context = scratch.getContext("2d", SOFT);
    if (!context) return null;
    context.imageSmoothingQuality = "high";
    context.drawImage(image, 0, 0, scratch.width, scratch.height);
    return await createImageBitmap(scratch);
  } catch {
    return null;
  } finally {
    image.src = "";
    if (scratch) drop(scratch);
  }
}

function closeBitmap(bitmap: Decoded) {
  if (bitmap && bitmap !== RETRY) bitmap.close();
}

let shown = 0;
let releasing: ReturnType<typeof setTimeout> | undefined;
let releasedAt = 0;
let waking: AbortController | undefined;
/** How long after the last canvas that drew a picture is gone, and after pictures were last decoded with some still on show, the copies go. */
const LEFT_MS = 4000;
const STILL_MS = 20_000;

async function releaseNativeMemory() {
  waking?.abort();
  const listeners = new AbortController();
  waking = listeners;
  let idle = true;
  const restore = () => {
    void commands.workReleaseMemory(false).catch(() => false);
  };
  const wake = () => {
    idle = false;
    listeners.abort();
    restore();
  };
  for (const event of ["pointermove", "pointerdown", "wheel", "keydown", "focusin"]) {
    document.addEventListener(event, wake, {
      capture: true,
      passive: true,
      signal: listeners.signal,
    });
  }
  try {
    await commands.workReleaseMemory(true);
    // Activity may arrive before the native idle request has settled.
    if (!idle) restore();
  } catch {
    listeners.abort();
  }
}

function releaseLater(after: number) {
  clearTimeout(releasing);
  releasing = setTimeout(() => {
    releasing = undefined;
    for (const entry of kept.values()) void entry.bitmap.then(closeBitmap);
    kept.clear();
    held = 0;
    if (Date.now() - releasedAt < 10_000) return;
    releasedAt = Date.now();
    try {
      void releaseNativeMemory();
    } catch {
      // Off the app (a test page), there is no webview to ask.
    }
  }, after);
}

/**
 * A live run decodes a new frame for every look at a page, and the webview's
 * cache keeps each one while the screen keeps changing. Once a budget's worth
 * has been decoded since the last release, the cache is emptied right away.
 */
let fresh = 0;
const TRIM_MS = 15_000;
function trimWhileLive(bytes: number) {
  fresh += bytes;
  if (fresh < BUDGET || Date.now() - releasedAt < TRIM_MS) return;
  fresh = 0;
  releasedAt = Date.now();
  void commands
    .workReleaseMemory(true)
    .then(() => commands.workReleaseMemory(false))
    .catch(() => false);
}

function evict() {
  for (const [key, entry] of kept) {
    if (held <= BUDGET) return;
    kept.delete(key);
    held -= entry.bytes;
    void entry.bitmap.then(closeBitmap);
  }
}

/** The frame's thumbnail at a width, made once and kept among the most recently used. */
function frameThumbnail(url: string, width: number): Promise<Decoded> {
  const key = keyOf(url, width);
  const hit = kept.get(key);
  if (hit) {
    kept.delete(key);
    kept.set(key, hit);
    return hit.bitmap;
  }
  releaseLater(shown ? STILL_MS : LEFT_MS);
  const entry: Kept = { bitmap: decode(url, width), bytes: 0 };
  kept.set(key, entry);
  void entry.bitmap.then((bitmap) => {
    if (kept.get(key) !== entry) return;
    if (!bitmap || bitmap === RETRY) {
      kept.delete(key);
      return;
    }
    entry.bytes = bitmap.width * bitmap.height * 4;
    held += entry.bytes;
    evict();
    trimWhileLive(entry.bytes);
  });
  return entry.bitmap;
}

/** Draws a decoded copy into the canvas at its display size; false when nothing could be drawn. */
function paint(canvas: HTMLCanvasElement, bitmap: ImageBitmap, url: string, width: number) {
  if (!bitmap.width || !bitmap.height) return false;
  try {
    // Keep DOM canvas pixels at their display size too: the shared bitmap
    // budget does not include each card's software backing store.
    const scale = FRAME.test(url) ? Math.min(1, pixelsOf(width) / bitmap.width) : 1;
    canvas.width = Math.max(1, Math.round(bitmap.width * scale));
    canvas.height = Math.max(1, Math.round(bitmap.height * scale));
    const context = canvas.getContext("2d", SOFT);
    if (!context) return false;
    context.imageSmoothingQuality = "high";
    context.drawImage(bitmap, 0, 0, canvas.width, canvas.height);
    return true;
  } catch {
    return false;
  }
}

type Thumb = { url: string; width: number; onmissing?: () => void; onretry?: () => void };
/**
 * Draws a picture's small copy into a canvas, and the next one when the
 * picture changes; one that won't load says so. The canvas lets its pixels
 * go as it leaves the page.
 */
export function thumbnail(canvas: HTMLCanvasElement, frame: Thumb) {
  let current = frame.url;
  let width = frame.width;
  let missing = frame.onmissing;
  let retry = frame.onretry;
  let key = keyOf(current, width);
  consumers.set(key, (consumers.get(key) ?? 0) + 1);
  let gone = false;
  let generation = 0;
  shown += 1;
  const draw = async (again = false): Promise<void> => {
    const requested = generation;
    const url = current;
    const askedWidth = width;
    if (!Number.isFinite(askedWidth) || askedWidth <= 0) return missing?.();
    const bitmap = await frameThumbnail(url, askedWidth);
    if (gone || current !== url || requested !== generation) return;
    if (bitmap === RETRY) return (retry ?? missing)?.();
    if (!bitmap) return missing?.();
    if (paint(canvas, bitmap, url, askedWidth)) return;
    // A copy let go before it was drawn, or a sheet the webview would not give: a picture on
    // show is never left blank. It is made again once, then stands as missing.
    const key = keyOf(url, askedWidth);
    const entry = kept.get(key);
    if (entry && (await entry.bitmap) === bitmap) {
      kept.delete(key);
      held -= entry.bytes;
    }
    if (again) return missing?.();
    return draw(true);
  };
  const queued = () => draw();
  const request = () => {
    generation++;
    pending.add(queued);
    pump();
  };
  request();
  return {
    update(next: Thumb) {
      missing = next.onmissing;
      retry = next.onretry;
      if (next.url === current && next.width === width) return;
      const nextKey = keyOf(next.url, next.width);
      if (key !== nextKey) {
        leave(key);
        key = nextKey;
        consumers.set(key, (consumers.get(key) ?? 0) + 1);
      }
      current = next.url;
      width = next.width;
      request();
    },
    destroy() {
      gone = true;
      pending.delete(queued);
      leave(key);
      shown -= 1;
      if (!shown) releaseLater(LEFT_MS);
      drop(canvas);
    },
  };
}
