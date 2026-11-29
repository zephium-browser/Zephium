import type { WorkFailureV1 } from "$shared/ipc/bindings";

export type DeskRefusal =
  "running" | "changed" | "busy" | "gone" | "full" | "invalid" | "corrupt" | "unknown";

export function refusal(error: WorkFailureV1): DeskRefusal {
  switch (error) {
    case "running":
      return "running";
    case "conflict":
    case "review_required":
      return "changed";
    case "not_found":
      return "gone";
    case "capacity":
      return "full";
    case "invalid":
      return "invalid";
    case "corrupt_run":
      return "corrupt";
    case "outcome_unknown":
      return "unknown";
    case "profile_unavailable":
    case "unavailable":
    case "shutdown":
      return "busy";
  }
}
