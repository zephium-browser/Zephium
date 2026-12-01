import { SvelteMap } from "svelte/reactivity";
import { commandId, validRevision } from "$shared/ipc/work-identity";
import type {
  DeskCanvas_Serialize,
  DeskIntentV1_Deserialize,
  DeskResponseV1_Serialize,
  WorkEnvironmentId,
  WorkRevision,
} from "$shared/ipc/bindings";
import { refusal } from "./model";
import {
  admitElements,
  admitPoint,
  deskThingKey,
  validId,
  type DeskElementKind,
  type DeskMove,
  type DeskPlacement,
  type DeskPlacementPort,
  type DeskThing,
  type PlacementResult,
} from "./placement.svelte";

const SEARCH_LIMIT = 32;
const SESSION_LIMIT = 64;
const PAGE_LIMIT = 256;
const REQUEST_LIMIT = 32;
const done = { ok: true } as const;
const busy = { ok: false, refusal: "busy" } as const;
const unknown = { ok: false, refusal: "unknown" } as const;

type CanvasWrite = Extract<DeskIntentV1_Deserialize, { kind: "place" | "tidy" | "add" | "remove" }>;
type Call = (intent: DeskIntentV1_Deserialize) => Promise<DeskResponseV1_Serialize>;

function project(canvas: DeskCanvas_Serialize) {
  const things = admitElements(canvas.things);
  const groups: [keyof DeskThing, (DeskThing & { placement: DeskPlacement | null })[], number][] = [
    ["session", canvas.sessions, SESSION_LIMIT],
    ["search", canvas.searches, SEARCH_LIMIT],
    ["page", canvas.pages, PAGE_LIMIT],
    ["request", canvas.requests, REQUEST_LIMIT],
    ["element", things, things.length],
  ];
  const placements = new SvelteMap<string, DeskPlacement | undefined>();
  for (const [field, rows, limit] of groups) {
    for (const row of rows.slice(0, limit)) {
      const id = row?.[field];
      if (!validId(id)) continue;
      const ref: Partial<Record<keyof DeskThing, string>> = { [field]: id };
      const key = deskThingKey(ref as DeskThing);
      if (!placements.has(key)) placements.set(key, admitPoint(row.placement));
    }
  }
  return { placements, things, revision: BigInt(canvas.view_revision) };
}

export class NativeDeskPlacement implements DeskPlacementPort {
  private projection = $state.raw<ReturnType<typeof project> | null>(null);
  private revision: WorkRevision = "";
  private reads = 0;
  private published = 0;

  constructor(
    private readonly desk: WorkEnvironmentId,
    private readonly call: Call,
    private readonly current: () => boolean,
  ) {}

  placement(thing: DeskThing) {
    return this.projection?.placements.get(deskThingKey(thing));
  }

  things() {
    return this.projection?.things ?? [];
  }

  ready() {
    return this.projection !== null;
  }

  async refresh(): Promise<PlacementResult> {
    if (!this.current()) return busy;
    const read = ++this.reads;
    let reply: DeskResponseV1_Serialize;
    try {
      reply = await this.call({ kind: "contents", desk: this.desk });
    } catch {
      return busy;
    }
    if (!this.current()) return busy;
    if (reply?.kind === "error") return { ok: false, refusal: refusal(reply.error) };
    const canvas = reply?.kind === "contents" ? reply.contents : null;
    if (
      canvas?.id !== this.desk ||
      !validRevision(canvas.view_revision) ||
      ![canvas.sessions, canvas.searches, canvas.pages, canvas.requests, canvas.things].every(
        Array.isArray,
      )
    )
      return busy;

    const incoming = BigInt(canvas.view_revision);
    if (this.revision && incoming < BigInt(this.revision)) {
      return this.projection?.revision === BigInt(this.revision) ? done : busy;
    }
    if (incoming === this.projection?.revision && read < this.published) return done;
    this.projection = project(canvas);
    this.published = read;
    this.revision = canvas.view_revision;
    return done;
  }

  place(changes: DeskMove[]) {
    return this.edit((expected) => ({ kind: "place", desk: this.desk, expected, changes }));
  }

  tidy(things: DeskThing[]) {
    return this.edit((expected) => ({ kind: "tidy", desk: this.desk, expected, things }));
  }

  add(kind: DeskElementKind, resource: string, at: DeskPlacement) {
    return this.write({
      kind: "add",
      desk: this.desk,
      command: commandId(),
      resource_kind: kind,
      resource,
      at,
    });
  }

  remove(element: string) {
    return this.write({ kind: "remove", desk: this.desk, command: commandId(), element });
  }

  private async edit(intent: (expected: WorkRevision) => CanvasWrite): Promise<PlacementResult> {
    if (!this.revision) {
      const loaded = await this.refresh();
      if (!loaded.ok) return loaded;
    }
    return this.write(intent(this.revision), intent);
  }

  private async write(
    intent: CanvasWrite,
    retry?: (expected: WorkRevision) => CanvasWrite,
  ): Promise<PlacementResult> {
    if (!this.current()) return busy;
    let reply: DeskResponseV1_Serialize;
    try {
      reply = await this.call(intent);
    } catch {
      return unknown;
    }
    if (!this.current()) return busy;
    if (reply?.kind === "error") {
      if (reply.error === "conflict" && retry) {
        const loaded = await this.refresh();
        if (!loaded.ok) return loaded;
        return this.write(retry(this.revision));
      }
      return { ok: false, refusal: refusal(reply.error) };
    }
    if (reply?.kind !== "canvas_applied" || !validRevision(reply.view_revision)) return unknown;
    if (!this.revision || BigInt(reply.view_revision) > BigInt(this.revision)) {
      this.revision = reply.view_revision;
    }
    return (await this.refresh()).ok ? done : unknown;
  }
}
