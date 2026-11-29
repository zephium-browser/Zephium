import { SvelteSet } from "svelte/reactivity";
import type {
  AreaField,
  AreaV1_Serialize as Area,
  FolderConnection,
  SpaceId,
} from "$shared/ipc/bindings";
import { events } from "$shared/ipc/native-events";
import { areaCall, type AreaError, type AreaReply, type Unseen } from "./transport";

/** How an area write settled. `unknown` is a reply never seen: it may have landed. */
type AreaWritten =
  { kind: "applied"; area: Area } | { kind: "refused"; error: AreaError } | { kind: "unknown" };

const isObject = (value: unknown): value is Record<string, unknown> =>
  typeof value === "object" && value !== null;

const validArea = (area: unknown): area is Area =>
  isObject(area) &&
  isObject(area.space) &&
  typeof area.space.id === "string" &&
  isObject(area.settings) &&
  typeof area.settings.revision === "string" &&
  /^\d{1,20}$/u.test(area.settings.revision) &&
  area.settings.space === area.space.id &&
  isObject(area.counts);

const refusal = (reply: AreaReply | Unseen): AreaError =>
  reply.kind === "error" && typeof reply.error === "string" ? reply.error : "unavailable";

/**
 * A profile's areas as Rust tells them: each space with its rules, connections, default
 * agent and counts, read again when native says areas or tasks changed. An update names the
 * revision it was made against; a conflict reads the area again and is refused, so the
 * caller decides whether to apply its change to what is there now.
 */
export class AreasSession {
  readonly profile: string;
  areas = $state.raw<Area[]>([]);
  loading = $state(false);
  error = $state<AreaError | null>(null);
  #saving = new SvelteSet<SpaceId>();
  #generation = 0;
  #active = false;
  #stop: (() => void) | null = null;
  #running: Promise<void> | null = null;
  #again = false;

  constructor(profile: string) {
    this.profile = profile;
  }

  find(space: SpaceId): Area | undefined {
    return this.areas.find((area) => area.space.id === space);
  }

  saving(space: SpaceId): boolean {
    return this.#saving.has(space);
  }

  async start(): Promise<void> {
    if (this.#active) return;
    this.#active = true;
    const stop = await events.systemChanged.listen(({ payload }) => {
      if (!isObject(payload) || payload.profile !== this.profile || !Array.isArray(payload.topics))
        return;
      if (payload.topics.includes("areas") || payload.topics.includes("tasks")) void this.refresh();
    });
    if (!this.#active) return stop();
    this.#stop = stop;
    await this.refresh();
  }

  refresh(): Promise<void> {
    if (!this.#active) return Promise.resolve();
    if (this.#running) {
      this.#again = true;
      return this.#running;
    }
    this.#running = (async () => {
      do {
        this.#again = false;
        await this.#read();
      } while (this.#again && this.#active);
    })().finally(() => (this.#running = null));
    return this.#running;
  }

  async #read() {
    const generation = ++this.#generation;
    this.loading = true;
    const reply = await areaCall(this.profile, { kind: "list" });
    if (generation !== this.#generation || !this.#active) return;
    this.loading = false;
    if (reply.kind !== "areas" || !Array.isArray(reply.items) || !reply.items.every(validArea)) {
      this.error = refusal(reply);
      return;
    }
    this.error = null;
    this.areas = reply.items;
  }

  /** Puts one area as Rust now holds it in place of the one shown. */
  #place(area: Area) {
    const at = this.areas.findIndex((one) => one.space.id === area.space.id);
    if (at < 0) this.areas = [...this.areas, area];
    else if (BigInt(area.settings.revision) >= BigInt(this.areas[at]!.settings.revision))
      this.areas = this.areas.with(at, area);
  }

  /** Reads one area again. */
  async reread(space: SpaceId): Promise<Area | null> {
    const generation = this.#generation;
    const reply = await areaCall(this.profile, { kind: "get", space });
    if (reply.kind !== "area" || !validArea(reply.area) || reply.area.space.id !== space)
      return null;
    if (generation === this.#generation && this.#active) this.#place(reply.area);
    return reply.area;
  }

  /** Writes fields onto the revision shown. A conflict reads the area again. */
  async update(space: SpaceId, set: AreaField[]): Promise<AreaWritten> {
    const area = this.find(space);
    if (!area) return { kind: "refused", error: "not_found" };
    if (this.#saving.has(space)) return { kind: "refused", error: "conflict" };
    this.#saving.add(space);
    try {
      const reply = await areaCall(this.profile, {
        kind: "update",
        space,
        expected_revision: area.settings.revision,
        set,
      });
      if (reply.kind === "unseen") {
        void this.reread(space);
        return { kind: "unknown" };
      }
      if (reply.kind === "applied" && validArea(reply.area) && reply.area.space.id === space) {
        this.#place(reply.area);
        return { kind: "applied", area: reply.area };
      }
      const error = refusal(reply);
      if (error === "conflict") await this.reread(space);
      return { kind: "refused", error };
    } finally {
      this.#saving.delete(space);
    }
  }

  /** Asks the person for a folder to connect. Nothing is connected until an update says so. */
  async pickFolder(
    space: SpaceId,
  ): Promise<{ ok: true; folder: FolderConnection } | { ok: false; error: AreaError }> {
    const reply = await areaCall(this.profile, { kind: "pick_folder", space });
    if (
      reply.kind === "folder" &&
      isObject(reply.folder) &&
      typeof reply.folder.id === "string" &&
      typeof reply.folder.path === "string"
    )
      return { ok: true, folder: reply.folder };
    return { ok: false, error: reply.kind === "unseen" ? "cancelled" : refusal(reply) };
  }

  dispose() {
    this.#active = false;
    this.#generation++;
    this.#stop?.();
    this.#stop = null;
    this.loading = false;
  }
}
