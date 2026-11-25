/** The field's two kinds of request. */
export type FieldMode = "search" | "agent";

/**
 * What the desk tells its field: whether it asks the agent and whether an
 * agent is offered at all. The field says when its dock opens into the strip.
 */
export type FieldAsk = {
  readonly agent: boolean;
  readonly offered: boolean;
  set: (mode: FieldMode) => void;
  enter: () => void;
  open: (on: boolean) => void;
};
