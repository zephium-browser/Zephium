import { closeHistory } from "@tiptap/pm/history";
import type { Transaction } from "@tiptap/pm/state";
import type { EditorView } from "@tiptap/pm/view";
import type { MarkdownDocument } from "../markdown/document";
import { markdownSlice } from "./behaviour";

// A note is one Markdown file. The native limit covers the entire UTF-8 file,
// including the base64 expansion (zephium-core/src/notes.rs).
const NOTE_BYTES = 1024 * 1024;
const IMAGE_BYTES = NOTE_BYTES / 2;
const LONG_EDGE = 1024;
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

async function picture(file: File, current: () => boolean) {
  if (
    file.size > 8 * 1024 * 1024 ||
    !staticPng(new Uint8Array(await file.arrayBuffer()), 4096) ||
    !current()
  )
    return null;
  const bitmap = await createImageBitmap(file);
  const canvas = document.createElement("canvas");
  try {
    const context = canvas.getContext("2d");
    if (!context) return null;
    const longest = Math.max(bitmap.width, bitmap.height);
    for (const edge of [LONG_EDGE, 768, 512, 320]) {
      if (edge < LONG_EDGE && edge >= longest) continue;
      if (!current()) return null;
      const scale = Math.min(1, edge / longest);
      canvas.width = Math.max(1, Math.round(bitmap.width * scale));
      canvas.height = Math.max(1, Math.round(bitmap.height * scale));
      context.drawImage(bitmap, 0, 0, canvas.width, canvas.height);
      const blob = await new Promise<Blob | null>((resolve) => canvas.toBlob(resolve, "image/png"));
      if (!blob?.size || blob.type !== "image/png") return null;
      if (blob.size <= IMAGE_BYTES) return readData(blob);
    }
    return null;
  } finally {
    canvas.width = canvas.height = 1;
    bitmap.close();
  }
}

export function picturePaste(
  markdown: MarkdownDocument,
  editingSession: () => number,
  report: (failed: boolean) => void,
) {
  let reading = false;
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
    const insert = (tr: Transaction) => {
      if (
        !tr.docChanged ||
        new TextEncoder().encode(markdown.serialize(tr.doc)).byteLength > NOTE_BYTES
      )
        return report(true);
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
      else report(true);
      return true;
    }
    if (file?.type !== "image/png") return false;
    if (reading) return true;
    reading = true;
    report(false);
    const session = editingSession();
    const current = () =>
      !view.isDestroyed &&
      view.editable &&
      !view.composing &&
      view.state === state &&
      editingSession() === session;
    void picture(file, current)
      .then((url) => {
        if (!current()) return;
        if (!url?.startsWith(PREFIX)) return report(true);
        const node = view.state.schema.nodes.rawInline!.create({ source: `![](${url})` });
        insert(closeHistory(view.state.tr).replaceSelectionWith(node, false));
      })
      .catch(() => {
        if (current()) report(true);
      })
      .finally(() => {
        reading = false;
      });
    return true;
  };
}
