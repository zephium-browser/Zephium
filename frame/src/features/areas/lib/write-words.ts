import * as m from "$shared/i18n/messages";
import type { AreaErrorV1 as AreaError } from "$shared/ipc/bindings";
import type { WriteState } from "./area-writes.svelte";

/** What a section says about its latest write, or nothing once it is quietly kept. */
export function writeWords(
  state: WriteState | null,
): { text: string; tone: "quiet" | "problem" } | null {
  if (!state) return null;
  switch (state.kind) {
    case "saving":
      return { text: m.area_saving(), tone: "quiet" };
    case "applied":
      return null;
    case "conflict":
      return { text: m.area_changed_elsewhere(), tone: "problem" };
    case "unknown":
      return { text: m.area_unconfirmed(), tone: "problem" };
    case "refused":
      return { text: refusalWords(state.error), tone: "problem" };
  }
}

export function refusalWords(error: AreaError): string {
  if (error === "invalid") return m.area_save_invalid();
  if (error === "capacity") return m.area_save_capacity();
  if (error === "private") return m.area_private();
  return m.area_save_refused();
}
