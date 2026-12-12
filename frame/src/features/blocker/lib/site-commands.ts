import { blocker, blockerSites, hiding } from "$domain/blocker";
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
