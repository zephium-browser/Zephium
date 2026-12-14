import { closeHistory } from "@tiptap/pm/history";
import type { Transaction } from "@tiptap/pm/state";
import type { EditorView } from "@tiptap/pm/view";
import type { MarkdownDocument } from "../markdown/document";
import { markdownSlice } from "./behaviour";
import { type EncodedPicture, encodePicture, IMAGE_BYTES, LONG_EDGE } from "./encode-picture";

// A note is one Markdown file. The native limit covers the entire UTF-8 file,
// including the base64 expansion (zephium-core/src/notes.rs).
const NOTE_BYTES = 1024 * 1024;
const PREFIX = "data:image/png;base64,";

/** Bound the raster before giving either clipboard or note bytes to a decoder. */
function staticPng(bytes: Uint8Array, limit: number) {
  if (bytes.length < 33) return false;
  const data = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  if (
    data.getUint32(0) !== 0x89504e47 ||
    data.getUint32(4) !== 0x0d0a1a0a ||
    data.getUint32(8) !== 13 ||
    data.getUint32(12) !== 0x49484452
  )
    return false;
  const width = data.getUint32(16);
  const height = data.getUint32(20);
  if (!width || !height || width > limit || height > limit) return false;
  let pixels = false;
  for (let at = 33; at + 12 <= bytes.length;) {
    const length = data.getUint32(at);
    if (length > bytes.length - at - 12) return false;
    const type = data.getUint32(at + 4);
    if (type === 0x6163544c) return false; // acTL, animated PNG
    if (type === 0x49444154 && length) pixels = true; // IDAT
    if (type === 0x49454e44) return pixels && !length && at + 12 === bytes.length; // IEND
    at += 12 + length;
  }
  return false;
}

/** Only inline PNG data can render. Local paths and remote Markdown images stay literal. */
export function embeddedPicture(source: string) {
  if (!source.startsWith("![") || source.length > NOTE_BYTES) return null;
  const match =
    /^!\[([^\]\r\n]{0,200})\]\((data:image\/png;base64,([A-Za-z0-9+/]+={0,2}))\)$/u.exec(source);
  if (!match || match[3]!.length > Math.ceil(IMAGE_BYTES / 3) * 4) return null;
  try {
    const raw = atob(match[3]!);
    if (raw.length > IMAGE_BYTES) return null;
    const bytes = new Uint8Array(raw.length);
    for (let i = 0; i < bytes.length; i++) bytes[i] = raw.charCodeAt(i);
    if (staticPng(bytes, LONG_EDGE)) return { alt: match[1]!, src: match[2]! };
  } catch {
    // Invalid base64 is still the person's Markdown.
  }
  return null;
}

function readData(blob: Blob): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result));
    reader.onerror = reader.onabort = () => reject(reader.error);
    reader.readAsDataURL(blob);
  });
}

// On a busy page each main-thread PNG encode can wait a second for an
// idle slot. Transfer the bitmap once for the whole resize loop.
async function background(bitmap: ImageBitmap, limit: number) {
  const worker = new Worker(new URL("./picture.worker.ts", import.meta.url), { type: "module" });
  let timer: ReturnType<typeof setTimeout> | undefined;
  try {
    return await new Promise<EncodedPicture>((resolve) => {
      timer = setTimeout(() => resolve(null), 3000);
      worker.onmessage = ({ data }: MessageEvent<EncodedPicture>) => resolve(data);
      worker.onerror = worker.onmessageerror = () => resolve(null);
      worker.postMessage({ bitmap, limit }, [bitmap]);
    });
  } finally {
    clearTimeout(timer);
    worker.terminate();
  }
}

async function picture(file: File, limit: number, current: () => boolean) {
  if (
    file.size > 8 * 1024 * 1024 ||
    !staticPng(new Uint8Array(await file.arrayBuffer()), 4096) ||
    !current()
  )
    return null;
  let bitmap = await createImageBitmap(file);
  try {
    if (!current()) return null;
    let blob: EncodedPicture = null;
    if (typeof Worker !== "undefined" && typeof OffscreenCanvas !== "undefined") {
      // Some hosts expose the canvas but cannot start a module worker.
      blob = await background(bitmap, limit).catch(() => null);
    }
    if (!blob && current()) {
      if (!bitmap.width) bitmap = await createImageBitmap(file);
      blob = await encodePicture(bitmap, document.createElement("canvas"), limit, current);
    }
    if (blob === "size") return "size";
    return blob && current() ? readData(blob) : null;
  } finally {
    bitmap.close();
  }
}

export type PictureError = "image" | "size" | null;

export function picturePaste(
  markdown: MarkdownDocument,
  editingSession: () => number,
  report: (error: PictureError) => void,
) {
  // Keep one decode in flight. A newer paste replaces the waiting one and
  // retires the active result, even if the caret has not moved.
  let reading = false;
  let queued: (() => void) | null = null;
  return (view: EditorView, event: ClipboardEvent) => {
    const files = event.clipboardData?.files;
    const file = files?.length === 1 ? files[0] : null;
    const state = view.state;
    const { selection } = state;
    if (
      !view.editable ||
      view.composing ||
      selection.$from.parent.type.spec.code ||
      selection.$from.marks().some((mark) => mark.type.spec.code)
    )
      return false;
    const bytes = (tr: Transaction) =>
      new TextEncoder().encode(markdown.serialize(tr.doc)).byteLength;
    const insert = (tr: Transaction) => {
      if (!tr.docChanged) return report("image");
      if (bytes(tr) > NOTE_BYTES) return report("size");
      view.dispatch(tr.setMeta("paste", true).setMeta("uiEvent", "paste").scrollIntoView());
    };

    // Notes copies both Markdown and HTML. The HTML span alone loses its source.
    if (!files?.length) {
      const text = event.clipboardData?.getData("text/plain") ?? "";
      if (!text.includes(`](${PREFIX}`) || !text.includes("![")) return false;
      const html = event.clipboardData?.getData("text/html");
      if (html && !html.includes("data-raw-inline")) return false;
      const slice = text.length <= NOTE_BYTES && markdownSlice(state.schema, text);
      if (slice) insert(closeHistory(state.tr).replaceSelection(slice));
      else report(text.length > NOTE_BYTES ? "size" : "image");
      return true;
    }
    if (file?.type !== "image/png") return false;
    report(null);
    const session = editingSession();
    const current = () =>
      !queued &&
      !view.isDestroyed &&
      view.editable &&
      !view.composing &&
      view.state === state &&
      editingSession() === session;
    const withPicture = (url: string) => {
      const node = state.schema.nodes.rawInline!.create({ source: `![](${url})` });
      return closeHistory(state.tr).replaceSelectionWith(node, false);
    };
    const start = () => {
      if (!current()) return;
      // Measure the replacement with an empty payload. Each four base64
      // characters leave room for three bytes of PNG data.
      const remaining = NOTE_BYTES - bytes(withPicture(PREFIX));
      const limit = Math.min(IMAGE_BYTES, 3 * Math.floor(remaining / 4));
      if (limit <= 0) return report("size");
      reading = true;
      void picture(file, limit, current)
        .then((url) => {
          if (!current()) return;
          if (url === "size") return report("size");
          if (!url?.startsWith(PREFIX)) return report("image");
          insert(withPicture(url));
        })
        .catch(() => {
          if (current()) report("image");
        })
        .finally(() => {
          reading = false;
          const next = queued;
          queued = null;
          next?.();
        });
    };
    if (reading) queued = start;
    else start();
    return true;
  };
}
