import { commands } from "$shared/ipc/bindings";
import type {
  AreaCallV1 as AreaCall,
  AreaErrorV1 as AreaError,
  AreaReplyV1_Serialize as AreaReply,
} from "$shared/ipc/bindings";
import { observe } from "$shared/lib/observe";

export type { AreaError, AreaReply };

const READ_DEADLINE_MS = 9000;
/** Picking a folder waits on the person in a native dialog. */
const PICK_DEADLINE_MS = 10 * 60_000;
const KINDS = new Set(["areas", "area", "applied", "folder", "error"]);

/** A reply never seen. For an update the write may still have landed. */
export type Unseen = { kind: "unseen" };

export async function areaCall(
  profile: string,
  call: AreaCall,
  signal?: AbortSignal,
): Promise<AreaReply | Unseen> {
  const result = await observe(
    Promise.resolve().then(() => commands.areaCall(profile, call)),
    call.kind === "pick_folder" ? PICK_DEADLINE_MS : READ_DEADLINE_MS,
    signal,
  );
  if (result.state !== "received") return { kind: "unseen" };
  const reply = result.value;
  if (typeof reply !== "object" || reply === null || !KINDS.has(reply.kind))
    return { kind: "error", error: "unavailable" };
  return reply;
}
