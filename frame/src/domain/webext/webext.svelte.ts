import {
  commands,
  type WebExtensionAccessRequestView,
  type WebExtensionReview,
  type WebExtensionStoreButtonState,
  type WebExtensionView,
} from "$shared/ipc/bindings";
import { readRegistry } from "./registry-list";
import { events } from "$shared/ipc/native-events";
import { IS_MAC, IS_WINDOWS } from "$shared/platform";
import { panel_action_failed } from "$shared/i18n/messages/panel_action_failed.js";
import { settings_save_error } from "$shared/i18n/messages/settings_save_error.js";

let available = $state(false);
let listing = $state(false);
let registryFailed = $state(false);
// Undefined before the first profile projection, null after it is retired.
let listProfile: string | null | undefined;
let profileEpoch = 0;
let installed = $state<WebExtensionView[]>([]);
let pendingReview = $state<WebExtensionReview | null>(null);
let preparing = $state(false);
let confirming = $state(false);
// The extension just added, until it has started.
let settling = $state<string | null>(null);
let confirmationRead = 0;
let retryableStartupRead = 0;
let failure = $state<string | null>(null);
let startUnknown = $state(false);
let refreshTimer: ReturnType<typeof setTimeout> | undefined;
// The Shell answers each list read with the registry as it was when the read
// ran, so a read that settles late can be older than one already applied.
let listRead = 0;
// Extensions ask for access one request at a time; later ones wait.
let accessQueue = $state<WebExtensionAccessRequestView[]>([]);
let answering = $state(false);
let accessFailure = $state<string | null>(null);
// An installed extension whose in-page Remove button was clicked; the browser's
// own remove control asks to confirm.
let removalAsked = $state<string | null>(null);
let removalTimer: ReturnType<typeof setTimeout> | undefined;
// An extension whose Remove… was chosen from its toolbar button; its row on
// the Extensions page asks to confirm.
let removalRequested = $state<string | null>(null);

export const isAvailable = () => available;
// Opening the manager can retry a failed read without enabling store actions.
export const canManage = () => available || ((listing || registryFailed) && (IS_MAC || IS_WINDOWS));
export const isListing = () => listing;
export const listFailed = () => registryFailed;
export const list = () => installed;
export const review = () => pendingReview;
export const isPreparing = () => preparing;
export const isConfirming = () => confirming;
export const isInstalling = () => preparing || confirming || settling !== null;
export const error = () =>
  failure ?? (startUnknown && !pendingReview && !preparing ? settings_save_error() : null);
export const accessRequest = () => accessQueue[0] ?? null;
export const isAnswering = () => answering;
export const accessError = () => accessFailure;
export const named = (id: string) => installed.find((extension) => extension.id === id) ?? null;
export const byInstall = (install: string) =>
  installed.find((extension) => extension.install_id === install) ?? null;
export const isRemovalAsked = (id: string) => removalAsked === id;
export const settleRemovalAsk = () => (removalAsked = null);
export const requestRemoval = (id: string) => (removalRequested = id);
export const isRemovalRequested = (id: string) => removalRequested === id;
export const settleRemovalRequest = () => (removalRequested = null);

// Only a confirmed list from this profile can survive a failed reload.
export async function refreshProfile(profile: string | null): Promise<void> {
  if (listProfile !== profile) {
    listProfile = profile;
    ++profileEpoch;
    ++listRead;
    if (pendingReview && !confirming) discardReview(pendingReview.review_id);
    pendingReview = null;
    clearTimeout(refreshTimer);
    clearTimeout(removalTimer);
    available = false;
    listing = false;
    registryFailed = false;
    installed = [];
    settling = null;
    startUnknown = false;
    failure = null;
    removalAsked = null;
    removalRequested = null;
  }
  if (profile !== null) await refresh();
}

/** What the store's in-page button shows on the listing `extensionId` in
 * `tabId`; native shows it only on that listing in front. */
export function showStoreButton(
  tabId: string,
  extensionId: string,
  label: (state: WebExtensionStoreButtonState) => string,
): void {
  const state: WebExtensionStoreButtonState =
    named(extensionId) !== null ? "remove" : isInstalling() ? "adding" : "add";
  void commands.webExtensionStoreButton(tabId, extensionId, state, label(state));
}

/** A click on the in-page button starts the same review as the address
 * field's, or asks to confirm removal in the browser's own controls. */
export function listenForStoreClicks(): Promise<() => void> {
  return events.webExtensionStoreClicked.listen(({ payload }) => {
    if (named(payload.extension_id) === null) {
      void prepare(payload.tab_id);
      return;
    }
    removalAsked = payload.extension_id;
    clearTimeout(removalTimer);
    removalTimer = setTimeout(() => (removalAsked = null), 3000);
  });
}

export function listenForAccess(): Promise<() => void> {
  return events.webExtensionAccessRequested.listen((event) => {
    accessQueue = [...accessQueue, event.payload];
    if (named(event.payload.extension_id) === null) void refresh();
  });
}

export async function answerAccess(allowed: boolean): Promise<void> {
  const current = accessQueue[0];
  if (current === undefined || answering) return;
  answering = true;
  accessFailure = null;
  try {
    const result = await commands.webExtensionAnswerAccess(current, allowed);
    if (result.status === "ok") accessQueue = accessQueue.slice(1);
    else accessFailure = result.error;
  } catch (error) {
    accessFailure = String(error);
  } finally {
    answering = false;
  }
}

export async function refresh(): Promise<void> {
  // Only the newest read may publish, whole: a slower, older answer must not
  // replace a newer list or restart its follow-up from stale rows.
  if (listProfile === null) return;
  listing = true;
  const read = ++listRead;
  clearTimeout(refreshTimer);
  const result = await readRegistry();
  // Give an incomplete first snapshot after confirmation exactly one more poll.
  if (result.status === "incomplete" && read === confirmationRead) {
    if (read === listRead) followStartup();
    return;
  }
  if (read !== listRead) return;
  listing = false;
  const wrongProfile =
    result.status === "ok" &&
    listProfile !== undefined &&
    result.data.some((row) => row.profile_id !== listProfile);
  registryFailed = result.status !== "ok" || wrongProfile;
  if (result.status === "ok" && !wrongProfile) {
    startUnknown = false;
    available = true;
    installed = result.data;
    if (settling !== null && named(settling)?.state !== "starting") settling = null;
    // A fresh starting row can survive one missed poll. A retained row
    // must not keep scheduling reads while the registry is unavailable.
    if (installed.some((row) => row.state === "starting")) {
      retryableStartupRead = read + 1;
      followStartup();
    }
  } else {
    if (settling !== null) startUnknown = true;
    settling = null;
    if (read === retryableStartupRead) followStartup();
  }
}

type Reviewed =
  { status: "ok"; data: WebExtensionReview | null } | { status: "error"; error: string };

function followStartup() {
  refreshTimer = setTimeout(() => void refresh().catch(() => {}), 600);
}

// Every way of installing ends in the same review; one runs at a time.
async function reviewing(request: () => Promise<Reviewed>): Promise<void> {
  if (preparing) return;
  const epoch = profileEpoch;
  preparing = true;
  failure = null;
  try {
    const result = await request();
    if (epoch !== profileEpoch) {
      if (result.status === "ok" && result.data) discardReview(result.data.review_id);
      return;
    }
    if (result.status === "ok") {
      pendingReview = result.data;
      failure = null;
    } else failure = result.error;
  } catch {
    if (epoch === profileEpoch) failure = panel_action_failed();
  } finally {
    preparing = false;
  }
}

export const prepare = (tabId: string) => reviewing(() => commands.webExtensionPrepare(tabId));
export const chooseFile = (folder: boolean) =>
  reviewing(() => commands.webExtensionChooseFile(folder));
const prepareFile = (path: string) => reviewing(() => commands.webExtensionPrepareFile(path));
export const reviewUpdate = (id: string) => reviewing(() => commands.webExtensionReviewUpdate(id));

export function listenForDrops(accept: () => boolean = () => true): Promise<() => void> {
  return events.webExtensionDropped.listen((event) => {
    if (accept()) void prepareFile(event.payload);
  });
}

export async function confirm(reviewId: string): Promise<void> {
  const current = pendingReview;
  if (current === null || current.review_id !== reviewId || confirming) return;
  const epoch = profileEpoch;
  confirming = true;
  let result;
  try {
    result = await commands.webExtensionConfirm(current.id, current.review_id);
  } catch {
    if (pendingReview?.review_id === current.review_id) {
      // The registry may have changed before we lost the reply. Never replay a confirmation.
      failure = settings_save_error();
      void refresh();
    }
    return;
  } finally {
    confirming = false;
  }
  if (epoch !== profileEpoch) return;
  if (result.status === "ok") {
    if (pendingReview?.review_id === current.review_id) {
      pendingReview = null;
      failure = null;
    }
    settling = current.id;
    confirmationRead = listRead + 1;
    await refresh();
  } else if (pendingReview?.review_id === current.review_id) {
    failure = result.error;
  }
}

export function cancel(reviewId: string): void {
  if (pendingReview?.review_id !== reviewId || confirming) return;
  pendingReview = null;
  failure = null;
  discardReview(reviewId);
}

function discardReview(reviewId: string): void {
  // Dismissal grants nothing. A late cleanup failure must not reopen an old sheet.
  void commands.webExtensionCancel(reviewId).catch(() => {});
}

export async function setEnabled(id: string, enabled: boolean): Promise<void> {
  const result = await commands.webExtensionSetEnabled(id, enabled);
  failure = result.status === "ok" ? null : result.error;
  await refresh();
}

export async function setPinned(id: string, pinned: boolean): Promise<void> {
  installed = installed.map((extension) =>
    extension.id === id ? { ...extension, pinned } : extension,
  );
  const result = await commands.webExtensionSetPinned(id, pinned);
  if (result.status !== "ok") {
    failure = result.error;
    await refresh();
  }
}

export async function setAccess(id: string, mode: string, sites: string[] = []): Promise<void> {
  const result = await commands.webExtensionSetAccess(id, mode, sites);
  failure = result.status === "ok" ? null : result.error;
  await refresh();
}

export async function openOptions(id: string): Promise<void> {
  const result = await commands.webExtensionOpenOptions(id);
  if (result.status !== "ok") failure = result.error;
}

export async function retry(extension: WebExtensionView): Promise<void> {
  const result = await commands.webExtensionRetry(extension.profile_id, extension.install_id);
  failure = result.status === "ok" ? null : result.error;
  await refresh();
}

export async function uninstall(id: string): Promise<void> {
  const result = await commands.webExtensionUninstall(id);
  failure = result.status === "ok" ? null : result.error;
  await refresh();
}
