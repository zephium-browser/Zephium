import type { MapNetwork } from "$shared/ipc/bindings";
import type { AskSelection } from "$domain/desk-agents";

/** What the person did on Home's canvas, by ids only; the stage acts on it. */
export type HomeIntent =
  | { kind: "row"; search: string; row: string }
  | { kind: "inside"; search: string; row: string }
  | { kind: "fold"; search: string; row: string }
  | { kind: "site"; search: string; place: string }
  | { kind: "social"; search: string; place: string; network: MapNetwork }
  | { kind: "result"; search: string; result: string }
  | { kind: "page"; search: string; page: string }
  | { kind: "results"; search: string }
  | { kind: "address"; entry: string }
  | { kind: "forget"; search: string }
  | { kind: "again"; search: string }
  | { kind: "field" }
  | { kind: "visit"; request: string; visit: string }
  | { kind: "reply"; request: string }
  | { kind: "made"; request: string; made: string }
  | { kind: "stop"; request: string }
  | { kind: "answer"; request: string; ask: string; choice: AskSelection }
  | { kind: "review"; request: string; ask: string }
  | { kind: "way"; request: string }
  | { kind: "forgetAgent"; request: string }
  | { kind: "detach"; element: string }
  | { kind: "destination"; search: string; id: string; background?: boolean }
  | { kind: "sub"; search: string; id: string; sub: string; background?: boolean }
  | { kind: "keep"; search: string; id: string }
  | { kind: "ask"; search: string; ids: readonly string[] }
  | { kind: "unfold"; search: string }
  | { kind: "mapCard"; search: string; id: string };
