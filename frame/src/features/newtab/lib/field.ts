/** The field's two kinds of request. */
export type FieldMode = "search" | "agent";

/**
 * What the desk tells its field: whether it asks the agent and whether an
 * agent is offered at all. The field says when its dock opens into the strip.
 */
export type FieldAsk = {
  readonly agent: boolean;
  readonly offered: boolean;
  /** Why no agent is offered here, said when the person asks for one. */
  readonly refusal: string | null;
  set: (mode: FieldMode) => void;
  enter: () => void;
  open: (on: boolean) => void;
  /** ArrowDown with no suggestions: true where the desk took the keyboard itself. */
  leave: () => boolean;
};

/** The notch's width on a desk this wide: 560, less where the desk is narrow. */
export const fieldWidth = (desk: number) => Math.max(0, Math.min(560, desk - 160));
