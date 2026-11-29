import { commands, type PanelRect } from "$shared/ipc/bindings";

/** What the chrome is raised over a page for. */
export type ChromePurpose = "tool_panel" | "sheet";

type Raise = (rect: PanelRect | null, purpose: ChromePurpose) => Promise<boolean>;

/**
 * Stacks the chrome over the page for `rect`, or lets it back beneath with
 * `null`. Native's `chrome_raise` is read at call time: until its generated
 * binding exists the raise is refused here, and surfaces float over what the
 * chrome itself draws (a desk, the new tab) only.
 */
export async function raiseChrome(rect: DOMRect | null, purpose: ChromePurpose) {
  let raise: Raise | undefined;
  try {
    raise = (commands as unknown as { chromeRaise?: Raise }).chromeRaise;
  } catch {
    return false;
  }
  if (typeof raise !== "function") return false;
  const area = rect && {
    x: Math.max(0, Math.round(rect.x)),
    y: Math.max(0, Math.round(rect.y)),
    width: Math.max(1, Math.round(rect.width)),
    height: Math.max(1, Math.round(rect.height)),
  };
  try {
    return await raise(area, purpose);
  } catch {
    return false;
  }
}

/** The event native sends when the Windows input shield takes a press beside a raised surface. */
export const OUTSIDE_POINTER_DOWN = "zephium:chrome-outside-pointer-down";
