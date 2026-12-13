import { SvelteSet } from "svelte/reactivity";
import { writeRegistry, type WriteFailure } from "./registry-write";
import {
  commands,
  type WebExtensionAccessRequestView,
  type WebExtensionReview,
  type WebExtensionStoreButtonState,
  type WebExtensionView,
} from "$shared/ipc/bindings";
import { events } from "$shared/ipc/native-events";

let available = $state<boolean | null>(null);
let installed = $state<WebExtensionView[]>([]);
let pendingReview = $state<WebExtensionReview | null>(null);
let preparing = $state(false);
let confirming = $state(false);
// The extension just added, until it has started.
let settling = $state<string | null>(null);
let failure = $state<string | null>(null);
let refreshTimer: ReturnType<typeof setTimeout> | undefined;
// The Shell answers each list read with the registry as it was when the read
// ran, so a read that settles late can be older than one already applied.
let listRead = 0;
let publishedList = 0;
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

export const isAvailable = () => available === true;
export const list = () => installed;
export const review = () => pendingReview;
export const isPreparing = () => preparing;
export const isConfirming = () => confirming;
export const isInstalling = () => preparing || confirming || settling !== null;
export const error = () => failure;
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

const awaitingList = new SvelteSet<() => void>();

export async function refresh(): Promise<void> {
  const request = readExtensions();
  const read = listRead;
  try {
    await request;
  } finally {
    if (read === listRead) {
      // A missed or malformed startup poll leaves the last valid rows in place.
      if (publishedList !== read) followStartup();
      for (const finish of awaitingList) finish();
    }
  }
}

function followStartup() {
  clearTimeout(refreshTimer);
  if (settling !== null || installed.some((row) => row.state === "starting")) {
    refreshTimer = setTimeout(() => void refresh().catch(() => {}), 600);
  }
}

async function readExtensions() {
  // Only the newest read may publish, whole: a slower, older answer must not
  // replace a newer list or restart its follow-up from stale rows.
  const read = ++listRead;
  const result = await commands.webExtensionList();
  if (read !== listRead) return;
  if (result.status === "ok") {
    available = true;
    // An unusable list cannot confirm an in-flight write.
    if (
      !Array.isArray(result.data) ||
      result.data.some(
        (row) =>
          !row ||
          typeof row.id !== "string" ||
          typeof row.install_id !== "string" ||
          typeof row.profile_id !== "string" ||
          typeof row.enabled !== "boolean" ||
          typeof row.pinned !== "boolean" ||
          typeof row.state !== "string",
      )
    )
      return;
    installed = result.data;
    publishedList = read;
    if (settling !== null && named(settling)?.state !== "starting") settling = null;
    // Extensions start in the background after a change; follow them until
    // every one has settled.
    followStartup();
  } else {
    settling = null;
    if (available === null) available = false;
  }
}

type Reviewed =
  { status: "ok"; data: WebExtensionReview | null } | { status: "error"; error: string };

// Every way of installing ends in the same review; one runs at a time.
async function reviewing(request: () => Promise<Reviewed>): Promise<void> {
  if (preparing) return;
  preparing = true;
  failure = null;
  const result = await request();
  preparing = false;
  if (result.status === "ok") {
    pendingReview = result.data;
    failure = null;
  } else failure = result.error;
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
  confirming = true;
  const result = await commands.webExtensionConfirm(current.id, current.review_id);
  confirming = false;
  if (result.status === "ok") {
    if (pendingReview?.review_id === current.review_id) {
      pendingReview = null;
      failure = null;
    }
    settling = current.id;
    await refresh();
  } else if (pendingReview?.review_id === current.review_id) {
    failure = result.error;
  }
}

export function cancel(reviewId: string): void {
  if (pendingReview?.review_id !== reviewId || confirming) return;
  pendingReview = null;
  failure = null;
  void commands.webExtensionCancel(reviewId);
}

// A startup poll can overtake our read. Wait for the current list even if
// the older request never returns. A timeout does not retry the write.
function readAfterWrite(): Promise<void> {
  return new Promise((resolve) => {
    const finish = () => {
      clearTimeout(timer);
      awaitingList.delete(finish);
      resolve();
    };
    const timer = setTimeout(finish, 5_000);
    awaitingList.add(finish);
    void refresh().catch(() => {});
  });
}

const installation = (row: WebExtensionView) => `${row.profile_id}/${row.install_id}`;
function current(row: WebExtensionView) {
  const item = named(row.id);
  return item && installation(item) === installation(row) ? item : null;
}

function write(
  row: WebExtensionView,
  issue: () => ReturnType<typeof commands.webExtensionSetEnabled>,
) {
  return writeRegistry(issue, async () => {
    if (current(row)) await refresh();
  });
}

const changing = new SvelteSet<string>();
let retrying = $state(false);
export const isChanging = (row: WebExtensionView) => changing.has(installation(row));
export const isRetrying = () => retrying;

export function setEnabled(row: WebExtensionView, enabled: boolean) {
  return changeState(row, enabled);
}

export function retry(row: WebExtensionView) {
  return changeState(row, "retry");
}

async function changeState(
  row: WebExtensionView,
  target: boolean | "retry",
): Promise<WriteFailure | null> {
  const item = current(row);
  if (!item || isChanging(row)) return null;
  if (target === "retry") {
    // Native can only prepare one retry at a time, across installations.
    if (retrying || item.state !== "failed") return null;
    retrying = true;
  } else if (item.enabled === target || item.enabled !== row.enabled) return null;

  const key = installation(row);
  changing.add(key);
  try {
    const problem = await write(row, () =>
      target === "retry"
        ? commands.webExtensionRetry(row.profile_id, row.install_id)
        : commands.webExtensionSetEnabled(row.id, target),
    );
    if (!current(row)) return null;
    // The registry supplies the new runtime state, including startup errors.
    const before = publishedList;
    await readAfterWrite();
    const updated = current(row);
    if (!updated) return null;
    if (problem?.kind === "refused") return problem;
    if (publishedList === before) return { kind: "unconfirmed" };
    if (target === "retry")
      return updated.state === "running" || updated.state === "starting" ? null : problem;
    return updated.enabled === target ? null : { kind: "unconfirmed" };
  } finally {
    changing.delete(key);
    if (target === "retry") retrying = false;
  }
}

const pinning = new SvelteSet<string>();
export const isPinning = (row: WebExtensionView) => pinning.has(installation(row));

export async function setPinned(id: string, pinned: boolean): Promise<WriteFailure | null> {
  const row = named(id);
  if (!row || row.pinned === pinned || isPinning(row)) return null;
  const key = installation(row);
  pinning.add(key);
  try {
    const problem = await write(row, () => commands.webExtensionSetPinned(id, pinned));
    if (!current(row)) return null;
    if (problem?.kind === "refused") return problem;
    if (!problem) {
      // Native returns success only after saving the registry.
      installed = installed.map((item) => (item.id === id ? { ...item, pinned } : item));
      if (publishedList === listRead) return null;
    }
    // A reply was lost or an older list is still in flight. Read after the
    // write so a stale snapshot cannot move the button back.
    await readAfterWrite();
    const item = current(row);
    return item && item.pinned !== pinned ? { kind: "unconfirmed" } : null;
  } finally {
    pinning.delete(key);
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

export async function uninstall(id: string): Promise<void> {
  const result = await commands.webExtensionUninstall(id);
  failure = result.status === "ok" ? null : result.error;
  await refresh();
}
