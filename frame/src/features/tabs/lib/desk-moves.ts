import { commands, type OperationAdmission } from "$shared/ipc/bindings";
import { settle } from "$domain/operations";

type SetDesk = (tab: string, desk: string | null) => Promise<OperationAdmission>;

// Native `tab_set_desk`. Until the bindings carry it a page stays where it is.
const native = () =>
  "tabSetDesk" in commands ? (commands as { tabSetDesk?: SetDesk }).tabSetDesk : undefined;

/** Moves a page to a desk, or loose with null; the projection says where it went. */
export async function moveToDesk(tab: string, desk: string | null): Promise<boolean> {
  const call = native();
  if (!call) return false;
  const { outcome } = await settle(call(tab, desk));
  return outcome === "applied" || outcome === "no_op" || outcome === "deferred";
}
