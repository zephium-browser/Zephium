// Mirrors the desk contract until bindings.ts is regenerated from Rust; then
// these are replaced by the generated types and `commands.deskCall`.
import type {
  WorkEnvironmentId,
  WorkEnvironmentSummary,
  WorkFailureV1,
  WorkRevision,
} from "./bindings";

export type DeskSummaryV1 = WorkEnvironmentSummary & { unreadable: number };

export type DeskIntentV1 =
  | { kind: "list"; after: WorkEnvironmentId | null; limit: number }
  | { kind: "create"; title: string }
  | { kind: "open"; id: WorkEnvironmentId }
  | { kind: "rename"; id: WorkEnvironmentId; revision: WorkRevision; title: string }
  | { kind: "confirm_delete"; id: WorkEnvironmentId }
  | { kind: "delete"; id: WorkEnvironmentId; confirmation: WorkRevision }
  | { kind: "find"; query: string; limit: number }
  | { kind: "held_list"; after: string | null; limit: number }
  | { kind: "held_delete"; key: string; confirmation: WorkRevision }
  | { kind: "held_move"; key: string; confirmation: WorkRevision; space: string }
  | { kind: "open_page"; desk: WorkEnvironmentId; page: string };

export type HeldDeskReasonV1 =
  | "unreadable_identity"
  | "unreadable_body"
  | "unreadable_view"
  | "unreadable_children"
  | "ownership_conflict"
  | "missing_space";

export type HeldDeskV1 = {
  key: string;
  id: WorkEnvironmentId | null;
  space: string | null;
  title: string | null;
  reason: HeldDeskReasonV1;
  confirmation: WorkRevision;
};

export type DeskResponseV1 =
  | {
      kind: "listed";
      desks: DeskSummaryV1[];
      next: WorkEnvironmentId | null;
      selected: WorkEnvironmentId | null;
      held: number;
    }
  | { kind: "selected"; id: WorkEnvironmentId }
  | { kind: "renamed"; id: WorkEnvironmentId; revision: WorkRevision }
  | { kind: "confirmation"; id: WorkEnvironmentId; confirmation: WorkRevision; unreadable: number }
  | { kind: "erased"; files_pending: boolean; held: number }
  | { kind: "found"; desks: DeskSummaryV1[]; held: number }
  | { kind: "held"; desks: HeldDeskV1[]; next: string | null }
  | { kind: "applied" }
  | { kind: "error"; error: WorkFailureV1 };
