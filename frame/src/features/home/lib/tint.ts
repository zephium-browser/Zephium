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

/** The letter a name is drawn by when it has no icon. */
export const letterOf = (name: string) =>
  Array.from(name.replace(/^www\./u, "").trim())[0]?.toLocaleUpperCase() ?? "";
