import { untrack } from "svelte";
import { SvelteMap, SvelteSet } from "svelte/reactivity";
import type {
  AgentHandoffChipV1,
  AgentLinkV1,
  AgentNeedV1,
  AgentSessionV1,
  AgentTileV1,
} from "$shared/ipc/bindings";
import {
  agentOutcome,
  type AgentDeskAreas,
  type AgentOutcome,
  type AgentScope,
  type AgentTransport,
} from "./transport";

export type HandoffDraft =
  { kind: "result"; chip: AgentHandoffChipV1 } | { kind: "text"; text: string };

const empty: readonly AgentSessionV1[] = [];
const noNeeds: readonly AgentNeedV1[] = [];
const noLinks: readonly AgentLinkV1[] = [];
const LINK_LIMIT = 16;
const ID_CHARS = 128;
let scope = $state.raw<AgentScope | null>(null);
let rows = $state.raw<readonly AgentSessionV1[]>(empty);
let asks = $state.raw<readonly AgentNeedV1[]>(noNeeds);
let tiles = $state.raw<ReadonlyMap<string, AgentTileV1>>(new Map());
let lines = $state.raw<ReadonlyMap<string, readonly AgentLinkV1[]>>(new Map());
const linksAsked = new SvelteSet<string>();
const seen = new SvelteMap<string, string>();
const handoffs = new SvelteMap<string, HandoffDraft>();
const handoffRequests = new SvelteMap<string, object>();
/** Sessions native admitted whose first projection has not come yet. */
const arriving = new SvelteMap<string, ReturnType<typeof setTimeout>>();
const ARRIVAL_MS = 15_000;
let transport: AgentTransport | undefined;
let deskAreas: AgentDeskAreas | undefined;
let generation = 0;
let unsubscribe: (() => void) | undefined;
let installation: object | undefined;
/** Reviews waiting to be joined to the work they review once both stand on the desk. */
const joins = new SvelteMap<string, { desk: string; from: string; tries: number }>();

function connect(next: AgentScope | null) {
  const revision = ++generation;
  unsubscribe?.();
  unsubscribe = undefined;
  scope = next;
  rows = empty;
  asks = noNeeds;
  tiles = new Map();
  lines = new Map();
  linksAsked.clear();
  seen.clear();
  handoffs.clear();
  handoffRequests.clear();
  for (const timer of arriving.values()) clearTimeout(timer);
  arriving.clear();
  joins.clear();
  if (!next || !transport) return;
  const stop = transport.subscribe(next, {
    sessions(event) {
      if (revision !== generation || event.space !== next.space) return;
      rows = event.sessions;
      const current = new Set(rows.map((row) => row.session));
      tiles = new Map(
        rows.map((row) => {
          const previous = tiles.get(row.session);
          return [row.session, previous && previous.updated_at > row.updated_at ? previous : row];
        }),
      );
      for (const id of handoffs.keys()) if (!current.has(id)) handoffs.delete(id);
      for (const id of seen.keys()) if (!current.has(id)) seen.delete(id);
      for (const id of handoffRequests.keys()) if (!current.has(id)) handoffRequests.delete(id);
      for (const [id, timer] of arriving)
        if (current.has(id)) {
          clearTimeout(timer);
          arriving.delete(id);
        }
      for (const row of rows) if (row.home_desk) askLinks(row.home_desk, revision);
      for (const [to, join] of joins)
        if (rows.some((row) => row.session === to && row.home_desk === join.desk))
          tryJoin(to, revision);
    },
    tiles(event) {
      if (revision !== generation) return;
      const updated = new SvelteMap(tiles);
      const current = new Set(rows.map((row) => row.session));
      for (const row of event.tiles) {
        const previous = updated.get(row.session);
        if (current.has(row.session) && (!previous || previous.updated_at <= row.updated_at))
          updated.set(row.session, row);
      }
      tiles = updated;
    },
    needs(event) {
      if (revision === generation && event.space === next.space) asks = event.items;
    },
    links(event) {
      if (revision !== generation || !validId(event.desk)) return;
      linksAsked.add(event.desk);
      putLinks(event.desk, event.links);
    },
  });
  if (revision === generation) unsubscribe = stop;
  else stop();
}

const validId = (id: unknown): id is string =>
  typeof id === "string" && id.length > 0 && id.length <= ID_CHARS;

function putLinks(desk: string, list: readonly AgentLinkV1[]) {
  const kept = (Array.isArray(list) ? list : [])
    .filter(
      (link) =>
        link?.desk === desk &&
        validId(link.id) &&
        validId(link.from) &&
        validId(link.to) &&
        link.from !== link.to,
    )
    .slice(0, LINK_LIMIT);
  lines = new Map([...lines, [desk, kept]]);
}

function askLinks(desk: string, revision: number) {
  const client = transport;
  if (!client || linksAsked.has(desk) || !validId(desk)) return;
  linksAsked.add(desk);
  void agentOutcome(() => client.links(desk)).then((result) => {
    if (revision === generation && result.kind === "settled" && !lines.has(desk))
      putLinks(desk, result.value);
  });
}

const JOIN_TRIES = 3;

/** A review hands its findings back until the work passes: a line that repeats. */
function tryJoin(to: string, revision: number) {
  const client = transport;
  const join = joins.get(to);
  if (!client || !join || join.tries >= JOIN_TRIES) return;
  join.tries += 1;
  void agentOutcome(async () => {
    const link = await client.link(join.desk, join.from, to);
    return client.linkBack(link.id, true, null).catch(() => link);
  }).then((result) => {
    if (revision !== generation) return;
    if (result.kind === "settled") {
      joins.delete(to);
      agentSessions.linked(result.value);
    } else if (result.reason !== "not_found" || join.tries >= JOIN_TRIES) joins.delete(to);
  });
}

export const agentSessions = {
  install(
    client: AgentTransport | undefined,
    currentScope: () => AgentScope | null,
    areas?: AgentDeskAreas,
  ) {
    const owner = {};
    installation = owner;
    transport = client;
    deskAreas = areas;
    untrack(() => connect(currentScope()));
    const stop = $effect.root(() => {
      $effect(() => {
        const next = currentScope();
        if (installation === owner) untrack(() => agentSessions.setScope(next));
      });
    });
    return () => {
      stop();
      if (installation !== owner) return;
      installation = undefined;
      connect(null);
      transport = undefined;
      deskAreas = undefined;
    };
  },
  scope() {
    return scope;
  },
  setScope(next: AgentScope | null) {
    if (scope?.profile !== next?.profile || scope?.space !== next?.space) connect(next);
  },
  matches(profile: string, space?: string) {
    return scope?.profile === profile && (space === undefined || scope.space === space);
  },
  areas(profile: string, space: string, desk: string) {
    return this.matches(profile, space) ? (deskAreas?.({ profile, space }, desk) ?? []) : [];
  },
  links(desk: string) {
    return lines.get(desk) ?? noLinks;
  },
  /** Joins a review to the session it reviews once native has both on the desk. */
  joinReview(desk: string, from: string, to: string) {
    if (!validId(desk) || !validId(from) || !validId(to) || from === to) return;
    joins.set(to, { desk, from, tries: 0 });
    if (rows.some((row) => row.session === to && row.home_desk === desk)) tryJoin(to, generation);
  },
  /** A link native just answered with stands until its next event. */
  linked(link: AgentLinkV1) {
    const list = lines.get(link.desk);
    if (!list) return;
    putLinks(link.desk, [...list.filter((one) => one.id !== link.id), link]);
  },
  unlinked(desk: string, link: string) {
    const list = lines.get(desk);
    if (list)
      putLinks(
        desk,
        list.filter((one) => one.id !== link),
      );
  },
  bySpace(space: string) {
    return scope?.space === space ? rows : empty;
  },
  byTask(task: string) {
    return rows.filter((row) => row.task === task);
  },
  session(id: string) {
    return rows.find((row) => row.session === id);
  },
  /** A session native just admitted reads as on its way until its first projection. */
  expect(id: string) {
    if (!scope || !validId(id) || this.session(id)) return;
    clearTimeout(arriving.get(id));
    arriving.set(
      id,
      setTimeout(() => arriving.delete(id), ARRIVAL_MS),
    );
  },
  arriving(id: string) {
    return arriving.has(id) && !this.session(id);
  },
  tile(id: string) {
    return tiles.get(id);
  },
  needs(space: string) {
    return scope?.space === space ? asks : noNeeds;
  },
  requests(session: string) {
    return asks.filter((ask) => ask.session === session);
  },
  seen(id: string) {
    const tile = this.tile(id);
    if (tile) seen.set(id, tile.updated_at);
  },
  lit(tile: AgentTileV1) {
    return tile.attention && seen.get(tile.session) !== tile.updated_at;
  },
  handoff(session: string) {
    return handoffs.get(session);
  },
  prepareHandoff(session: string) {
    const request = {};
    handoffRequests.set(session, request);
    return (draft?: HandoffDraft) => {
      if (handoffRequests.get(session) !== request) return false;
      handoffRequests.delete(session);
      if (!draft) return false;
      handoffs.set(session, draft);
      return true;
    };
  },
  clearHandoff(session: string, draft: HandoffDraft) {
    if (handoffs.get(session) === draft) handoffs.delete(session);
  },
};

export async function agentIntent<T>(
  call: (client: AgentTransport) => Promise<T>,
  context?: string | AgentScope,
): Promise<AgentOutcome<T>> {
  const client = transport;
  const revision = generation;
  if (!scope || !client) return { kind: "refused", reason: "unavailable" };
  if (typeof context === "string" && !agentSessions.session(context))
    return { kind: "refused", reason: "not_found" };
  if (typeof context === "object" && !agentSessions.matches(context.profile, context.space))
    return { kind: "refused", reason: "not_found" };
  const result = await agentOutcome(() => call(client));
  return generation === revision ? result : { kind: "refused", reason: "not_found" };
}
