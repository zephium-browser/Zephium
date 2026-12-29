import { blocker, blockerSites, hiding } from "$domain/blocker";
import { show } from "$session/notice.svelte";
import * as m from "$shared/i18n/messages";
import { expandBriefly } from "$session/sidebar-mode.svelte";

export async function toggleSiteProtection(): Promise<void> {
  const status = blocker.status();
  if (status.applied_enabled !== true) {
    await blocker.setEnabled(true);
    return;
  }
  const site = status.site;
  if (!site?.ready || site.busy) return;
  await blockerSites.setProtected(site.paused);
}

// One hiding episode at a time. The column's expansion belongs to the
// episode, not to one start: starting again would release it and close the
// bar the episode is shown in.
let hold: (() => void) | null = null;

export function finishOnLeave(): () => void {
  const episode = hiding.episode();
  return () => {
    if (episode === hiding.episode() && hiding.isActive()) hiding.finish();
  };
}

export async function loadForHiding<T>(load: () => Promise<{ default: T }>): Promise<T | null> {
  const episode = hiding.episode();
  try {
    const component = (await load()).default;
    return episode === hiding.episode() && hiding.isActive() ? component : null;
  } catch {
    // A previous load must not close a picker started after it.
    if (episode === hiding.episode() && hiding.isActive()) {
      hiding.finish();
      show(m.panel_load_failed());
    }
    return null;
  }
}

// The rail has no room for the hiding bar, so the column opens for the
// session and folds back when it ends.
export async function hideElements(): Promise<void> {
  const context = blocker.status().site?.context;
  if (!context || hold !== null || hiding.isActive()) return;
  const restore = expandBriefly();
  hold = restore;
  const release = () => {
    if (hold !== restore) return;
    hold = null;
    restore();
  };
  const started = await hiding.start(context, release).catch(() => false);
  if (!started) release();
}
