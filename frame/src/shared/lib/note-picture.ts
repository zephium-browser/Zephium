export const IMAGE_BYTES = 512 * 1024;
export const LONG_EDGE = 1024;

/** Bound the raster before giving either clipboard or note bytes to a decoder. */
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
    if (type === 0x6163544c) return false; // acTL, animated PNG
    if (type === 0x49444154 && length) pixels = true; // IDAT
    if (type === 0x49454e44) return pixels && !length && at + 12 === bytes.length; // IEND
    at += 12 + length;
  }
  return false;
}

// A note is one Markdown file. The native limit covers the entire UTF-8 file,
// including the base64 expansion (zephium-core/src/notes.rs).
export const NOTE_BYTES = 1024 * 1024;

export type NotePicture = { src: string; alt: string };

/** Only inline PNG data can render. Local paths and remote Markdown images stay literal. */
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
    // Invalid base64 is still the person's Markdown.
  }
  return null;
}

// Leave four-space indentation intact as code. A new note starts in the title.
const leadingSpace = /^(?:[ \t]*\r?\n)* {0,3}/u;

/** Only the start of the title or the first paragraph may supply a cover. */
export function noteCover(markdown: string) {
  if (typeof markdown !== "string" || markdown.length > NOTE_BYTES) return null;
  const first = markdown.replace(leadingSpace, "");
  const title = /^#{1,6}[ \t]+/u.exec(first);
  if (!title) return inlinePicture(first, true);
  const heading = first.slice(title[0].length);
  const picture = inlinePicture(heading, true);
  const end = heading.indexOf("\n");
  if (picture || end < 0) return picture;
  return inlinePicture(heading.slice(end + 1).replace(leadingSpace, ""), true);
}
