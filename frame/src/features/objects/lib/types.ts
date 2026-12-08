import type { WorkArtifactDataV1_Deserialize } from "$shared/ipc/bindings";
import type {
  ArtifactContent,
  DocumentNodeView,
  EvidenceReference,
} from "$shared/ui/data/Artifact";
import type { ChartSpec } from "$shared/ui/data/Chart";

type Diagram = Extract<ArtifactContent, { kind: "diagram" }>;

// One view type per made thing; every renderer takes one of these. Plain display values:
// no wire types, pictures already resolved to an address the frame may load.

/** An admitted picture: an address the frame may load, and its natural size when known. */
export type PictureView = { src: string; width?: number; height?: number };
/** A picture or a mark stands for a thing; with neither, the layout goes without. */
type Likeness = {
  /** The thing's own image: a home's photo, a product shot, a video's poster. */
  picture?: PictureView;
  /** A bare host whose known logo stands for it: `airbnb.com`, `lot.com`. */
  logo?: string;
};

export type ObjectBase = {
  /** The canvas element that holds it: choose, ask and open act on it. */
  id: string;
  /** What the object is called where it has a place for a name. */
  title?: string;
  /** Pending while its part still works; the renderer draws its quiet placeholder. */
  state?: "pending" | "ready";
  /** It revises an earlier object: "Updated · 14:20" opens its history. */
  updated?: string;
  addedSections?: readonly string[];
  /** Sources its facts name by key, drawn as favicon chips on hover. */
  sources?: Readonly<Record<string, EvidenceReference>>;
};

type FigureView = { label: string; value: string; note?: string };
/** What a partial answer could not do, and the one next step it offers. */
export type EndingView = {
  /** One plain sentence: what is missing and why. */
  said?: string;
  /** The sentence stands for the closing lines (an older run's); otherwise it follows them. */
  replace?: boolean;
  /** The site that kept the run from finishing, by its own name. */
  site?: string;
  /** Open the site for the person: plain navigation, no access granted. */
  offer?: { label: string; url: string; host?: string };
  /** Carry on there with the person's signed-in session, for this task only. */
  session?: { label: string };
};
export type ReplyView = ObjectBase & {
  kind: "reply";
  /** A run that stopped short: what is missing, why, and the way on. */
  ending?: EndingView;
  headline: string;
  /** ≤ 480 chars; inline **bold** and `code` only. */
  text: string;
  figures: readonly FigureView[];
  points: readonly string[];
  /** A legacy answer's remaining blocks, read in the opened view. */
  more?: readonly DocumentNodeView[];
};

type PicksFacet =
  | "stay"
  | "flight"
  | "product"
  | "place"
  | "restaurant"
  | "job"
  | "course"
  | "video"
  | "repo"
  | "service"
  | "company"
  | "person"
  | "event"
  | "article"
  | "other";
type FactKind = "text" | "yes" | "no" | "partial" | "rating";
type PickFact = { label: string; value: string; kind: FactKind; sources?: string[] };
/** A price as shown, and what it was before a discount, when the source says. */
type PriceView = { display: string; amount?: number; currency?: string; was?: string };
type RouteView = {
  from: string;
  to: string;
  /** Clock times as the source wrote them: "07:40". */
  depart?: string;
  arrive?: string;
  duration?: string;
  stops: number;
  /** Where it stops, when known: "FRA". */
  via?: readonly string[];
  carrier?: string;
  carrierHost?: string;
};
export type PickView = Likeness & {
  /** Its canvas element, when it stands as one: choose and ask act on it. */
  element?: string;
  /** The run's stable id for this thing, the same in every object that names it. */
  candidate?: string;
  name: string;
  subtitle?: string;
  url?: string;
  price?: PriceView;
  facts: readonly PickFact[];
  rating?: { value: number; max: 5 | 10; count?: number };
  why?: string;
  tags: readonly string[];
  recommended: boolean;
  chosen?: boolean;
  route?: RouteView;
  when?: string;
  /** A video's or a course's length: "12:04", "10 weeks". */
  duration?: string;
  sources?: readonly string[];
  /** The page of its part it was taken from, drawn over it and joined to it. */
  from?: PickFrom;
};
/** A part's page something was taken from: which page, its address and title, its frame. */
export type PickFrom = { page: string; url: string; title: string; frame: string | null };
export type PicksView = ObjectBase & {
  kind: "picks";
  facet: PicksFacet;
  items: readonly PickView[];
  /** Three or more things priced in one currency: their prices drawn as a bar chart. */
  chart?: boolean;
};

type StepKind = "travel" | "stay" | "event" | "task" | "milestone" | "note";
/** A pick a step stands on, drawn as a small thumbnail beside it. */
type PickLink = Likeness & { name: string; element?: string };
export type PlanStepView = {
  when?: string;
  /** `YYYY-MM-DD`, when it falls on a day. */
  date?: string;
  title: string;
  detail?: string;
  kind: StepKind;
  cost?: string;
  place?: string;
  pick?: PickLink;
  done?: boolean;
};
export type PlanView = ObjectBase & {
  kind: "plan";
  steps: readonly PlanStepView[];
  total?: { label: string; value: string };
  checkable: boolean;
  /** Drawn as a calendar whatever it holds: the person's calendar block. */
  calendar?: boolean;
};

type ListStyle = "todo" | "messages" | "reading" | "requirements" | "questions";
type ListFrom = {
  /** A site or an app's host for its mark: `slack.com`. */
  host?: string;
  app?: string;
  who?: string;
  when?: string;
  quote?: string;
  url?: string;
};
type ListItemView = {
  title: string;
  detail?: string;
  due?: string;
  priority?: "high";
  from?: ListFrom;
  done?: boolean;
};
export type ListView = ObjectBase & {
  kind: "list";
  style: ListStyle;
  items: readonly ListItemView[];
};

type SheetColumnKind =
  | "text"
  | "number"
  | "money"
  | "percent"
  | "date"
  | "duration"
  | "yes_no"
  | "rating"
  | "link"
  | "entity"
  | "tag";
export type SheetColumn = {
  label: string;
  kind: SheetColumnKind;
  unit?: string;
  currency?: string;
  best?: "max" | "min";
};
export type SheetRow = {
  /** One string per column, typed by it: yes_no ∈ yes|no|partial|unknown, rating "4/5", decimals. */
  cells: readonly string[];
  /** The row's subject, drawn in its entity cell. */
  entity?: Likeness;
  sources?: readonly string[];
  /** The run's stable id for this row's thing, as its picks name it. */
  candidate?: string;
};
export type SheetView = ObjectBase & {
  addedRows?: readonly string[];
  addedColumns?: readonly string[];
  /** Cells a revision filled or changed, as `revisedCell` keys. */
  revisedCells?: readonly string[];
  kind: "sheet";
  columns: readonly SheetColumn[];
  rows: readonly SheetRow[];
  note?: string;
  /** The row the answer recommends: the run's one winner, drawn first and marked. */
  pick?: number;
  /** A numeric column three or more rows compare on, drawn as a bar chart under the table. */
  chart?: number;
};

export type PlotView = ObjectBase & {
  kind: "plot";
  spec: ChartSpec;
};

export type DiagramView = ObjectBase & { kind: "diagram"; diagram: Diagram };

export type CodeView = ObjectBase & {
  kind: "code";
  language: string;
  text: string;
  notes: readonly { from: number; to: number; text: string }[];
  path?: string;
  /** The first line's number in its file. */
  start?: number;
};

type DiffLine = { op: "ctx" | "add" | "del"; text: string };
type DiffHunk = { oldStart: number; newStart: number; lines: readonly DiffLine[] };
export type DiffView = ObjectBase & {
  kind: "diff";
  path: string;
  language: string;
  summary: string;
  hunks: readonly DiffHunk[];
};

export type DocumentObjectView = ObjectBase & {
  kind: "document";
  content: Extract<ArtifactContent, { kind: "document" }>;
};

type DraftDestination = "slack" | "email" | "linkedin" | "x" | "github" | "message";
export type DraftView = ObjectBase & {
  kind: "draft";
  destination: DraftDestination;
  /** A channel, a person, an address, a repository and issue. */
  to?: string;
  subject?: string;
  /** Markdown subset, ≤ 4000 chars. */
  body: string;
  targetUrl?: string;
  /** Who it goes out as, for the avatar row; the person's own name and picture. */
  author?: Likeness & { name: string; handle?: string };
  /** Where Send stands, read from the run it started. */
  send?: "draft" | "sending" | "sent";
  /** Why the last send did not go, in the run's words. */
  note?: string;
  /** A GitHub draft's review state. */
  review?: "comment" | "approve" | "request_changes";
};

export type MediaView = ObjectBase & {
  kind: "media";
  media: "image" | "video" | "audio";
  /** The image itself, the video's page or the audio file. */
  url: string;
  /** An image's admitted address; the url is where it came from. */
  picture?: PictureView;
  provider?: "youtube" | "vimeo" | "file";
  poster?: PictureView;
  duration?: string;
  startSecs?: number;
  /** The channel a video was published on, when its page said. */
  channel?: string;
};

/** A member of a project's stack, from its manifests: a known product's host draws its mark. */
type ProjectStackItem = { name: string; host?: string; version?: string; role?: string };
/** An entry of a project's structure; a folder holds its first entries and counts the rest. */
export type ProjectEntry = {
  name: string;
  folder: boolean;
  children?: readonly ProjectEntry[];
  /** Entries the folder holds beyond those listed. */
  more?: number;
};
/** A command the project defines: `dev` is `vite dev`, from `package.json`. */
type ProjectScript = { name: string; command: string; source?: string };
export type ProjectView = ObjectBase & {
  kind: "project";
  name: string;
  /** One line: what the project is. */
  summary: string;
  /** The folder, as an absolute path. */
  root: string;
  stack: readonly ProjectStackItem[];
  /** The root's entries, depth ≤ 3. */
  tree: readonly ProjectEntry[];
  /** Root entries beyond those listed. */
  more?: number;
  scripts: readonly ProjectScript[];
  /** Absent outside a repository. */
  git?: { branch?: string; changed: number; ahead?: number; behind?: number };
};

type SubjectTone = "active" | "done" | "waiting" | "blocked" | "closed";
/** The one thing a request is about, shaped like its service: a pull request, an issue, a thread. */
export type SubjectView = ObjectBase & {
  kind: "subject";
  /** The service's word for it: Pull request, Issue, Thread. */
  noun: string;
  reference?: string;
  heading: string;
  status?: { label: string; tone: SubjectTone };
  people: readonly { role: string; name: string }[];
  facts: readonly { label: string; value: string }[];
  labels: readonly string[];
  summary?: string;
  url: string;
};

/** Everything an agent makes, or the person keeps, that stands on the desk as a thing. */
/** One of the person's notes, as its Markdown. */
export type NoteView = ObjectBase & {
  kind: "note";
  /** The note's Markdown, as its file holds it. */
  markdown: string;
};

export type MadeView =
  | SubjectView
  | ProjectView
  | ReplyView
  | PicksView
  | PlanView
  | ListView
  | SheetView
  | PlotView
  | DiagramView
  | CodeView
  | DiffView
  | DocumentObjectView
  | DraftView
  | MediaView;
export type MadeKind = MadeView["kind"];

/** What an object asks of the canvas that holds it; every member optional, absent does nothing. */
export type ObjectActions = {
  /** Opens the object, or one of its members, in the centre. */
  open?: (id: string, member?: number) => void;
  /** Chooses a pick, or takes the choice back. */
  choose?: (element: string, chosen: boolean) => void;
  /** Picks laid side by side as a sheet. */
  compare?: (id: string) => void;
  /** The ask bar takes a question about this. */
  ask?: (subject: string) => void;
  /** A source chip opens its page at the passage. */
  evidence?: (reference: EvidenceReference) => void;
  /** A link, a pick's page or a message's origin, opened over the canvas. */
  link?: (url: string) => void;
  /** A checkable step or item ticked or unticked. */
  check?: (id: string, index: number, done: boolean) => void;
  /** A note's new Markdown, written through the notes store; a draft's new words. */
  write?: (id: string, markdown: string) => void;
  /** A draft's Send: always through Confirm. */
  send?: (id: string) => void;
  /** A GitHub draft's review state. */
  review?: (id: string, review: "comment" | "approve" | "request_changes") => void;
  /** The person's own object changed in place: present only on what they own. */
  edit?: (id: string, change: (data: OwnedData) => OwnedData) => void;
  /** A partial answer carried on with the person's session; false when it could not start. */
  session?: (id: string) => Promise<boolean>;
};
export type OwnedData = WorkArtifactDataV1_Deserialize;
