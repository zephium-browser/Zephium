import type { commands } from "$shared/ipc/bindings";
import { observe } from "$shared/lib/observe";

export type WriteFailure = { kind: "refused"; message: string } | { kind: "unconfirmed" };

export async function writeRegistry(
  issue: () => ReturnType<typeof commands.webExtensionSetEnabled>,
  readLate: () => Promise<void>,
): Promise<WriteFailure | null> {
  try {
    const request = issue();
    const reply = await observe(request, 5_000);
    if (reply.state === "timeout") {
      // The write can still land after the first readback. A newer click may
      // already have changed the value again, so read it instead of replaying.
      void request.then(readLate, readLate).catch(() => {});
    }
    if (reply.state === "received") {
      const result = reply.value;
      if (result?.status === "ok" && result.data === null) return null;
      if (result?.status === "error" && typeof result.error === "string" && result.error.trim()) {
        return { kind: "refused", message: result.error };
      }
    }
  } catch {
    // A missing reply tells us nothing about the saved value.
  }
  return { kind: "unconfirmed" };
}
