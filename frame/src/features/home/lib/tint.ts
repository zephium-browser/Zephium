/** The soft colours a node without a picture may be washed in. */
const SOFT = ["sky", "mint", "lemon", "peach", "rose", "lilac"] as const;
export type Soft = (typeof SOFT)[number];

/** A host's own soft colour, the same every time it is drawn. */
export function softOf(host: string): Soft {
  let hash = 0x811c9dc5;
  for (const char of host.replace(/^www\./u, ""))
    hash = Math.imul(hash ^ char.codePointAt(0)!, 0x01000193);
  return SOFT[(hash >>> 0) % SOFT.length]!;
}

/** Pixels this chromatic count toward an icon's colour; greys and clear pixels do not. */
const CHROMA = 48;
const SEEN = 24;

/**
 * The colour an icon is drawn in, from its own pixels: the mean of its
 * coloured opaque pixels, or null for a grey or empty one.
 */
export function colourOf(image: ImageData): string | null {
  const pixels = image.data;
  let red = 0;
  let green = 0;
  let blue = 0;
  let count = 0;
  for (let index = 0; index < pixels.length; index += 4) {
    if (pixels[index + 3]! < 160) continue;
    const r = pixels[index]!;
    const g = pixels[index + 1]!;
    const b = pixels[index + 2]!;
    if (Math.max(r, g, b) - Math.min(r, g, b) < CHROMA) continue;
    red += r;
    green += g;
    blue += b;
    count += 1;
  }
  if (count < SEEN) return null;
  return `rgb(${Math.round(red / count)} ${Math.round(green / count)} ${Math.round(blue / count)})`;
}

/** The letter a name is drawn by when it has no icon. */
export const letterOf = (name: string) =>
  Array.from(name.replace(/^www\./u, "").trim())[0]?.toLocaleUpperCase() ?? "";
