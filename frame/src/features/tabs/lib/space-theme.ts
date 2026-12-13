import type { SpaceThemeView } from "$shared/ipc/bindings";
import { reducedMotion } from "$shared/lib/motion";

/** The `ui.theme` and `ui.theme-custom` values a space's own theme stands in for. */
export function spaceThemeValues(
  own: SpaceThemeView | null,
  app: { theme: string; custom: string },
) {
  if (own === null) return app;
  return own.kind === "preset"
    ? { theme: own.id, custom: app.custom }
    : { theme: "custom", custom: own.seeds };
}

let shownSpace: string | null = null;
let shownKey = "";
let revision = 0;

/**
 * Applies the window's customization. Moving to a space that wears another
 * theme crossfades the whole window instead of snapping; a change made in
 * Appearance applies as it always has. Moving between spaces that dress the
 * window the same way applies nothing, so a switch repaints no chrome.
 */
export function applySpaceTheme(space: string | null, key: string, apply: () => void) {
  const moved = space !== shownSpace;
  const changed = key !== shownKey;
  const first = shownSpace === null;
  const crossfade =
    !first &&
    moved &&
    changed &&
    !reducedMotion() &&
    typeof document.startViewTransition === "function";
  shownSpace = space;
  shownKey = key;
  if (!first && moved && !changed) return;
  const request = ++revision;
  if (!crossfade) return apply();

  let transition: ViewTransition;
  try {
    transition = document.startViewTransition(() => {
      // Appearance can change while the browser captures the old window.
      if (request === revision) apply();
    });
  } catch {
    return apply();
  }
  // Skipping the animation rejects ready but still runs the update.
  void transition.ready.catch(() => undefined);
}
