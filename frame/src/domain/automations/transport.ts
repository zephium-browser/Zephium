import { commands } from "$shared/ipc/bindings";
import type {
  AutomationCall,
  AutomationRefusal,
  AutomationReply_Serialize as AutomationReply,
} from "$shared/ipc/bindings";
import { observe } from "$shared/lib/observe";

export type { AutomationReply };

const READ_DEADLINE_MS = 9000;
const WRITE_DEADLINE_MS = 30_000;
const KINDS = new Set(["list", "saved", "runs", "run", "result", "deleted", "error"]);
const REFUSALS = new Set<AutomationRefusal>([
  "invalid",
  "private",
  "not_found",
  "conflict",
  "capacity",
  "unavailable",
  "outcome_unknown",
  "disabled",
  "cloud_unavailable",
  "trigger_unavailable",
  "grant_required",
  "approval_required",
  "executor_unavailable",
  "model_refused",
  "time_limit",
  "denied",
  "read_refused",
  "robots_denied",
  "selector_missing",
  "interrupted",
]);

const isRefusal = (value: unknown): value is AutomationRefusal =>
  typeof value === "string" && REFUSALS.has(value as AutomationRefusal);

const writes = (call: AutomationCall) =>
  call.kind === "create" ||
  call.kind === "update" ||
  call.kind === "set_enabled" ||
  call.kind === "delete" ||
  call.kind === "run_now";

/** One profile- and area-checked call. A reply never seen is `outcome_unknown` for a write,
 *  `unavailable` for a read; a reply of no known kind is `unavailable`. */
export async function automationCall(
  profile: string,
  area: string,
  call: AutomationCall,
): Promise<AutomationReply> {
  const write = writes(call);
  const result = await observe(
    Promise.resolve().then(() => commands.automationCall(profile, area, call)),
    write ? WRITE_DEADLINE_MS : READ_DEADLINE_MS,
  );
  if (result.state !== "received")
    return { kind: "error", error: write ? "outcome_unknown" : "unavailable" };
  const reply = result.value as unknown;
  if (typeof reply !== "object" || reply === null || !KINDS.has((reply as AutomationReply).kind))
    return { kind: "error", error: "unavailable" };
  const typed = reply as AutomationReply;
  if (typed.kind === "error" && !isRefusal(typed.error))
    return { kind: "error", error: "unavailable" };
  return typed;
}
