import { commands } from "$shared/ipc/bindings";
import type { ResourceCall_Deserialize } from "$shared/ipc/bindings";
import type { ResourceCall, ResourceReply, ResourceResponse } from "$shared/ipc/resource-wire";
import { observe } from "$shared/lib/observe";

const RESPONSE_DEADLINE_MS = 9000;

/** One profile-checked resource call.
 *
 *  An unobserved outcome is reported as `outcome_unknown` rather than as a
 *  failure: aborting the observation never cancels a write native may already
 *  have applied, and a caller that treats the two alike will duplicate it.
 *  A reply without a kind is malformed and reads as `unavailable`.
 */
export async function resourceCall(
  profile: string,
  call: ResourceCall,
  signal?: AbortSignal,
): Promise<ResourceResponse> {
  const result = await observe(
    // The generated shapes are wrapped where the wire is not; see resource-wire.ts.
    Promise.resolve().then(
      () =>
        commands.resourceCall(
          profile,
          call as unknown as ResourceCall_Deserialize,
        ) as unknown as Promise<ResourceReply>,
    ),
    RESPONSE_DEADLINE_MS,
    signal,
  );
  if (result.state !== "received") return { kind: "error", error: "outcome_unknown" };
  const reply = result.value;
  const response = reply?.response;
  if (!response || typeof response !== "object" || typeof response.kind !== "string")
    return { kind: "error", error: "unavailable" };
  if (reply.profile !== profile && response.kind !== "error")
    return { kind: "error", error: "unavailable" };
  return response;
}
