/**
 * The persistent profiles and the one this window browses as. Rust owns the
 * roster, each profile's isolation and its avatar; this mirrors its last
 * projection. A picked photo is staged natively and named here by a token.
 */
import { SvelteMap } from "svelte/reactivity";
import {
  commands,
  type ProfileAvatarInputV1,
  type ProfileEntryView,
  type ProfilesView,
} from "$shared/ipc/bindings";
import { events } from "$shared/ipc/native-events";
import { forgetDrafts } from "$shared/lib/drafts";
import { observe } from "$shared/lib/observe";
import { operations, settle, type Settlement } from "$domain/operations";

let view = $state.raw<ProfilesView | null>(null);
let deletedProfile = $state<string | null>(null);
let users = 0;
let stop: (() => void) | null = null;
let generation = 0;
let liveRevision = 0;
let reads = 0;
let appliedRead = 0;

export const all = (): ProfileEntryView[] => view?.profiles ?? [];
export const lastDeleted = () => deletedProfile;
export const current = (): ProfileEntryView | null =>
  view?.profiles.find((profile) => profile.id === view?.current) ?? null;
export const inPrivate = () => view?.private ?? false;
/** The tabs of the private window while one exists, in front or set aside. */
export const privateTabs = (): number | null => view?.private_tabs ?? null;
/** A private window exists and the window is showing the regular tabs. */
export const privateAside = () => privateTabs() !== null && !inPrivate();
/** The profiles a window could switch to from here. */
export const others = (): ProfileEntryView[] =>
  all().filter((profile) => profile.id !== view?.current);

async function read(started: number) {
  const sequence = ++reads;
  const revision = liveRevision;
  const reply = await observe(
    Promise.resolve().then(() => commands.profilesGet()),
    5000,
  );
  // A native event, or a read issued later, can arrive before this snapshot.
  if (
    started !== generation ||
    sequence < appliedRead ||
    revision !== liveRevision ||
    reply.state !== "received"
  )
    return;
  if (reply.value?.status === "ok" && reply.value.data) {
    appliedRead = sequence;
    view = reply.value.data;
  }
}

/** Listens while anything shows profiles; the first user reads them. */
export async function retain() {
  users += 1;
  if (users > 1) {
    if (!view) await read(generation);
    return;
  }
  const started = ++generation;
  const unlisten = await events.profilesChanged.listen((event) => {
    if (started !== generation) return;
    liveRevision += 1;
    view = event.payload;
  });
  if (started !== generation || users === 0) {
    unlisten();
    return;
  }
  stop = unlisten;
  await read(started);
}

export function release() {
  users = Math.max(0, users - 1);
  if (users > 0) return;
  generation += 1;
  stop?.();
  stop = null;
}

export type AvatarDraft = ProfileAvatarInputV1;

const applied = (result: Settlement) => result.outcome === "applied" || result.outcome === "no_op";

/** With `andSwitch`, the window shows the new profile once it exists. */
export const create = async (name: string, avatar: AvatarDraft, andSwitch = false) => {
  const result = await settle(
    commands.profilesCreate(name, avatar, andSwitch),
    andSwitch ? 8000 : 5000,
  );
  // A deferred result means the requested switch waits for the browser return;
  // the profile itself was inserted and projected before that.
  return applied(result) || result.outcome === "deferred";
};
export const switchTo = async (id: string) => {
  const result = await settle(commands.profilesSwitch(id), 8000);
  // A switch asked for while a browser page shows is queued for that page to
  // return first; native reports the queue as deferred, then switches.
  return applied(result) || result.outcome === "deferred";
};
export const rename = async (id: string, name: string) =>
  applied(await settle(commands.profilesRename(id, name)));
export const setAvatar = async (id: string, avatar: AvatarDraft) =>
  applied(await settle(commands.profilesSetAvatar(id, avatar)));
export type DeletionResult =
  { state: "completed" } | { state: "pending"; operation_id: string } | { state: "failed" };

// Native permits one foreground deletion; leave room for its bounded recovered cohort.
const MAX_PENDING_DELETIONS = 64;
const pendingDeletions = new SvelteMap<string, { profile: string; stop: () => void }>();
const completedDeletions = new SvelteMap<string, string>();

function finishDraftDeletion(operationId: string) {
  const pending = pendingDeletions.get(operationId);
  pendingDeletions.delete(operationId);
  if (pending) {
    completedDeletions.set(operationId, pending.profile);
    while (completedDeletions.size > MAX_PENDING_DELETIONS) {
      const oldest = completedDeletions.keys().next().value;
      if (oldest !== undefined) completedDeletions.delete(oldest);
    }
    pending.stop();
  }
}

function observeDeletion(profile: string, operationId: string) {
  if (pendingDeletions.has(operationId)) return;
  completedDeletions.delete(operationId);
  const pending = { profile, stop: () => {} };
  pendingDeletions.set(operationId, pending);
  const stop = operations.onDisposition(operationId, (disposition) => {
    if (
      disposition.operation_id !== operationId ||
      !pendingDeletions.has(operationId) ||
      disposition.outcome === "deferred"
    )
      return;
    if (disposition.outcome === "applied" || disposition.outcome === "no_op") forgetDrafts(profile);
    if (disposition.outcome === "applied" && disposition.reason === "profile_deletion_completed")
      deletedProfile = profile;
    finishDraftDeletion(operationId);
  });
  // The bounded ledger may already contain completion before subscription.
  if (pendingDeletions.has(operationId)) pending.stop = stop;
  else stop();
}

/** Rechecks the same admitted deletion when its drain or erasure is still pending. */
export const remove = async (id: string, operationId?: string): Promise<DeletionResult> => {
  if (
    operationId &&
    (pendingDeletions.get(operationId)?.profile ?? completedDeletions.get(operationId)) !== id
  ) {
    return { state: "failed" };
  }
  if (!operationId && pendingDeletions.size >= MAX_PENDING_DELETIONS) return { state: "failed" };
  const result: Settlement = operationId
    ? await operations.waitForDisposition(operationId, 5000).then((reply): Settlement =>
        reply.state === "processed"
          ? {
              outcome:
                reply.disposition.outcome === "native_admission_failed"
                  ? "rejected"
                  : reply.disposition.outcome,
              disposition: reply.disposition,
            }
          : { outcome: "failed", reason: "unresolved", operation_id: operationId },
      )
    : await settle(commands.profilesDelete(id), 5000);
  if (applied(result)) {
    if (
      result.outcome === "applied" &&
      result.disposition?.reason === "profile_deletion_completed" &&
      (!operationId || pendingDeletions.has(operationId))
    )
      deletedProfile = id;
    if (operationId) finishDraftDeletion(operationId);
    forgetDrafts(id);
    return { state: "completed" };
  }
  const pendingId =
    result.outcome === "failed"
      ? result.operation_id
      : result.outcome === "deferred"
        ? result.disposition?.operation_id
        : undefined;
  if (pendingId) {
    observeDeletion(id, pendingId);
    return { state: "pending", operation_id: pendingId };
  }
  if (operationId) finishDraftDeletion(operationId);
  return { state: "failed" };
};

export type PhotoPick = { token: string } | "cancelled" | "unsupported" | "unavailable";

/** The native picker; minutes may pass while the person chooses. */
export async function pickPhoto(): Promise<PhotoPick> {
  const reply = await observe(
    Promise.resolve().then(() => commands.profileAvatarPick()),
    10 * 60_000,
  );
  if (reply.state !== "received" || reply.value?.status !== "ok") return "unavailable";
  const pick = reply.value.data;
  return pick.kind === "picked" ? { token: pick.token } : pick.kind;
}
