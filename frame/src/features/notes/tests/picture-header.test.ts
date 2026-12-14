import { expect, test } from "vitest";
import { pictureHeaders } from "../lib/editor/picture-header";

test("JPEG dimensions come from the frame, past metadata", () => {
  const valid = pictureHeaders.get("image/jpeg")!;
  const metadata = [0xff, 0xe1, 0, 4, 0xff, 0xc0];
  const frame = [0xff, 0xc2, 0, 11, 8, 0, 20, 0, 40, 1, 1, 0x11, 0];
  const bytes = Uint8Array.of(0xff, 0xd8, ...metadata, ...frame);
  expect(valid(bytes, 40)).toBe(true);
  expect(valid(bytes, 39)).toBe(false);
  expect(valid(bytes.subarray(0, -1), 40)).toBe(false);
  bytes[14] = 0;
  expect(valid(bytes, 40)).toBe(false);
});

// Solid 40 × 20 images encoded with libwebp, opaque and with an alpha channel.
const opaque =
  "UklGRkoAAABXRUJQVlA4ID4AAACQAwCdASooABQAPpFGnkslo6KhpWgAsBIJZwDQvoB+AAAr98NwAP7svY//jd25l2tz//KVeCxuc1WbeUgAAA==";
const transparent =
  "UklGRm4AAABXRUJQVlA4WAoAAAAQAAAAJwAAEwAAQUxQSAoAAAABB9DMiAhERP8DVlA4ID4AAACQAwCdASooABQAPpFGnkslo6KhpWgAsBIJZwDQvoB+AAAr98NwAP7svY//jd25l2tz//KVeCxuc1WbeUgAAA==";

test.each([opaque, transparent])("WebP bounds apply to the encoded pixels", (source) => {
  const valid = pictureHeaders.get("image/webp")!;
  const bytes = Uint8Array.from(atob(source), (c) => c.charCodeAt(0));
  expect(valid(bytes, 40)).toBe(true);
  expect(valid(bytes, 39)).toBe(false);
  expect(valid(bytes.subarray(0, -1), 40)).toBe(false);
});

test("extended WebP must be still and match its canvas", () => {
  const valid = pictureHeaders.get("image/webp")!;
  const bytes = Uint8Array.from(atob(transparent), (c) => c.charCodeAt(0));
  bytes[20]! |= 2;
  expect(valid(bytes, 40)).toBe(false);
  bytes[20]! &= ~2;
  bytes[24] = 10;
  expect(valid(bytes, 40)).toBe(false);
});
