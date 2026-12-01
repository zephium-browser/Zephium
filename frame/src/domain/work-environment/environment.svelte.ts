import { commands } from "$shared/ipc/bindings";
import type {
  WorkContextSelectionV1,
  WorkEnvironmentCall,
  WorkEnvironmentIntent,
  WorkEnvironmentEdit,
  WorkEnvironmentSnapshot,
  WorkEnvironmentSummary,
  WorkEnvironmentView,
  WorkReplyV1,
} from "$shared/ipc/bindings";
import { commandId, validRevision } from "$domain/work";
import { events } from "$shared/ipc/native-events";
import { observe } from "$shared/lib/observe";
import { registerCloseTask } from "$shared/lib/close";
import { onDraftsForgotten } from "$shared/lib/drafts";
import { WorkComposer, type ComposerSubmission } from "./composer.svelte";
import { SvelteMap } from "svelte/reactivity";

type Pending = Extract<WorkEnvironmentCall, { kind: "command" | "checkpoint" }>;
/** Profile/Space-scoped native projections plus document-lifetime unresolved operands. */
export class WorkEnvironmentSession {
  readonly profile: string;
  readonly space: string;
  readonly desk: string | null;
  get observing() {
    return this.active && !this.retired;
  }
  snapshot = $state.raw<WorkEnvironmentSnapshot | null>(null);
  works = $state.raw<WorkEnvironmentSummary[]>([]);
  selected = $state<string | null>(null);
  next = $state<string | null>(null);
  pending = $state.raw<Pending | null>(null);
  delivery = $state<"ready" | "pending" | "unknown" | "conflict" | "rejected">("ready");
  failure = $state<string | null>(null);
  loading = $state(false);
  /** The Work whose run the canvas last saw live; the sidebar marks its row. */
  running = $state<string | null>(null);
  remoteView = $state.raw<{ sequence: number; view: WorkEnvironmentView } | null>(null);
  private remoteSequence = 0;
  /** The words in the ask bar. Kept across a relaunch, per profile and space. */
  private readonly words: WorkComposer;
  objectiveSubmission = $state.raw<{
    objective: string;
    command: string;
    attached: boolean;
    /** Selected context is connected to the goal card once; retries skip it. */
    related?: boolean;
    context: WorkContextSelectionV1 | null;
    composer: ComposerSubmission;
  } | null>(null);
  objectiveToAttach = $state<string | null>(null);
  /** The person's unsaved arrangement, and the saved view it was drawn from. */
  viewDraft = $state.raw<{
    id: string;
    expected: string;
    view: WorkEnvironmentView;
    base: WorkEnvironmentView;
  } | null>(null);
  private rebasing = false;
  private rebases = 0;
  /** Where the person is looking, kept here until the next write or until the Work is left. */
  private camera: { id: string; x: number; y: number; zoom_milli: number } | null = null;
  private active = false;
  private retired = false;
  private launched = false;
  private generation = 0;
  private reads = 0;
  private listing = 0;
  private stop: (() => void) | null = null;
  private invalidation: ReturnType<typeof setTimeout> | undefined;
  private timer: ReturnType<typeof setTimeout> | undefined;
  private writing: Promise<boolean> | null = null;
  private checkpointRetries = 0;
  private readonly removeCloseTask: () => void;
  constructor(profile: string, space: string, desk: string | null = null) {
    this.profile = profile;
    this.space = space;
    this.desk = desk;
    this.selected = desk;
    this.words = desk
      ? composerFor(profile, space, (request) => this.call(request, true))
      : new WorkComposer(profile, space, (request) => this.call(request));
    this.removeCloseTask = registerCloseTask(async () => {
      if (this.retired) return true;
      if (!(await this.flushComposer())) return this.retired;
      if (this.writing) await this.writing;
      if (this.retired) return true;
      if (this.pending && !(await this.retry())) return this.retired;
      const saved = await this.flushView();
      return this.retired || saved;
    });
  }
  get composer() {
    return this.words.text;
  }
  set composer(text: string) {
    this.words.set(text);
  }
  get composerFailure() {
    return this.words.failure;
  }
  flushComposer() {
    return this.words.flush();
  }
  prepareComposer() {
    return this.words.prepare();
  }
  clearComposer(submitted: ComposerSubmission) {
    return this.words.clear(submitted);
  }
  /** A confirmed scope deletion retires every document-owned draft and listener. */
  retire() {
    if (this.retired) return;
    this.retired = true;
    this.words.forget();
    this.stopObserving();
    this.pending = null;
    this.viewDraft = null;
    this.camera = null;
    this.objectiveSubmission = null;
    this.objectiveToAttach = null;
    this.snapshot = null;
    this.works = [];
    this.selected = null;
    this.remoteView = null;
    this.running = null;
    this.next = null;
    this.failure = null;
    this.delivery = "ready";
    this.removeCloseTask();
  }
  resolveComposer(mode: "retry" | "load" | "replace") {
    return this.words.resolve(mode);
  }
  get disposable() {
    return (
      this.retired ||
      (this.words.disposable &&
        !this.active &&
        !this.pending &&
        !this.viewDraft &&
        !this.writing &&
        !this.objectiveToAttach)
    );
  }
  async start(defaultTitle: string) {
    if (this.retired || this.active) return;
    this.active = true;
    if (this.desk) this.loading = true;
    const generation = ++this.generation;
    const refresh = () => {
      clearTimeout(this.invalidation);
      this.invalidation = setTimeout(() => {
        if (this.active && generation === this.generation) {
          if (!this.desk) void this.reload();
          void this.refresh();
        }
      }, 80);
    };
    const stop = await events.workEnvironmentChanged.listen(({ payload }) => {
      if (payload.profile === this.profile && (!this.desk || payload.environment === this.desk))
        refresh();
    });
    if (!this.active || generation !== this.generation) {
      stop();
      return;
    }
    if (typeof window !== "undefined") window.addEventListener("focus", refresh);
    this.stop = () => {
      stop();
      if (typeof window !== "undefined") window.removeEventListener("focus", refresh);
    };
    if (this.pending) await this.retry();
    if (!this.active || generation !== this.generation || this.pending) return;
    if (this.desk) {
      await this.refresh();
      return;
    }
    const listed = await this.reload();
    if (!this.active || generation !== this.generation || !listed) return;
    // The first visit after launch starts on a clean work; an empty one is reused.
    const launch = !this.launched;
    this.launched = true;
    const last =
      this.selected ??
      this.works
        .filter((work) => work.lifecycle === "active")
        .sort((a, b) => Number(b.touched_ms) - Number(a.touched_ms))[0]?.id;
    if (!last) {
      await this.create(defaultTitle);
      return;
    }
    const opened = await this.open(last);
    if (
      launch &&
      opened &&
      this.snapshot?.lifecycle === "active" &&
      this.snapshot.elements.length > 0
    )
      await this.create(defaultTitle);
  }
  /** Shows `id` when the canvas opens next, or at once while it is open. */
  show(id: string) {
    if (this.retired || this.desk) return;
    this.selected = id;
    this.launched = true;
    if (this.active) void this.open(id);
  }
  stopObserving() {
    this.active = false;
    ++this.generation;
    ++this.reads;
    ++this.listing;
    clearTimeout(this.timer);
    clearTimeout(this.invalidation);
    this.stop?.();
    this.stop = null;
    if (!this.retired) {
      this.draftCamera();
      void this.flushView();
    }
    if (this.desk) {
      this.snapshot = null;
      this.remoteView = null;
    }
    this.loading = false;
  }
  dispose() {
    if (this.retired) return;
    this.stopObserving();
    void this.flushComposer();
    this.removeCloseTask();
  }
  private async call(request: WorkEnvironmentCall, composer = false): Promise<WorkReplyV1> {
    if (this.retired && !composer) return { kind: "error", error: "unavailable" };
    try {
      const result = await observe(
        Promise.resolve().then(() =>
          this.retired && !composer
            ? null
            : commands.workCall(this.profile, { kind: "environment", version: 1, request }),
        ),
        9000,
      );
      if (
        (this.retired && !composer) ||
        result.state !== "received" ||
        !result.value ||
        result.value.version !== 1 ||
        result.value.profile !== this.profile
      )
        return { kind: "error", error: "outcome_unknown" };
      return result.value.reply;
    } catch {
      return { kind: "error", error: "outcome_unknown" };
    }
  }
  private admit(snapshot: WorkEnvironmentSnapshot, id?: string): boolean {
    if (
      this.retired ||
      snapshot.version !== 1 ||
      snapshot.profile !== this.profile ||
      snapshot.space !== this.space ||
      (id && snapshot.id !== id) ||
      (this.desk && (snapshot.id !== this.desk || snapshot.lifecycle !== "active")) ||
      !validRevision(snapshot.revision) ||
      !validRevision(snapshot.view.revision) ||
      snapshot.elements.length > 500 ||
      snapshot.areas.length > 64
    )
      return false;
    const current = this.snapshot;
    if (
      current?.id === snapshot.id &&
      (BigInt(snapshot.revision) < BigInt(current.revision) ||
        BigInt(snapshot.view.revision) < BigInt(current.view.revision))
    )
      return false;
    if (
      current?.id === snapshot.id &&
      current.view.revision !== snapshot.view.revision &&
      !this.viewDraft &&
      !this.pending
    )
      this.publishRemoteView(snapshot.view);
    if (!this.desk || this.active) this.snapshot = snapshot;
    this.selected = snapshot.id;
    if (this.desk) return true;
    const known = this.works.find((work) => work.id === snapshot.id);
    // What only the list says (its runs, when the desk was opened, the desk's
    // searches and pages) is kept from the last list until the change event
    // reads it again. A work not listed yet says none of it, and is never
    // taken for an empty one, since its desk may hold searches.
    this.works = [
      {
        name: null,
        requests: [],
        touched_ms: "0",
        opened_ms: "0",
        searches: 0,
        pages: 0,
        pictures: 0,
        ...known,
        id: snapshot.id,
        space: snapshot.space,
        title: snapshot.title,
        lifecycle: snapshot.lifecycle,
        revision: snapshot.revision,
        empty:
          !!known &&
          !snapshot.elements.length &&
          !snapshot.areas.length &&
          known.searches === 0 &&
          known.pages === 0,
      },
      ...this.works.filter((work) => work.id !== snapshot.id),
    ].slice(0, 256);
    return true;
  }
  /** Every work of the Space, page by page, so the list and its search see them all. */
  async reload(): Promise<boolean> {
    const request = ++this.listing;
    const works: WorkEnvironmentSummary[] = [];
    let after: string | null = null;
    let selected: string | null = null;
    for (let page = 0; page < 8; page++) {
      const reply = await this.call({ kind: "list", space: this.space, after, limit: 32 });
      if (!this.active || request !== this.listing) return false;
      if (
        reply.kind !== "environment" ||
        reply.reply.kind !== "page" ||
        !reply.reply.works.every((work) => work.space === this.space)
      ) {
        this.failure = reply.kind === "error" ? reply.error : "outcome_unknown";
        return false;
      }
      works.push(...reply.reply.works);
      selected ??= reply.reply.selected;
      after = reply.reply.next;
      if (!after) break;
    }
    this.works = [...new SvelteMap(works.map((work) => [work.id, work])).values()].slice(0, 256);
    this.next = after;
    if (!this.selected) this.selected = selected;
    return true;
  }
  /** The one untouched work still carrying its first name, if there is one. */
  private draft(title: string) {
    return this.works.find(
      (work) => work.lifecycle === "active" && work.empty && work.title === title,
    );
  }
  async open(id: string): Promise<boolean> {
    if (this.desk || this.pending || !(await this.flushView())) return false;
    const request = ++this.reads;
    this.loading = true;
    const reply = await this.call({ kind: "open", id });
    if (!this.active || request !== this.reads) return false;
    this.loading = false;
    if (
      reply.kind === "environment" &&
      reply.reply.kind === "snapshot" &&
      this.admit(reply.reply.snapshot, id)
    ) {
      this.failure = null;
      this.delivery = "ready";
      return true;
    }
    this.failure = reply.kind === "error" ? reply.error : "outcome_unknown";
    return false;
  }
  async refresh(): Promise<boolean> {
    const id = this.selected;
    if (!id || this.pending) return false;
    const request = ++this.reads;
    const reply = await this.call({ kind: this.desk ? "read_selected" : "read", id });
    if (!this.active || request !== this.reads) return false;
    this.loading = false;
    if (
      reply.kind === "environment" &&
      reply.reply.kind === "snapshot" &&
      this.admit(reply.reply.snapshot, id)
    ) {
      if (!this.viewDraft) {
        this.delivery = "ready";
        this.failure = null;
      } else if (this.delivery === "rejected") {
        this.delivery = "ready";
        this.scheduleView();
      }
      return true;
    }
    this.failure = reply.kind === "error" ? reply.error : "outcome_unknown";
    return false;
  }
  async discardView() {
    if (this.pending || this.writing) return false;
    this.viewDraft = null;
    this.delivery = "ready";
    const okay = await this.refresh();
    if (okay && this.snapshot) this.publishRemoteView(this.snapshot.view);
    return okay;
  }
  private publishRemoteView(view: WorkEnvironmentView) {
    const camera = this.camera?.id === this.snapshot?.id ? this.camera : null;
    this.remoteView = {
      sequence: ++this.remoteSequence,
      view: camera ? { ...view, x: camera.x, y: camera.y, zoom_milli: camera.zoom_milli } : view,
    };
  }
  /** A new work: the one untouched draft when there is one, so empty works never pile up. */
  async create(title: string) {
    if (this.desk || !(await this.flushView())) return false;
    const draft = this.draft(title);
    if (draft) return draft.id === this.snapshot?.id || this.open(draft.id);
    return this.mutate({ kind: "create", space: this.space, title });
  }
  /** Rename or archive a Work from the list: it is opened first, since an edit applies to the open one. */
  async editWork(
    id: string,
    edit: Extract<WorkEnvironmentEdit, { kind: "rename" | "set_lifecycle" }>,
  ) {
    if (this.snapshot?.id !== id && !(await this.open(id))) return false;
    return this.edit(edit);
  }
  async edit(edit: WorkEnvironmentEdit) {
    if (!(await this.flushView()) || !this.snapshot || (this.desk && !this.observing)) return false;
    return this.mutate({
      kind: "edit",
      id: this.snapshot.id,
      expected: this.snapshot.revision,
      edit,
    });
  }
  private mutate(intent: WorkEnvironmentIntent) {
    if (this.retired || this.pending || this.writing) return Promise.resolve(false);
    this.pending = { kind: "command", command: commandId(), intent };
    return this.retry();
  }
  retry(): Promise<boolean> {
    if (this.retired) return Promise.resolve(false);
    if (this.writing) return this.writing;
    const pending = this.pending;
    if (!pending) return Promise.resolve(true);
    this.delivery = "pending";
    const task = this.settle(pending);
    this.writing = task;
    void task.finally(() => {
      if (this.writing === task) this.writing = null;
    });
    return task;
  }
  private async settle(pending: Pending): Promise<boolean> {
    const reply = await this.call(pending);
    if (this.retired || this.pending !== pending) return false;
    if (
      pending.kind === "checkpoint" &&
      reply.kind === "environment" &&
      reply.reply.kind === "checkpointed"
    ) {
      const receipt = reply.reply;
      if (
        receipt.expected === pending.expected &&
        validRevision(receipt.expected) &&
        validRevision(receipt.applied_view_revision) &&
        validRevision(receipt.snapshot.view.revision) &&
        BigInt(receipt.applied_view_revision) === BigInt(receipt.expected) + 1n &&
        BigInt(receipt.snapshot.view.revision) >= BigInt(receipt.applied_view_revision) &&
        this.admit(receipt.snapshot, pending.id)
      ) {
        const draft = this.viewDraft;
        const advanced = receipt.snapshot.view.revision !== receipt.applied_view_revision;
        this.pending = null;
        if (draft?.view === pending.view) {
          this.viewDraft = null;
          if (advanced) this.publishRemoteView(receipt.snapshot.view);
        } else if (draft?.id === pending.id) {
          // New local gestures were based on this checkpoint. A later remote view
          // cannot be silently replaced merely because its earlier receipt replayed.
          this.viewDraft = {
            ...draft,
            expected: receipt.applied_view_revision,
            view: { ...draft.view, revision: receipt.applied_view_revision },
            base: { ...pending.view, revision: receipt.applied_view_revision },
          };
          if (advanced) {
            this.delivery = "conflict";
            this.failure = "conflict";
            void this.rebaseArrangement();
            return true;
          }
        }
        this.delivery = "ready";
        this.failure = null;
        this.checkpointRetries = 0;
        this.rebases = 0;
        this.scheduleView();
        return true;
      }
    }
    if (
      pending.kind === "command" &&
      reply.kind === "environment" &&
      reply.reply.kind === "applied" &&
      reply.reply.command === pending.command &&
      validRevision(reply.reply.applied_revision) &&
      validRevision(reply.reply.applied_view_revision) &&
      validRevision(reply.reply.snapshot.revision) &&
      validRevision(reply.reply.snapshot.view.revision) &&
      BigInt(reply.reply.applied_revision) <= BigInt(reply.reply.snapshot.revision) &&
      BigInt(reply.reply.applied_view_revision) <= BigInt(reply.reply.snapshot.view.revision) &&
      this.admit(
        reply.reply.snapshot,
        pending.intent.kind === "create" ? undefined : pending.intent.id,
      )
    ) {
      this.pending = null;
      if (this.viewDraft && this.viewDraft.expected !== reply.reply.snapshot.view.revision) {
        this.delivery = "conflict";
        this.failure = "conflict";
      } else {
        this.delivery = "ready";
        this.failure = null;
        this.scheduleView();
      }
      return true;
    }
    const error = reply.kind === "error" ? reply.error : "outcome_unknown";
    this.failure = error;
    this.delivery =
      error === "conflict" ? "conflict" : error === "outcome_unknown" ? "unknown" : "rejected";
    if (this.delivery !== "unknown") this.pending = null;
    if (pending.kind === "checkpoint" && this.delivery === "rejected") this.releaseDraft(error);
    if (pending.kind === "checkpoint" && this.delivery === "conflict") this.rebaseCamera(pending);
    return false;
  }
  /** A desk's camera refused only for a stale revision is held and written again on the latest. */
  private rebaseCamera(pending: Extract<Pending, { kind: "checkpoint" }>) {
    const draft = this.viewDraft;
    const snapshot = this.snapshot;
    if (!this.desk || !draft || !snapshot) return;
    if (draft.view !== pending.view || arranged(snapshot.view, draft.view)) {
      void this.rebaseArrangement();
      return;
    }
    const { x, y, zoom_milli } = draft.view;
    this.viewDraft = null;
    this.camera = { id: draft.id, x, y, zoom_milli };
    this.delivery = "ready";
    this.failure = null;
    if (this.active) void this.refresh().then((read) => read && this.flushView());
  }
  /**
   * A desk's arrangement refused because something else moved the desk on is
   * read again and the person's own changes are laid over the latest. Only a
   * thing both changed differently stays a conflict for the person to settle.
   */
  private async rebaseArrangement() {
    if (!this.desk || this.rebasing || !this.viewDraft || this.rebases >= 3) return;
    this.rebases += 1;
    this.rebasing = true;
    this.delivery = "pending";
    this.failure = null;
    if (this.writing) await this.writing;
    const read = this.active && (await this.refresh());
    this.rebasing = false;
    const draft = this.viewDraft;
    const latest = this.snapshot;
    const merged =
      read && draft && latest?.id === draft.id
        ? mergeView(draft.base, draft.view, latest.view)
        : null;
    if (this.retired) return;
    if (!merged || !latest) {
      if (this.viewDraft) {
        this.delivery = "conflict";
        this.failure = "conflict";
      }
      return;
    }
    const revision = latest.view.revision;
    this.viewDraft = {
      id: latest.id,
      expected: revision,
      base: latest.view,
      view: { ...merged, revision },
    };
    this.delivery = "ready";
    void this.flushView();
  }
  /** A refused arrangement save never holds the person: a busy refusal is
   * retried briefly, then the saved arrangement stands and is re-read. */
  private releaseDraft(error: string) {
    const busy = error === "capacity" || error === "unavailable";
    if (busy && this.checkpointRetries < 2) {
      this.checkpointRetries += 1;
      this.delivery = "ready";
      this.failure = null;
      clearTimeout(this.timer);
      this.timer = setTimeout(() => {
        void this.flushView();
      }, 1500);
      return;
    }
    this.checkpointRetries = 0;
    this.viewDraft = null;
    if (this.active) void this.refresh();
  }
  private scheduleView() {
    clearTimeout(this.timer);
    if (this.active && this.delivery === "ready" && this.viewDraft)
      this.timer = setTimeout(() => {
        void this.flushView();
      }, 1200);
  }
  /**
   * Where things stand is saved once the hands have been still a moment; where
   * the person is looking only rides along with the next write, or is saved as
   * the Work is left, so panning never writes.
   */
  checkpoint(view: WorkEnvironmentView) {
    if (this.retired) return;
    const snapshot = this.snapshot;
    if (!snapshot || snapshot.lifecycle !== "active") return;
    const drafted = this.viewDraft?.id === snapshot.id;
    if (!drafted && !arranged(snapshot.view, view)) {
      this.camera = { id: snapshot.id, x: view.x, y: view.y, zoom_milli: view.zoom_milli };
      return;
    }
    const expected = drafted ? this.viewDraft!.expected : snapshot.view.revision;
    const base = drafted ? this.viewDraft!.base : snapshot.view;
    this.camera = null;
    this.viewDraft = { id: snapshot.id, expected, base, view: { ...view, revision: expected } };
    this.scheduleView();
  }
  /** A held camera becomes a write against the latest saved arrangement. */
  private draftCamera() {
    const camera = this.camera;
    const snapshot = this.snapshot;
    this.camera = null;
    if (!camera || this.viewDraft || snapshot?.id !== camera.id || snapshot.lifecycle !== "active")
      return;
    const { x, y, zoom_milli } = snapshot.view;
    if (x === camera.x && y === camera.y && zoom_milli === camera.zoom_milli) return;
    const expected = snapshot.view.revision;
    this.viewDraft = {
      id: snapshot.id,
      expected,
      base: snapshot.view,
      view: {
        ...snapshot.view,
        revision: expected,
        x: camera.x,
        y: camera.y,
        zoom_milli: camera.zoom_milli,
      },
    };
  }
  async flushView(): Promise<boolean> {
    clearTimeout(this.timer);
    if (this.retired || this.rebasing) return false;
    if (this.writing && !(await this.writing)) return false;
    if (this.retired) return false;
    if (this.pending) return false;
    this.draftCamera();
    const draft = this.viewDraft;
    if (!draft) return true;
    if (this.delivery === "conflict" || this.delivery === "unknown") return false;
    this.pending = { kind: "checkpoint", id: draft.id, expected: draft.expected, view: draft.view };
    const okay = await this.retry();
    if (okay && this.viewDraft && this.viewDraft !== draft && this.delivery === "ready")
      return this.flushView();
    return !this.viewDraft && (okay || this.delivery === "rejected");
  }
}
type Keyed<T> = Map<string, T>;
const placementKey = (p: WorkEnvironmentView["placements"][number]) =>
  [p.element, p.x, p.y, p.width, p.height, p.revision ?? 0].join();
const areaKey = (a: NonNullable<WorkEnvironmentView["areas"]>[number]) =>
  [a.area, a.x, a.y, a.width, a.height].join();
const focusKey = (focus: WorkEnvironmentView["focus"]) =>
  focus ? `${focus.kind}:${focus.kind === "area" ? focus.area : focus.element}` : "";

/** Lays what changed from `base` to `mine` over `theirs`, keyed by `id`; null when both changed one thing differently. */
function mergeList<T>(
  base: readonly T[],
  mine: readonly T[],
  theirs: readonly T[],
  id: (item: T) => string,
  key: (item: T) => string,
): T[] | null {
  const index = (list: readonly T[]): Keyed<T> => new Map(list.map((item) => [id(item), item]));
  const [b, m, t] = [index(base), index(mine), index(theirs)];
  const same = (x: T | undefined, y: T | undefined) =>
    x === undefined || y === undefined ? x === y : key(x) === key(y);
  const changes: [string, T | undefined][] = [];
  for (const name of new Set([...b.keys(), ...m.keys()])) {
    const before = b.get(name);
    const after = m.get(name);
    if (same(before, after)) continue;
    const remote = t.get(name);
    if (!same(remote, before) && !same(remote, after)) return null;
    changes.push([name, after]);
  }
  const taken = new Map(changes);
  const kept = theirs.flatMap((item) => {
    const name = id(item);
    if (!taken.has(name)) return [item];
    const mineNow = taken.get(name);
    return mineNow === undefined ? [] : [mineNow];
  });
  const added = [...taken].flatMap(([name, item]) => (item && !t.has(name) ? [item] : []));
  return [...kept, ...added];
}

/** The person's arrangement from `base` to `mine`, made again on `theirs`; null on a true collision. */
export function mergeView(
  base: WorkEnvironmentView,
  mine: WorkEnvironmentView,
  theirs: WorkEnvironmentView,
): WorkEnvironmentView | null {
  const placements = mergeList(
    base.placements,
    mine.placements,
    theirs.placements,
    (p) => p.element,
    placementKey,
  );
  const areas = mergeList(
    base.areas ?? [],
    mine.areas ?? [],
    theirs.areas ?? [],
    (a) => a.area,
    areaKey,
  );
  if (!placements || !areas) return null;
  const [was, now, remote] = [focusKey(base.focus), focusKey(mine.focus), focusKey(theirs.focus)];
  if (was !== now && remote !== was && remote !== now) return null;
  return {
    ...theirs,
    x: mine.x,
    y: mine.y,
    zoom_milli: mine.zoom_milli,
    placements,
    areas,
    focus: was === now ? (theirs.focus ?? null) : (mine.focus ?? null),
  };
}

function arranged(before: WorkEnvironmentView, after: WorkEnvironmentView) {
  return (
    JSON.stringify([before.placements, before.areas ?? []]) !==
    JSON.stringify([after.placements, after.areas ?? []])
  );
}
const composers = new SvelteMap<string, { profile: string; space: string; words: WorkComposer }>();
function composerFor(
  profile: string,
  space: string,
  call: (request: WorkEnvironmentCall) => Promise<WorkReplyV1>,
) {
  const key = JSON.stringify([profile, space]);
  const existing = composers.get(key);
  if (existing) return existing.words;
  const words = new WorkComposer(profile, space, call);
  if (composers.size >= 16) {
    const unused = [...composers].find(([, entry]) => entry.words.disposable);
    if (unused) composers.delete(unused[0]);
  }
  if (composers.size < 16) composers.set(key, { profile, space, words });
  return words;
}
const sessions = new SvelteMap<string, WorkEnvironmentSession>();
// A deleted profile or space takes the words in its ask bar with it.
onDraftsForgotten((profile, space) => {
  for (const [key, entry] of composers)
    if (entry.profile === profile && (space === undefined || entry.space === space)) {
      entry.words.forget();
      composers.delete(key);
    }
  for (const [key, session] of sessions)
    if (session.profile === profile && (space === undefined || session.space === space)) {
      session.retire();
      sessions.delete(key);
    }
});
export function environmentSession(
  profile: string,
  space: string,
  desk: string | null = null,
): WorkEnvironmentSession | null {
  const key = JSON.stringify([profile, space, desk]);
  const existing = sessions.get(key);
  if (existing) return existing;
  if (sessions.size >= 16) {
    const candidate = [...sessions].find(([, session]) => session.disposable);
    if (!candidate) return null;
    candidate[1].dispose();
    sessions.delete(candidate[0]);
  }
  const session = new WorkEnvironmentSession(profile, space, desk);
  sessions.set(key, session);
  return session;
}
