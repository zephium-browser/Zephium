/**
 * What the sidebar says about updates. The acknowledgements are kept apart
 * from preferences on purpose: resetting settings must not bring a dismissed
 * notice back.
 */
import { commands } from "$shared/ipc/bindings";
import { runtime } from "$domain/runtime";
import { updates } from "$domain/updates";
import * as intro from "./intro.svelte";
import { selectNotices, type NoticeFacts, type Notices } from "./select";

const SEEN = "notice.seen-version";
const SECURITY = "notice.security-dismissed";

let version = $state<string | null>(null);
let seen = $state<string | null>(null);
let securityDismissed = $state<string | null>(null);
/** Only this launch: the notice is about what happened as it started. */
let sessionDismissed = $state(false);
/** Only this launch: a later launch says it again while the data is still there. */
let cleanupDismissed = $state(false);
let releaseHighlights = $state.raw<{ version: string; items: string[] } | null>(null);

/** The running release's highlights, when it arrived as an update. */
export const highlights = (version: string): string[] =>
  releaseHighlights?.version === version ? releaseHighlights.items : [];
let generation = 0;
let started = false;
let acknowledgeOnRead = false;

export const current = (
  state: Pick<NoticeFacts, "intro" | "introPlain"> = { intro: "none", introPlain: false },
): Notices =>
  selectNotices({
    ...state,
    status: updates.status(),
    relaunching: updates.pendingRelaunch(),
    version,
    seen,
    securityDismissed,
    advisories: runtime.status().security_advisories,
    sessionSetAside: runtime.status().session_set_aside && !sessionDismissed,
    cleanupDismissed,
    restart: runtime.status().restart_required ? (runtime.status().restart_reason ?? null) : null,
    restarting: runtime.pendingRelaunch(),
  });

export function dismissSession() {
  sessionDismissed = true;
}

export function dismissCleanup() {
  cleanupDismissed = true;
}

function remember(key: string, value: string) {
  // A write that did not land only means the notice is shown again next launch.
  void commands.settingSet(key, value).catch(() => {});
}

async function read(key: string): Promise<string | null> {
  try {
    return (await commands.settingGet(key)) ?? "";
  } catch {
    return null;
  }
}

/** Reads the running version and what was already acknowledged. */
export async function init(): Promise<void> {
  if (started) return;
  started = true;
  const at = ++generation;
  const [about, storedSeen, storedSecurity, shipped] = await Promise.all([
    commands.aboutInfo().catch(() => null),
    read(SEEN),
    read(SECURITY),
    commands.updateHighlights().catch(() => null),
    intro.init(acknowledgeUpdate),
  ]);
  if (at !== generation || !about) return;
  version = about.version;
  releaseHighlights = shipped;
  securityDismissed = storedSecurity;
  // A first run has nothing to announce; it only marks where it started.
  if (storedSeen === "" || acknowledgeOnRead) {
    seen = about.version;
    remember(SEEN, about.version);
  } else {
    seen = storedSeen;
  }
}

export function dispose() {
  started = false;
  acknowledgeOnRead = false;
  intro.dispose();
  generation += 1;
  version = seen = securityDismissed = null;
  releaseHighlights = null;
}

export function acknowledgeUpdate() {
  if (version === null) {
    acknowledgeOnRead = true;
    return;
  }
  seen = version;
  remember(SEEN, version);
}

export function dismissSecurity() {
  if (version === null) return;
  securityDismissed = version;
  remember(SECURITY, version);
}
