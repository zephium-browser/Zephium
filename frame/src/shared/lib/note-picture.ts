import { noteOpening } from "./note-opening";

export const IMAGE_BYTES = 512 * 1024;
export const LONG_EDGE = 1024;

const ACTL = 0x6163544c;
const IDAT = 0x49444154;
const IEND = 0x49454e44;

export function staticPng(bytes: Uint8Array, limit: number) {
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
    if (type === ACTL) return false;
    if (type === IDAT && length) pixels = true;
    if (type === IEND) return pixels && !length && at + 12 === bytes.length;
    at += 12 + length;
  }
  return false;
}

export const NOTE_BYTES = 1024 * 1024;

export type NotePicture = { src: string; alt: string };

export function embeddedPicture(source: string): NotePicture | null {
  return inlinePicture(source, false);
}

function inlinePicture(source: string, allowCaption: boolean): NotePicture | null {
  if (!source.startsWith("![") || source.length > NOTE_BYTES) return null;
  const match = /^!\[([^\]\r\n]{0,200})\]\((data:image\/png;base64,([A-Za-z0-9+/]+={0,2}))\)/u.exec(
    source,
  );
  if (
    !match ||
    (!allowCaption && match[0] !== source) ||
    match[3]!.length > Math.ceil(IMAGE_BYTES / 3) * 4
  )
    return null;
  try {
    const raw = atob(match[3]!);
    if (raw.length > IMAGE_BYTES) return null;
    const bytes = new Uint8Array(raw.length);
    for (let i = 0; i < bytes.length; i++) bytes[i] = raw.charCodeAt(i);
    if (staticPng(bytes, LONG_EDGE)) return { alt: match[1]!, src: match[2]! };
  } catch {
    return null;
  }
  return null;
}

const leadingSpace = /^(?:[ \t]*\r?\n)* {0,3}/u;

export function noteCover(markdown: string) {
  if (typeof markdown !== "string" || markdown.length > NOTE_BYTES) return null;
  const { title, body } = noteOpening(markdown);
  const picture = title && inlinePicture(title, true);
  return picture || inlinePicture(markdown.slice(body).replace(leadingSpace, ""), true);
}
