import { commands, type WebExtensionView } from "$shared/ipc/bindings";
import { observe } from "$shared/lib/observe";

// The store button and pending changes both depend on a complete list.
// Publishing only the readable rows would make an installation disappear.
function usable(row: WebExtensionView) {
  return (
    row != null &&
    typeof row.id === "string" &&
    typeof row.install_id === "string" &&
    typeof row.profile_id === "string" &&
    typeof row.enabled === "boolean" &&
    typeof row.pinned === "boolean" &&
    typeof row.state === "string"
  );
}

export async function readRegistry() {
  try {
    const read = await observe(commands.webExtensionList(), 10_000);
    const result = read.state === "received" ? read.value : null;
    if (result?.status === "ok") {
      if (Array.isArray(result.data) && result.data.every(usable)) return result;
      return { status: "incomplete" } as const;
    }
  } catch {
    // The bridge can fail before returning a promise.
  }
  return { status: "unavailable" } as const;
}
