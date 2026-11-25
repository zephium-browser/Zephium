/** The field's two kinds of request. */
export type FieldMode = "search" | "agent";

/** What the desk tells its field: whether it asks the agent, and the way back to searching. */
export type FieldAsk = { agent: boolean; back: () => void; enter: () => void };
