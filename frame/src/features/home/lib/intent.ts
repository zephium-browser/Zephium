import type { MapNetwork } from "$shared/ipc/bindings";

/** What the person did on Home's canvas, by ids only; the stage acts on it. */
export type HomeIntent =
  | { kind: "row"; search: string; row: string }
  | { kind: "inside"; search: string; row: string }
  | { kind: "fold"; search: string; row: string }
  | { kind: "site"; search: string; place: string }
  | { kind: "social"; search: string; place: string; network: MapNetwork }
  | { kind: "result"; search: string; result: string }
  | { kind: "page"; search: string; page: string }
  | { kind: "retryResults"; search: string }
  | { kind: "results"; search: string }
  | { kind: "pathResults"; search: string }
  | { kind: "address"; entry: string }
  | { kind: "forget"; search: string }
  | { kind: "again"; search: string }
  | { kind: "field" }
  | { kind: "detach"; element: string }
  | { kind: "destination"; search: string; id: string; background?: boolean }
  | { kind: "sub"; search: string; id: string; sub: string; background?: boolean }
  | { kind: "keep"; search: string; id: string }
  | { kind: "ask"; search: string; ids: readonly string[] }
  | { kind: "unfold"; search: string }
  | { kind: "mapCard"; search: string; id: string }
  | { kind: "thread"; thread: string };
