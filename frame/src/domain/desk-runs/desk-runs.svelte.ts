import { SvelteMap, SvelteSet } from "svelte/reactivity";
import { commands } from "$shared/ipc/bindings";
import type {
  WorkEnvironmentSnapshot,
  WorkHumanPageV1,
  WorkRuntimeProjection,
} from "$shared/ipc/bindings";
import { events } from "$shared/ipc/native-events";
import { observe } from "$shared/lib/observe";
import { listenAll } from "$shared/lib/lifecycle";
import { validRevision } from "$shared/ipc/work-identity";
import { deskObjectives, deskRuns, MAX_RUNS, type DeskRun } from "./model";

export type DeskScope = { profile: string; space: string; desk: string };

export type DeskRunsPort = {
  desk(profile: string, desk: string): Promise<WorkEnvironmentSnapshot | null>;
  work(profile: string, work: string): Promise<WorkRuntimeProjection | null>;
  held(profile: string, work: string): Promise<WorkHumanPageV1[] | null>;
  watch(
    profile: string,
    on: { desk: (id: string) => void; work: (id: string) => void; human: (id: string) => void },
  ): Promise<() => void>;
};

const WAIT = 9000;

const nativeDeskRuns: DeskRunsPort = {
  async desk(profile, desk) {
    const read = await observe(
      Promise.resolve().then(() =>
        commands.workCall(profile, {
          kind: "environment",
          version: 1,
          request: { kind: "read_selected", id: desk },
        }),
      ),
      WAIT,
    );
    if (read.state !== "received" || read.value.version !== 1 || read.value.profile !== profile)
      return null;
    const reply = read.value.reply;
    return reply.kind === "environment" && reply.reply.kind === "snapshot"
      ? reply.reply.snapshot
      : null;
  },
  async work(profile, work) {
    const read = await observe(
      Promise.resolve().then(() =>
        commands.workCall(profile, {
          kind: "query",
          request: { version: 1, query: { kind: "projection", work } },
        }),
      ),
      WAIT,
    );
    if (read.state !== "received" || read.value.version !== 1 || read.value.profile !== profile)
      return null;
    return read.value.reply.kind === "projection" ? read.value.reply.projection : null;
  },
  async held(profile, work) {
    const read = await observe(
      Promise.resolve().then(() => commands.workHumanPages(profile, work)),
      WAIT,
    );
    if (
      read.state !== "received" ||
      read.value.version !== 1 ||
      read.value.profile !== profile ||
      read.value.work !== work ||
      read.value.error
    )
      return null;
    return read.value.pages ?? [];
  },
  async watch(profile, on) {
    const stops = await listenAll([
      events.workEnvironmentChanged.listen(({ payload }) => {
        if (payload.profile === profile) on.desk(payload.environment);
      }),
      events.workChanged.listen(({ payload }) => {
        if (payload.profile === profile) on.work(payload.work);
      }),
      events.workHumanChanged.listen(({ payload }) => {
        if (payload.profile === profile) on.human(payload.work);
      }),
    ]);
    return () => stops.forEach((stop) => stop());
  },
};

/** A live run reports every step; the left side reads it at most this often. */
const PACE = 900;
const SETTLE = 80;
const BATCH = 3;
const RETRIES = 3;

/**
 * The agent requests on the desk in front, read from the desk and each
 * request's runtime projection. Read-only: nothing here starts or settles a run.
 */
export class DeskRuns {
  scope = $state.raw<DeskScope | null>(null);
  objectives = $state.raw<string[]>([]);
  readonly projections = new SvelteMap<string, WorkRuntimeProjection>();
  readonly held = new SvelteMap<string, WorkHumanPageV1[]>();
  readonly rows: DeskRun[] = $derived(deskRuns(this.objectives, this.projections, this.held));
  private port: DeskRunsPort = nativeDeskRuns;
  private snapshot: WorkEnvironmentSnapshot | null = null;
  private generation = 0;
  private stop: (() => void) | null = null;
  private deskTimer: ReturnType<typeof setTimeout> | undefined;
  private workTimer: ReturnType<typeof setTimeout> | undefined;
  private deskReads = 0;
  private dirty = new SvelteSet<string>();
  private draining = false;
  private humanReads = new SvelteSet<string>();
  private humanAgain = new SvelteSet<string>();
  private misses = new SvelteMap<string, number>();

  connect(port: DeskRunsPort) {
    this.port = port;
  }

  follow(next: DeskScope | null) {
    const current = this.scope;
    if (
      current?.profile === next?.profile &&
      current?.space === next?.space &&
      current?.desk === next?.desk
    )
      return;
    this.reset();
    this.scope = next ? { ...next } : null;
    if (next) void this.start(next, this.generation);
  }

  /** Brings a request and its answer into view on the canvas, selected. */
  async open(objective: string) {
    const scope = this.scope;
    if (!scope || !this.objectives.includes(objective)) return false;
    const environment = await import("$domain/work-environment").catch(() => null);
    if (!environment || this.scope !== scope || !this.objectives.includes(objective)) return false;
    environment.deskObjective.request({ ...scope, objective });
    return true;
  }

  async release() {
    const scope = this.scope;
    if (!scope) return false;
    const environment = await import("$domain/work-environment").catch(() => null);
    if (!environment || this.scope !== scope) return false;
    environment.deskObjective.release(scope);
    return true;
  }

  /** Re-reads the desk, as when the window comes back. */
  refresh() {
    if (this.scope) this.queueDesk(0);
  }

  private reset() {
    ++this.generation;
    this.stop?.();
    this.stop = null;
    clearTimeout(this.deskTimer);
    clearTimeout(this.workTimer);
    this.deskTimer = this.workTimer = undefined;
    this.dirty.clear();
    this.draining = false;
    this.humanReads.clear();
    this.humanAgain.clear();
    this.misses.clear();
    this.snapshot = null;
    this.objectives = [];
    this.projections.clear();
    this.held.clear();
  }

  private async start(scope: DeskScope, generation: number) {
    let stop: () => void;
    try {
      stop = await this.port.watch(scope.profile, {
        desk: (id) => {
          if (id === scope.desk) this.queueDesk(SETTLE);
        },
        work: (id) => {
          if (this.objectives.includes(id)) this.markWork(id);
        },
        human: (id) => {
          if (this.objectives.includes(id)) this.readHeld(id, generation);
        },
      });
    } catch {
      return;
    }
    if (generation !== this.generation) {
      stop();
      return;
    }
    this.stop = stop;
    await this.readDesk(scope, generation);
  }

  private queueDesk(delay: number) {
    clearTimeout(this.deskTimer);
    const scope = this.scope;
    const generation = this.generation;
    if (!scope) return;
    this.deskTimer = setTimeout(() => void this.readDesk(scope, generation), delay);
  }

  private async readDesk(scope: DeskScope, generation: number) {
    const read = ++this.deskReads;
    const snapshot = await this.port.desk(scope.profile, scope.desk).catch(() => null);
    if (generation !== this.generation || read !== this.deskReads || !snapshot) return;
    const current = this.snapshot;
    if (
      snapshot.version !== 1 ||
      snapshot.profile !== scope.profile ||
      snapshot.space !== scope.space ||
      snapshot.id !== scope.desk ||
      snapshot.lifecycle !== "active" ||
      !validRevision(snapshot.revision) ||
      snapshot.elements.length > 500 ||
      (current && BigInt(snapshot.revision) < BigInt(current.revision))
    )
      return;
    this.snapshot = snapshot;
    const objectives = deskObjectives(snapshot);
    for (const id of [...this.projections.keys()])
      if (!objectives.includes(id)) this.projections.delete(id);
    for (const id of [...this.held.keys()]) if (!objectives.includes(id)) this.held.delete(id);
    if (objectives.join(":") !== this.objectives.join(":")) this.objectives = objectives;
    for (const id of objectives) if (!this.projections.has(id)) this.dirty.add(id);
    this.drain(0);
  }

  private markWork(id: string) {
    this.dirty.add(id);
    this.drain(PACE);
  }

  private drain(delay: number) {
    if (this.draining || this.workTimer !== undefined || !this.dirty.size) return;
    const generation = this.generation;
    this.workTimer = setTimeout(() => {
      this.workTimer = undefined;
      void this.readWorks(generation);
    }, delay);
  }

  private async readWorks(generation: number) {
    const scope = this.scope;
    if (!scope || generation !== this.generation) return;
    for (const id of [...this.dirty]) if (!this.objectives.includes(id)) this.dirty.delete(id);
    const ids = [...this.dirty]
      .sort((a, b) => Number(this.projections.has(a)) - Number(this.projections.has(b)))
      .slice(0, BATCH);
    for (const id of ids) this.dirty.delete(id);
    this.draining = true;
    await Promise.all(ids.map((id) => this.readWork(scope, id, generation)));
    if (generation !== this.generation) return;
    this.draining = false;
    const first = [...this.dirty].some((id) => !this.projections.has(id) && !this.misses.has(id));
    this.drain(first ? 0 : PACE);
  }

  private async readWork(scope: DeskScope, id: string, generation: number) {
    const [projection, work] = await Promise.all([
      this.port.work(scope.profile, id).catch(() => null),
      import("$domain/work").catch(() => null),
    ]);
    if (generation !== this.generation || !this.objectives.includes(id)) return;
    const current = this.projections.get(id) ?? null;
    if (!projection || !work?.admitProjection(projection, scope.profile, id, current)) {
      // A busy read is asked again a few times before the row waits for the next change.
      const tries = (this.misses.get(id) ?? 0) + 1;
      this.misses.set(id, tries);
      if (!current && tries <= RETRIES) this.dirty.add(id);
      return;
    }
    this.misses.delete(id);
    if (!work.sameProjection(current, projection)) this.projections.set(id, projection);
    const live = projection.executions.some(
      (execution) =>
        ["approved", "running", "cancel_requested"].includes(execution.status) &&
        !projection.interrupted.includes(execution.id),
    );
    if (live) this.readHeld(id, generation);
    else this.held.delete(id);
  }

  private readHeld(id: string, generation: number) {
    const scope = this.scope;
    if (!scope || generation !== this.generation) return;
    if (this.humanReads.has(id)) {
      this.humanAgain.add(id);
      return;
    }
    this.humanReads.add(id);
    void this.port
      .held(scope.profile, id)
      .catch(() => null)
      .then((pages) => {
        if (generation !== this.generation) return;
        this.humanReads.delete(id);
        if (pages && this.objectives.includes(id)) this.held.set(id, pages.slice(0, MAX_RUNS));
        if (this.humanAgain.delete(id)) this.readHeld(id, generation);
      });
  }
}

export const deskRunsStore = new DeskRuns();
