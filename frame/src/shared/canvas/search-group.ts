import type { Snippet } from "svelte";
import type { Rect } from "./lanes";
import type { Point } from "./lines";

export type CanvasSearchGroup = {
  id: string;
  label: string;
  box: Rect;
  head: Rect;
  /**
   * A map, framed as it arrives: born once its destinations are named or it
   * failed. `content` is what is drawn of it, in canvas space, inside the room it keeps.
   */
  map?: { born: boolean; content?: Rect };
  /** Part of the moment in front, or its card on the spine: what the camera frames at rest. */
  focus?: "moment" | "card";
  stops: readonly string[];
  draggable: boolean;
  /** Lines may end on it, so the flow gives it ends to draw them to. */
  ends?: boolean;
  draw: Snippet<[id: string]>;
  place: (x: number, y: number) => Promise<boolean>;
  tidy: () => Promise<boolean>;
};

/** One agent request on the desk, as its folded stack shows it. */
export type DeskRunView = {
  /** The request's card. */
  card: string;
  /** The work it belongs to. */
  work: string;
  /** The desk's element for that work: what goes to another desk with the run. */
  element: string;
  /** When it was asked, in ms since the epoch. */
  at: number;
  request: string;
  /** The answer's line, once there is one. */
  headline: string | null;
  /** One display-size picture of what it found. */
  picture: string | null;
  live: boolean;
};

/** A desk's agent work, as the flow of its runs needs it. */
export type DeskWork = {
  /** What the person's own things and the coding agents' cards take: the open run stands clear of them. */
  boxes: readonly Rect[];
  /** Every agent request on the desk, oldest first. */
  runs: readonly DeskRunView[];
  /** The room the open agent request takes, once it is drawn. */
  open: { card: string; width: number; height: number } | null;
};

/** Which run of the desk stands open and where: the searches lay it, the agents' work follows. */
export type DeskFlow = {
  /** The open run: a search's id, or `agent:` and an agent request's card. */
  open: string | null;
  /** The open agent request's card, when the open run is one. */
  agent: string | null;
  /** Where the open run starts. */
  anchor: Point;
  /** How far the column of stacks reaches left of the anchor; 0 with none. */
  lead: number;
  /** Counted each time a run starts or is opened by hand: the camera goes to it. */
  serial: number;
  /** Every run stands as its stack; nothing is open. */
  overview: boolean;
};
