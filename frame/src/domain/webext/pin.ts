import { commands } from "$shared/ipc/bindings";
import { observe } from "$shared/lib/observe";

export async function writePin(id: string, pinned: boolean, readLate: () => Promise<void>) {
  try {
    const request = commands.webExtensionSetPinned(id, pinned);
    const reply = await observe(request, 5_000);
    if (reply.state === "timeout") {
      // The write can still land after the first readback. Read the current
      // value then, since a newer click may already have changed it again.
      void request.then(readLate, readLate).catch(() => {});
    }
    return reply.state === "received" ? reply.value : null;
  } catch {
    return null;
  }
}
