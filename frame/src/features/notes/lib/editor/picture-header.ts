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

/** Read dimensions from a sequential or progressive JPEG frame, past any metadata. */
function jpeg(bytes: Uint8Array, limit: number) {
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  if (bytes.length < 4 || view.getUint16(0) !== 0xffd8) return false;
  for (let at = 2; at + 4 <= bytes.length;) {
    if (bytes[at++] !== 0xff) return false;
    while (bytes[at] === 0xff) at++;
    const marker = bytes[at++]!;
    if (at + 2 > bytes.length || marker === 0xda || marker === 0xd9) return false;
    const length = view.getUint16(at);
    if (length < 2 || length > bytes.length - at) return false;
    if (marker === 0xc0 || marker === 0xc1 || marker === 0xc2) {
      if (length < 11 || length !== 8 + 3 * bytes[at + 7]!) return false;
      const height = view.getUint16(at + 3);
      const width = view.getUint16(at + 5);
      return width > 0 && height > 0 && width <= limit && height <= limit;
    }
    at += length;
  }
  return false;
}

/** Extended WebP has a canvas as well as an encoded frame. Check both. */
function webp(bytes: Uint8Array, limit: number) {
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const tag = (at: number) => String.fromCharCode(...bytes.subarray(at, at + 4));
  if (
    bytes.length < 12 ||
    tag(0) !== "RIFF" ||
    tag(8) !== "WEBP" ||
    view.getUint32(4, true) !== bytes.length - 8
  )
    return false;
  const size24 = (at: number) => 1 + view.getUint16(at, true) + (bytes[at + 2]! << 16);
  let canvas: { width: number; height: number } | undefined;
  let frame = false;
  for (let at = 12; at < bytes.length;) {
    if (at + 8 > bytes.length) return false;
    const type = tag(at);
    const length = view.getUint32(at + 4, true);
    const start = at + 8;
    at = start + length + (length & 1);
    if (at > bytes.length || type === "ANIM" || type === "ANMF") return false;
    if (type === "VP8X") {
      if (start !== 20 || length !== 10 || bytes[start]! & 2) return false;
      canvas = { width: size24(start + 4), height: size24(start + 7) };
      continue;
    }
    let width: number, height: number;
    if (type === "VP8L") {
      if (length < 5 || bytes[start] !== 0x2f) return false;
      const bits = view.getUint32(start + 1, true);
      width = 1 + (bits & 0x3fff);
      height = 1 + ((bits >>> 14) & 0x3fff);
    } else if (type === "VP8 ") {
      if (length < 10 || bytes[start + 3] !== 0x9d || view.getUint16(start + 4) !== 0x012a)
        return false;
      width = view.getUint16(start + 6, true) & 0x3fff;
      height = view.getUint16(start + 8, true) & 0x3fff;
    } else continue;
    if (frame || !width || !height || width > limit || height > limit) return false;
    if (canvas && (width !== canvas.width || height !== canvas.height)) return false;
    frame = true;
  }
  return frame;
}

export const pictureHeaders = new Map([
  ["image/png", staticPng],
  ["image/jpeg", jpeg],
  ["image/webp", webp],
]);
