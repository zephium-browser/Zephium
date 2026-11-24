import type { IconRef, SearchEngine, WorkArtifactDataV1_Deserialize } from "$shared/ipc/bindings";

/*
 * Stand-ins for the generated bindings of the desk agent commands (w3-design
 * W3-2), to be replaced by them. Nothing here is sent back except ids, and
 * everything a page or a model wrote is untrusted text: shown, never acted on.
 */

/** A picture of a page, served by native to this frame alone; a cache, never data. */
export type AgentPicture = string;

/**
 * How a request stands. `waiting` is waiting for the person; `interrupted`
 * stopped when Zephium closed; `unknown` means an outward step may or may not
 * have happened, and is never retried.
 */
export type AgentState =
  "starting" | "working" | "waiting" | "done" | "stopped" | "failed" | "interrupted" | "unknown";

type PartState = "working" | "waiting" | "done" | "failed" | "stopped";

/** Why a request ended short, and the one way on that native offers. */
type AgentEnd =
  | { kind: "stopped" }
  | { kind: "budget" }
  | { kind: "provider"; fix: "settings" | "later" }
  | { kind: "closed" }
  | { kind: "unknown"; site: string }
  | { kind: "failed" };

/** A page or a search the agent went through, in the order it went. */
export type AgentVisit = {
  id: string;
  kind: "page" | "search";
  /** The page's title, or the words searched for. */
  title: string;
  host: string;
  engine: SearchEngine | null;
  icon: IconRef | null;
  picture: AgentPicture | null;
  /** The agent has it now; read; or it could not be opened or read. */
  state: "live" | "read" | "failed" | "signin";
  /** The tab it is, when it belongs to the desk as a page. */
  tab: string | null;
};

/** Something a part found, said in a few words, on the page it came from. */
export type AgentFound = { id: string; text: string; visit: string | null };

export type AgentPart = {
  id: string;
  title: string;
  state: PartState;
  /** What it does now, in Rust's words: "Reading fezibo.com". */
  now: string | null;
  visits: readonly AgentVisit[];
  found: readonly AgentFound[];
};

/** A made thing's kind, in the desk's words. */
export type MadeKind =
  "document" | "table" | "chart" | "checklist" | "plan" | "code" | "picks" | "media";

export type AgentMade = {
  id: string;
  kind: MadeKind;
  title: string;
  data: WorkArtifactDataV1_Deserialize;
};

export type AgentReply = { headline: string; text: string };

export type AskChoice = "allow" | "deny" | "allow_site";

/** The one thing the agent asks before an irreversible or outward step. */
export type AgentAsk = {
  id: string;
  /** What it would do, in Rust's words: "Add Flexispot E7 to the cart on amazon.com". */
  headline: string;
  /** The exact words it would send, when it would send words. */
  exact: string | null;
  facts: readonly { label: string; value: string }[];
  host: string;
  picture: AgentPicture | null;
  choices: readonly AskChoice[];
  state: "waiting" | "allowed" | "denied" | "expired";
  /** Which of the asks waiting it is, and how many wait. */
  at: number;
  of: number;
};

/** One step of the trail, shown only as detail on a selected node. */
type AgentStep = { id: string; text: string; part: string | null };

export type AgentDetail = {
  steps: readonly AgentStep[];
  sources: readonly { title: string; host: string }[];
  model: string | null;
  /** Seconds it worked, and what it cost in the provider's words. */
  seconds: number;
  cost: string | null;
};

export type AgentRequest = {
  id: string;
  text: string;
  /** When it was asked, epoch milliseconds. */
  at: number;
  state: AgentState;
  now: string | null;
  end: AgentEnd | null;
  parts: readonly AgentPart[];
  reply: AgentReply | null;
  made: readonly AgentMade[];
  ask: AgentAsk | null;
  detail: AgentDetail;
};

/** A desk of this Space with an agent working or waiting on it. */
export type AgentElsewhere = { desk: string; name: string; working: number; waiting: number };

export type AgentSnapshot = {
  desk: string | null;
  requests: readonly AgentRequest[];
  elsewhere: readonly AgentElsewhere[];
  /** Requests working in this app now, every desk and Space counted. */
  running: number;
};

/** Why a request was not taken; the words stay in the field. */
export type AskRefusal = "running" | "full" | "model" | "busy" | "unknown";

export type AgentIntent =
  | { kind: "ask"; desk: string; text: string }
  | { kind: "stop"; desk: string; request: string }
  | { kind: "answer"; desk: string; request: string; ask: string; choice: AskChoice }
  | { kind: "again"; desk: string; request: string }
  | { kind: "keep_going"; desk: string; request: string }
  | { kind: "open_visit"; desk: string; request: string; visit: string }
  | { kind: "forget"; desk: string; request: string };

export type AgentAnswer =
  | { kind: "admitted"; request: string }
  | { kind: "applied" }
  | { kind: "refused"; refusal: AskRefusal };

/**
 * What native gives the desk's agent: the desk's requests as they stand, a
 * word whenever they change, and intent by ids.
 */
export type AgentPort = {
  read(scope: string, desk: string): Promise<AgentSnapshot>;
  watch(changed: () => void): () => void;
  call(intent: AgentIntent): Promise<AgentAnswer>;
};
