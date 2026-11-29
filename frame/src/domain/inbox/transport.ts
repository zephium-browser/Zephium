import { commands } from "$shared/ipc/bindings";
import type {
  InboxCallV1 as InboxCall,
  InboxErrorV1 as InboxError,
  InboxId,
  InboxOutcomeV1 as InboxOutcome,
  InboxReplyV1_Serialize as InboxReply,
} from "$shared/ipc/bindings";
import { observe } from "$shared/lib/observe";

export type { InboxError, InboxOutcome, InboxReply };

const READ_DEADLINE_MS = 9000;
/** An answer may wait on an agent or a page; it is observed longer than a read. */
const WRITE_DEADLINE_MS = 30_000;
const KINDS = new Set(["page", "counts", "answered", "preview", "batch", "error"]);

const writes = (call: InboxCall) =>
  call.kind === "answer" || call.kind === "apply_batch" || call.kind === "dismiss";

/** What an unseen reply means: a read simply failed, a write may still have landed. */
export type Unseen = { kind: "unseen"; write: boolean };

/** One profile-checked Inbox call. A reply of no known kind is malformed and reads as
 *  `unavailable`; one never seen is `unseen`, which a write must not treat as refused. */
export async function inboxCall(
  profile: string,
  call: InboxCall,
  signal?: AbortSignal,
): Promise<InboxReply | Unseen> {
  const result = await observe(
    Promise.resolve().then(() => commands.inboxCall(profile, call)),
    writes(call) ? WRITE_DEADLINE_MS : READ_DEADLINE_MS,
    signal,
  );
  if (result.state !== "received") return { kind: "unseen", write: writes(call) };
  const reply = result.value;
  if (typeof reply !== "object" || reply === null || !KINDS.has(reply.kind))
    return { kind: "error", error: { kind: "unavailable" } };
  return reply;
}

/** One key per item, whichever source holds it. */
export const itemKey = (id: InboxId): string =>
  "durable" in id ? `durable:${id.durable}` : "live" in id ? `live:${id.live}` : `task:${id.task}`;

export const validId = (id: unknown): id is InboxId => {
  if (typeof id !== "object" || id === null) return false;
  const keys = Object.keys(id);
  return (
    keys.length === 1 &&
    ["durable", "live", "task"].includes(keys[0]!) &&
    typeof (id as Record<string, unknown>)[keys[0]!] === "string"
  );
};

export const validOutcome = (outcome: unknown): outcome is InboxOutcome =>
  typeof outcome === "object" &&
  outcome !== null &&
  ((outcome as InboxOutcome).kind === "applied" ||
    ((outcome as InboxOutcome).kind === "deferred" &&
      typeof (outcome as { operation?: unknown }).operation === "string") ||
    ((outcome as InboxOutcome).kind === "error" &&
      typeof (outcome as { error?: unknown }).error === "object"));
