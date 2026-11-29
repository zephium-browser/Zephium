import { commands } from "$shared/ipc/bindings";
import { settle } from "$domain/operations";

/** Moves a page to a desk, or loose with null; the projection says where it went. */
export async function moveToDesk(tab: string, desk: string | null): Promise<boolean> {
  const { outcome } = await settle(commands.tabSetDesk(tab, desk));
  return outcome === "applied" || outcome === "no_op" || outcome === "deferred";
}
