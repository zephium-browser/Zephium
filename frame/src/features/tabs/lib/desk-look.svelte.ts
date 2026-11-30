import { SvelteMap } from "svelte/reactivity";
import { AREA_COLORS, AREA_SYMBOLS, type AreaIcon } from "$shared/ui/AreaGlyph";

/** A desk's mark and hue. Frame-local until the desk record carries its own look: replace with that field. */
export type DeskLook = { icon: Extract<AreaIcon, { kind: "symbol" }> | null; color: number };

const KEY = "zephium.desk.looks";
const MAX_KEPT = 512;
const chosen = new SvelteMap<string, DeskLook>();
const valid = (value: unknown): value is { i: number | null; c: number } => {
  if (typeof value !== "object" || value === null) return false;
  const { i, c } = value as Record<string, unknown>;
  return (
    (i === null ||
      (Number.isInteger(i) && (i as number) >= 0 && (i as number) < AREA_SYMBOLS.length)) &&
    Number.isInteger(c) &&
    (c as number) >= 0 &&
    (c as number) < AREA_COLORS
  );
};
try {
  const saved: unknown = JSON.parse(globalThis.localStorage?.getItem(KEY) ?? "{}");
  if (typeof saved === "object" && saved !== null)
    for (const [key, look] of Object.entries(saved).slice(0, MAX_KEPT))
      if (valid(look))
        chosen.set(key, {
          icon: look.i === null ? null : { kind: "symbol", index: look.i },
          color: look.c,
        });
} catch {
  // A private window or cleared storage: every desk keeps its own hue by its id.
}

const keyOf = (profile: string, desk: string) => `${profile}/${desk}`;

/** The hue a desk has before anyone chose one: one of the nine, the same every time. */
function hueOf(desk: string) {
  let hash = 0;
  for (const char of desk) hash = (hash * 31 + char.charCodeAt(0)) >>> 0;
  return 1 + (hash % (AREA_COLORS - 1));
}

export function deskLook(profile: string | undefined, desk: string): DeskLook {
  return (
    (profile ? chosen.get(keyOf(profile, desk)) : undefined) ?? { icon: null, color: hueOf(desk) }
  );
}

export function chooseDeskLook(profile: string | undefined, desk: string, look: DeskLook) {
  if (!profile) return;
  chosen.set(keyOf(profile, desk), look);
  try {
    const kept = Object.fromEntries(
      [...chosen]
        .slice(-MAX_KEPT)
        .map(([key, one]) => [key, { i: one.icon?.index ?? null, c: one.color }]),
    );
    globalThis.localStorage?.setItem(KEY, JSON.stringify(kept));
  } catch {
    // Kept for this window's life only.
  }
}
