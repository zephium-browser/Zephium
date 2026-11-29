import { commands } from "$shared/ipc/bindings";
import { SvelteMap } from "svelte/reactivity";
import type {
  ResourceRecord_Serialize as ResourceRecord,
  TaskField,
  WorkEnvironmentSnapshot,
} from "$shared/ipc/bindings";
import { events } from "$shared/ipc/native-events";
import { listenAll } from "$shared/lib/lifecycle";
import * as m from "$shared/i18n/messages";
import { mediaUrl, resourceCall, taskSession } from "$domain/resources";
import { sessions } from "$domain/sessions";
import { validRevision } from "$domain/work";
import {
  bindStage,
  environmentSession,
  stage,
  type WorkEnvironmentSession,
} from "$domain/work-environment";
import { adopt } from "./adopt";
import { orderTasks, projectTasks, taskInfo, type TaskInfo, type Run } from "./projection";
import { readRun, emptyLegacy } from "./read";
import type { DeskTask } from "./model";

type Scope = { profile: string; space: string; desk: string };
const empty: readonly DeskTask[] = Object.freeze([]);

class Desk {
  readonly life = new AbortController();
  readonly runs = new SvelteMap<string, Run>();
  readonly records = new SvelteMap<string, TaskInfo>();
  readonly pictures = new SvelteMap<string, string>();
  readonly looked = new SvelteMap<string, number>();
  private baseline = Date.now();
  private readonly key: string;
  private readonly readVersions = new Map<string, number>();
  private readonly resourceQueue = new Set<string>();
  private readonly loadingResources = new Set<string>();
  private readonly misses = new Map<string, number>();
  private readonly dirty = new Set<string>();
  private objectives = new Set<string>();
  private readonly named = new Set<string>();
  private readonly readIds = new Set<string>();
  private timer?: ReturnType<typeof setTimeout>;
  private reading = false;
  private stopWatch?: () => void;
  private release?: () => void;
  private legacy: Set<string> | null | undefined;
  private migrating = false;
  private creating = false;
  private nextRead = 0;
  private lastRevision: string | null = null;

  constructor(
    readonly scope: Scope,
    readonly env: WorkEnvironmentSession,
  ) {
    this.key = `zephium.desk.seen.${scope.profile}.${scope.desk}`;
    try {
      const raw = localStorage.getItem(this.key);
      const data = raw && raw.length < 8192 ? JSON.parse(raw) : null;
      if (Number.isSafeInteger(data?.baseline) && data.baseline >= 0) this.baseline = data.baseline;
      for (const [id, at] of Object.entries(data?.areas ?? {}).slice(-64)) {
        if (typeof at === "number" && Number.isSafeInteger(at) && at >= 0) this.looked.set(id, at);
      }
      if (!data) this.saveSeen();
    } catch {
      /* Storage can be unavailable. */
    }
  }

  private publishVisits() {
    void commands
      .controlDeskVisits(this.scope.profile, {
        desk: this.scope.desk,
        baseline: this.baseline,
        areas: [...this.looked],
      })
      .catch(() => {});
  }

  async start() {
    this.publishVisits();
    const work = (id: string) => {
      if (!this.objectives.has(id)) return;
      this.dirty.add(id);
      this.drain(900);
    };
    try {
      const stops = await listenAll([
        events.workChanged.listen(({ payload }) => {
          if (payload.profile === this.scope.profile) work(payload.work);
        }),
        events.workHumanChanged.listen(({ payload }) => {
          if (payload.profile === this.scope.profile) work(payload.work);
        }),
        events.resourceChanged.listen(({ payload }) => {
          if (payload.profile === this.scope.profile && this.readIds.has(payload.id))
            this.queueResource(payload.id);
        }),
      ]);
      this.stopWatch = () => stops.forEach((stop) => stop());
    } catch {
      /* The initial snapshot can still be read. */
    }
    if (this.life.signal.aborted) {
      this.stopWatch?.();
      return;
    }
    this.release = this.env.observeDesk((snapshot) => this.accept(snapshot));
  }

  stop() {
    this.life.abort();
    clearTimeout(this.timer);
    this.stopWatch?.();
    this.release?.();
  }

  private accept(snapshot: WorkEnvironmentSnapshot) {
    if (this.lastRevision === snapshot.revision) return;
    this.lastRevision = snapshot.revision;
    this.objectives = new Set(
      snapshot.elements.flatMap((e) =>
        e.reference.kind === "objective" ? [e.reference.objective] : [],
      ),
    );
    for (const id of this.runs.keys()) if (!this.objectives.has(id)) this.runs.delete(id);
    for (const id of this.dirty) if (!this.objectives.has(id)) this.dirty.delete(id);
    for (const id of this.misses.keys()) if (!this.objectives.has(id)) this.misses.delete(id);
    for (const id of this.named)
      if (!snapshot.areas.some((a) => a.id === id)) this.named.delete(id);
    for (const id of this.objectives) if (!this.runs.has(id)) this.dirty.add(id);
    const linkTargets = new Set(
      (snapshot.relations ?? []).filter((r) => r.kind === "uses").map((r) => r.to),
    );
    const wanted = new Set([
      ...snapshot.areas.flatMap((a) => (a.task ? [a.task] : [])),
      ...snapshot.elements.flatMap((e) =>
        linkTargets.has(e.id) && e.reference.kind === "resource" ? [e.reference.resource] : [],
      ),
    ]);
    for (const id of this.readIds)
      if (!wanted.has(id)) {
        this.readIds.delete(id);
        this.records.delete(id);
        this.pictures.delete(id);
        this.readVersions.delete(id);
      }
    for (const id of wanted)
      if (!this.readIds.has(id)) {
        this.readIds.add(id);
        this.queueResource(id);
      }
    for (const id of this.looked.keys())
      if (!snapshot.areas.some((a) => a.id === id)) this.looked.delete(id);
    if (this.legacy === undefined) {
      const loose = snapshot.elements.filter(
        (e) => e.area === null && e.reference.kind !== "search",
      );
      this.legacy = loose.length ? new Set(loose.map((e) => e.id)) : null;
    }
    this.drain(0);
    void this.adoptLegacy();
    this.autoName();
  }

  private queueResource(id: string) {
    this.resourceQueue.add(id);
    this.readResources();
  }

  private readResources() {
    for (const id of this.resourceQueue) {
      if (this.loadingResources.size >= 3 || this.life.signal.aborted) break;
      if (this.loadingResources.has(id)) continue;
      this.resourceQueue.delete(id);
      if (!this.readIds.has(id)) continue;
      this.loadingResources.add(id);
      void this.readResource(id).finally(() => {
        this.loadingResources.delete(id);
        this.readResources();
      });
    }
  }

  private async readResource(id: string) {
    const ticket = ++this.nextRead;
    this.readVersions.set(id, ticket);
    const reply = await resourceCall(this.scope.profile, { kind: "get", id }, this.life.signal);
    if (this.life.signal.aborted || this.readVersions.get(id) !== ticket) return;
    if (reply.kind === "record" && reply.record.id === id) this.admitRecord(reply.record);
    else if (reply.kind === "error" && reply.error === "not_found") {
      this.records.delete(id);
      this.pictures.delete(id);
    }
    this.autoName();
  }

  private admitRecord(record: ResourceRecord) {
    const previous = this.records.get(record.id);
    if (
      !validRevision(record.revision) ||
      (previous && BigInt(previous.revision) > BigInt(record.revision))
    )
      return;
    const content = record.draft.content;
    const task = taskInfo(record);
    if (task && this.env.snapshot?.areas.some((a) => a.task === record.id))
      this.records.set(record.id, task);
    else this.records.delete(record.id);
    const picture =
      !record.trashed &&
      content.kind === "media" &&
      content.asset.kind === "image" &&
      mediaUrl(this.scope.profile, content.asset.digest, 640);
    if (picture) this.pictures.set(record.id, picture);
    else this.pictures.delete(record.id);
  }

  private drain(delay: number) {
    if (!this.dirty.size || this.reading || this.timer !== undefined || this.life.signal.aborted)
      return;
    this.timer = setTimeout(() => {
      this.timer = undefined;
      void this.batch();
    }, delay);
  }
  private async batch() {
    this.reading = true;
    const ids = [...this.dirty].slice(0, 3);
    ids.forEach((id) => this.dirty.delete(id));
    await Promise.all(
      ids.map(async (id) => {
        const run = await readRun(this.scope.profile, id, this.life.signal).catch(() => null);
        if (this.life.signal.aborted || !this.objectives.has(id)) return;
        if (!run) {
          const misses = (this.misses.get(id) ?? 0) + 1;
          this.misses.set(id, misses);
          if (!this.runs.has(id) && misses <= 3) this.dirty.add(id);
          return;
        }
        this.misses.delete(id);
        const old = this.runs.get(id);
        if (old && BigInt(old.revision) > BigInt(run.revision)) return;
        if (old) {
          run.at =
            run.revision === old.revision && run.state === old.state
              ? old.at
              : Math.max(run.at, Date.now());
          if (run.completed !== null)
            run.completed =
              old.execution === run.execution && old.completed !== null ? old.completed : run.at;
        }
        this.runs.set(id, run);
      }),
    );
    this.reading = false;
    this.drain(900);
    void this.adoptLegacy();
    this.autoName();
  }

  private async adoptLegacy() {
    const ids = this.legacy;
    const desk = this.env.snapshot;
    if (
      !ids ||
      !desk ||
      this.migrating ||
      desk.elements.some(
        (e) =>
          ids.has(e.id) &&
          e.area === null &&
          e.reference.kind === "objective" &&
          !this.runs.has(e.reference.objective),
      )
    )
      return;
    this.migrating = true;
    try {
      const atLoad = (snapshot: WorkEnvironmentSnapshot) => ({
        ...snapshot,
        elements: snapshot.elements.filter((e) => e.area !== null || ids.has(e.id)),
      });
      const emptyIds = await emptyLegacy(atLoad(desk), this.life.signal);
      const current = this.env.snapshot;
      if (this.life.signal.aborted || !current) return;
      const plan = adopt(atLoad(current), emptyIds);
      for (const id of plan.remove)
        if (
          this.env.snapshot?.elements.find((e) => e.id === id)?.area !== null ||
          !(await this.env.edit({ kind: "remove", element: id }, this.env.snapshot?.revision)) ||
          this.life.signal.aborted
        )
          return;
      for (const group of plan.groups) {
        const title = group.objective
          ? this.runs.get(group.objective)?.title
          : m.desk_earlier_task();
        const receipt = `desk-adopt-${this.scope.desk}-${group.objective ?? "earlier"}`;
        const area = group.area ?? (title && (await this.create(title, false, receipt))?.area);
        if (!area || this.life.signal.aborted) return;
        for (const id of group.elements) {
          if (this.env.snapshot?.elements.find((e) => e.id === id)?.area !== null) continue;
          if (
            !(await this.env.edit(
              { kind: "assign_area", area, element: id },
              this.env.snapshot?.revision,
            )) ||
            this.life.signal.aborted
          )
            return;
        }
        await resourceCall(this.scope.profile, { kind: "acknowledge", request_id: receipt });
        if (this.life.signal.aborted) return;
      }
    } finally {
      this.legacy = null;
      this.migrating = false;
    }
  }

  private autoName() {
    const snapshot = this.env.snapshot;
    if (!snapshot || this.life.signal.aborted || this.migrating || this.env.pending) return;
    for (const area of snapshot.areas) {
      if (!area.task || this.named.has(area.id)) continue;
      const e = snapshot.elements.find(
        (e) => e.area === area.id && e.reference.kind === "objective",
      );
      const run = e?.reference.objective && this.runs.get(e.reference.objective);
      if (
        !run ||
        !run.firstTitle ||
        !run.request ||
        run.firstTitle === run.request ||
        this.records.get(area.task)?.title !== run.request
      )
        continue;
      this.named.add(area.id);
      void this.rename(area.id, run.firstTitle, run.request).then((ok) => {
        if (ok) this.autoName();
      });
      break;
    }
  }

  all(): DeskTask[] {
    const snapshot = this.env.snapshot;
    if (!snapshot) return [];
    const resources = new Map(
      snapshot.elements.flatMap((e) =>
        e.reference.kind === "resource" ? [[e.id, e.reference.resource] as const] : [],
      ),
    );
    const links = new SvelteMap<string, string>();
    for (const rel of snapshot.relations ?? []) {
      const picture = this.pictures.get(resources.get(rel.to) ?? "");
      if (rel.kind === "uses" && picture) links.set(rel.from, picture);
    }
    return projectTasks(
      snapshot,
      this.records,
      this.runs,
      sessions.tiles(this.scope.profile, this.scope.desk),
      (id) => this.looked.get(id) ?? this.baseline,
      links,
    );
  }

  private saveSeen() {
    try {
      localStorage.setItem(
        this.key,
        JSON.stringify({ baseline: this.baseline, areas: Object.fromEntries(this.looked) }),
      );
    } catch {
      /* Keep document-local times. */
    }
  }
  seen(area: string) {
    if (!this.env.snapshot?.areas.some((a) => a.id === area)) return;
    this.looked.set(area, Date.now());
    this.saveSeen();
    this.publishVisits();
    for (const tile of sessions.tiles(this.scope.profile, this.scope.desk))
      if (tile.area === area && tile.lit) sessions.source?.seen(tile.id);
  }
  async create(title: string, select: boolean, receipt?: string) {
    const snapshot = this.env.snapshot;
    if (
      this.creating ||
      !snapshot ||
      (snapshot.areas.length >= 64 &&
        !(receipt && snapshot.areas.some((a) => a.title === title && a.task))) ||
      !validTitle(title) ||
      this.life.signal.aborted
    )
      return null;
    this.creating = true;
    try {
      const input = { title, origin: "user" as const };
      const writer = taskSession(
        this.scope.profile,
        receipt ? `desk-adopt-${this.scope.desk}` : "desk",
      );
      const task = receipt ? await writer.create(input, receipt) : await writer.create(input);
      if (!task || this.life.signal.aborted) return null;
      const linked = this.env.snapshot?.areas.find((a) => a.task === task);
      if (receipt && linked) return { area: linked.id, task };
      if (
        !(await this.env.edit({ kind: "create_area", title, task }, snapshot.revision)) ||
        this.life.signal.aborted
      )
        return null;
      const area = this.env.snapshot?.areas.find((a) => a.task === task)?.id;
      if (!area) return null;
      if (select) stage.focusTask(area);
      return { area, task };
    } finally {
      this.creating = false;
    }
  }
  async field(area: string, field: TaskField, expect: TaskField[] = []) {
    const id = this.env.snapshot?.areas.find((a) => a.id === area)?.task;
    if (!id || this.life.signal.aborted) return false;
    const request = crypto.randomUUID();
    const reply = await resourceCall(this.scope.profile, {
      kind: "mutate",
      command: {
        version: 1,
        request_id: request,
        intent: { kind: "update_task", id, set: [field], expect },
      },
    });
    if (
      reply.kind !== "applied" ||
      reply.request_id !== request ||
      reply.record.id !== id ||
      !validRevision(reply.applied_revision) ||
      !validRevision(reply.record.revision) ||
      BigInt(reply.applied_revision) > BigInt(reply.record.revision) ||
      reply.record.trashed ||
      reply.record.draft.content.kind !== "task"
    )
      return false;
    void resourceCall(this.scope.profile, { kind: "acknowledge", request_id: request });
    if (this.life.signal.aborted) return false;
    this.admitRecord(reply.record);
    return true;
  }
  async rename(area: string, title: string, previous?: string) {
    const a = this.env.snapshot?.areas.find((a) => a.id === area);
    if (!a || !validTitle(title)) return false;
    if (
      a.task &&
      !(await this.field(
        area,
        { field: "title", value: title },
        previous ? [{ field: "title", value: previous }] : [],
      ))
    )
      return false;
    return !this.life.signal.aborted && this.env.edit({ kind: "rename_area", area, title });
  }
  async remove(area: string) {
    if (this.life.signal.aborted || !this.env.snapshot?.areas.some((a) => a.id === area))
      return false;
    for (const e of this.env.snapshot.elements.filter((e) => e.area === area)) {
      if (
        this.env.snapshot.elements.find((current) => current.id === e.id)?.area !== area ||
        !(await this.env.edit({ kind: "remove", element: e.id }, this.env.snapshot.revision)) ||
        this.life.signal.aborted
      )
        return false;
    }
    if (this.env.snapshot.elements.some((e) => e.area === area)) return false;
    return this.env.edit({ kind: "remove_area", area }, this.env.snapshot.revision);
  }
}
function validTitle(title: string) {
  return (
    !!title.trim() &&
    title.length <= 256 &&
    new TextEncoder().encode(title).length <= 512 &&
    !/\p{Cc}/u.test(title.replace(/[\n\t]/gu, ""))
  );
}

export class DeskTasks {
  scope = $state.raw<Scope | null>(null);
  #desk = $state.raw<Desk | null>(null);
  readonly rows: readonly DeskTask[] = $derived(this.#desk ? orderTasks(this.#desk.all()) : empty);
  readonly needsYou = $derived(this.rows.filter((r) => r.state === "needs_you").length);
  follow(scope: Scope | null) {
    if (scope && (!scope.profile.trim() || !scope.space.trim() || !scope.desk.trim())) scope = null;
    if (
      this.scope?.profile === scope?.profile &&
      this.scope?.desk === scope?.desk &&
      this.scope?.space === scope?.space
    )
      return;
    this.stop();
    this.scope = scope && { ...scope };
    const env = scope && environmentSession(scope.profile, scope.space, scope.desk);
    bindStage(env);
    if (scope && env) {
      const desk = new Desk({ ...scope }, env);
      this.#desk = desk;
      void desk.start();
    }
  }
  stop() {
    if (this.#desk) bindStage(null);
    this.#desk?.stop();
    this.#desk = null;
    this.scope = null;
  }
  async create(input: { title: string; select?: boolean }) {
    return (await this.#desk?.create(input.title.trim(), input.select ?? true)) ?? null;
  }
  async rename(area: string, title: string) {
    return (await this.#desk?.rename(area, title.trim())) ?? false;
  }
  async complete(area: string, done: boolean) {
    return (
      (await this.#desk?.field(area, { field: "status", value: done ? "done" : "open" })) ?? false
    );
  }
  async waiting(area: string, on: boolean) {
    return (
      (await this.#desk?.field(area, { field: "status", value: on ? "blocked" : "open" })) ?? false
    );
  }
  async remove(area: string) {
    return (await this.#desk?.remove(area)) ?? false;
  }
  async putAwayDone() {
    const desk = this.#desk;
    const done = this.rows.filter((row) => row.state === "done");
    if (!desk || !done.length) return false;
    for (const row of done)
      if (
        !this.rows.some((r) => r.area === row.area && r.state === "done") ||
        !(await desk.remove(row.area))
      )
        return false;
    return true;
  }
  seen(area: string) {
    this.#desk?.seen(area);
  }
}
export const deskTasks = new DeskTasks();
