import {
  agentCapabilities,
  agentItems,
  agentSession,
  codexProvider,
} from "$shared/testing/agent-sessions";
import { snapshot } from "$shared/testing/home-wire";
import type {
  AgentLinkV1,
  AgentNeedV1,
  AgentRefusalV1,
  AgentSessionV1,
  AgentTailKindV1,
  DeskIntentV1_Deserialize,
  DeskResponseV1_Serialize,
  WorkEnvironmentSnapshot,
  commands,
} from "$shared/ipc/bindings";

export const profile = "profile-a";
export const space = "space-a";
export const deskId = "desk";
const minute = 60_000;
const ago = (minutes: number) => new Date(Date.now() - minutes * minute).toISOString();
const claude = { kind: "claude", label: "Claude Code", acp_agent: null } as const;

export const desk: WorkEnvironmentSnapshot = {
  version: 1,
  id: deskId,
  profile,
  space,
  title: "Parser",
  lifecycle: "active",
  revision: "1",
  areas: [],
  elements: [],
  view: { revision: "1", x: 0, y: 0, zoom_milli: 1000, placements: [] },
};

function row(id: string, fields: Partial<AgentSessionV1>): AgentSessionV1 {
  return {
    ...agentSession,
    session: id,
    task: "",
    home_desk: deskId,
    attention: false,
    attention_reason: null,
    updated_at: ago(0),
    ...fields,
  };
}

const tail = (id: string, kind: AgentTailKindV1, text: string) => ({ id, kind, text, at: ago(1) });

export const building = row("s-build", {
  title: "Make the parser keep empty lines",
  request: "Make the parser keep empty lines",
  provider: codexProvider.provider,
  started_at: ago(12),
  state: { kind: "working", value: { turn: "turn-1" } },
  tail: [
    tail("b1", "message", "Reading src/parser.ts and its tests"),
    tail("b2", "diff", "src/parser.ts +14 −3"),
    tail("b3", "command", "pnpm test parser"),
  ],
  changed_files: 3,
  plan: { done: 2, total: 5 },
});

export const reviewing = row("s-review", {
  title: "Review the parser change",
  request: "Review the parser change",
  provider: claude,
  started_at: ago(4),
  state: { kind: "needs_you", value: { turn: "turn-1" } },
  tail: [tail("r1", "message", "The change looks right; one test is missing.")],
  changed_files: 0,
  attention: true,
  attention_reason: "asked",
});

export const finished = row("s-docs", {
  title: "Write the release notes for 1.0.7",
  request: "Write the release notes for 1.0.7",
  provider: codexProvider.provider,
  started_at: ago(38),
  state: { kind: "ready", value: { awake: true } },
  tail: [
    tail("d1", "message", "Drafted docs/release-notes.md from the merged pull requests."),
    tail("d2", "message", "Ready for you to read."),
  ],
  changed_files: 1,
  attention: true,
  attention_reason: "finished",
});

export const reviewNeed: AgentNeedV1 = {
  session: reviewing.session,
  task: reviewing.task,
  request: "need-1",
  kind: {
    kind: "command",
    command: "pnpm test parser -- --run",
    cwd: "/projects/parser",
    reason: "Run the parser tests before passing it.",
  },
  summary: "Run pnpm test parser before passing it?",
  options: [
    { native: "cancel", label: "Not now", kind: "cancel" },
    { native: "accept", label: "Allow once", kind: "allow_once" },
  ],
  created_at: ago(1),
};

/** Native's side of the agents and their lines, played in the page. */
export const agentNative = {
  sessions: [] as AgentSessionV1[],
  needs: [] as AgentNeedV1[],
  links: [] as AgentLinkV1[],
  /** Where native keeps each agent on the desk, by session. */
  placed: new Map<string, { x: number; y: number }>(),
  revision: 1,
  refuse: null as null | AgentRefusalV1,
  /** Only Codex is on this computer. */
  codexOnly: false,
  calls: [] as unknown[][],
  call: null as null | ((...args: never[]) => unknown),
  reset() {
    this.sessions = [];
    this.needs = [];
    this.links = [];
    this.placed.clear();
    this.revision = 1;
    this.refuse = null;
    this.codexOnly = false;
    this.calls = [];
  },
};

function canvasAnswer(intent: DeskIntentV1_Deserialize): DeskResponseV1_Serialize | null {
  if (intent.kind !== "contents" && intent.kind !== "place" && intent.kind !== "tidy") return null;
  if (intent.desk !== deskId) return { kind: "error", error: "not_found" };
  if (intent.kind === "contents")
    return {
      kind: "contents",
      contents: {
        id: deskId,
        view_revision: String(agentNative.revision),
        sessions: [...agentNative.placed].map(([session, placement]) => ({ session, placement })),
        searches: [],
        requests: [],
        pages: [],
        things: [],
      },
    };
  if (intent.expected !== String(agentNative.revision)) return { kind: "error", error: "conflict" };
  if (intent.kind === "place") agentNative.calls.push(["canvas-place", intent.changes]);
  if (intent.kind === "place")
    for (const { thing, x, y } of intent.changes) {
      if (thing.session !== undefined) agentNative.placed.set(thing.session, { x, y });
    }
  else
    for (const thing of intent.things)
      if (thing.session !== undefined) agentNative.placed.delete(thing.session);
  agentNative.revision++;
  return { kind: "canvas_applied", view_revision: String(agentNative.revision), replayed: false };
}

export const agentBindings = {
  deskCall: async (intent: DeskIntentV1_Deserialize): Promise<DeskResponseV1_Serialize> =>
    canvasAnswer(intent) ?? {
      kind: "listed",
      desks: [],
      next: null,
      selected: null,
      held: 0,
    },
  homeSnapshot: async () => ({
    ...snapshot([]),
    desk: { id: deskId, pages: [], pictures_dropped: false, held: 0, unreadable: 0, assets: [] },
  }),
  agentsProviders: async () => ({
    status: "ok" as const,
    data: agentNative.codexOnly
      ? [codexProvider]
      : [codexProvider, { ...codexProvider, provider: claude, path: "/tools/claude" }],
  }),
  agentsLaunchOptions: async () => ({ status: "ok" as const, data: agentCapabilities }),
  agentsDefaultFolder: async () => ({ status: "ok" as const, data: null }),
  agentsSessions: async () => ({ status: "ok" as const, data: agentNative.sessions }),
  agentsNeeds: async () => ({ status: "ok" as const, data: agentNative.needs }),
  agentsItems: async () => ({ status: "ok" as const, data: { items: [], cursor: null } }),
  agentsFocus: async () => ({
    status: "ok" as const,
    data: { items: agentItems.slice(0, 4), cursor: null },
  }),
  agentLinks: async () => agentNative.links,
  agentLink: async (desk: string, from: string, to: string) => {
    agentNative.calls.push(["link", desk, from, to]);
    if (agentNative.refuse) return { status: "error" as const, error: agentNative.refuse };
    const link: AgentLinkV1 = {
      id: `l-${from}-${to}`,
      desk,
      from,
      to,
      back: false,
      limit: 3,
      round: 0,
      state: "idle",
    };
    agentNative.links = [...agentNative.links, link];
    return { status: "ok" as const, data: link };
  },
  agentLinkBack: async (id: string, back: boolean, limit: number | null) => {
    agentNative.calls.push(["back", id, back, limit]);
    if (agentNative.refuse) return { status: "error" as const, error: agentNative.refuse };
    const found = agentNative.links.find((one) => one.id === id)!;
    const link = { ...found, back };
    agentNative.links = agentNative.links.map((one) => (one.id === id ? link : one));
    return { status: "ok" as const, data: link };
  },
  agentUnlink: async (id: string) => {
    agentNative.calls.push(["unlink", id]);
    if (agentNative.refuse) return { status: "error" as const, error: agentNative.refuse };
    agentNative.links = agentNative.links.filter((one) => one.id !== id);
    return { status: "ok" as const, data: null };
  },
  agentsStart: async (input: Parameters<typeof commands.agentsStart>[0]) => {
    agentNative.calls.push(["start", input]);
    // Native homes the card and places it with the start, by the spot the frame gave.
    if (input.desk === deskId && input.at) {
      agentNative.placed.set("s-new", input.at);
      agentNative.revision++;
    }
    return { status: "ok" as const, data: { session: "s-new" } };
  },
  agentSessionLeaveDesk: async (session: string) => {
    agentNative.calls.push(["leave", session]);
    return { accepted: !agentNative.refuse, operation_id: null };
  },
  agentSessionPlaceOnDesk: async (session: string, desk: string) => {
    agentNative.calls.push(["place", session, desk]);
    return { accepted: true, operation_id: null };
  },
};
