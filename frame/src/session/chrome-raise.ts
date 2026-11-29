import { commands, type ChromePurpose } from "$shared/ipc/bindings";

/** Stacks the chrome over the page for `rect`, or lets it back beneath with `null`. */
export async function raiseChrome(rect: DOMRect | null, purpose: ChromePurpose) {
  const area = rect && {
    x: Math.max(0, Math.round(rect.x)),
    y: Math.max(0, Math.round(rect.y)),
    width: Math.max(1, Math.round(rect.width)),
    height: Math.max(1, Math.round(rect.height)),
  };
  try {
    return await commands.chromeRaise(area, purpose);
  } catch {
    return false;
  }
}

/** The event native sends when the Windows input shield takes a press beside a raised surface. */
export const OUTSIDE_POINTER_DOWN = "zephium:chrome-outside-pointer-down";
