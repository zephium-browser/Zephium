import { SvelteSet } from "svelte/reactivity";
import type {
  AutomationDraft,
  AutomationRefusal,
  AutomationResult,
  AutomationRun_Serialize as AutomationRun,
  Automation_Serialize as Automation,
  SystemChanged,
  SystemTopicV1,
} from "$shared/ipc/bindings";
import { events } from "$shared/ipc/native-events";
import { InboxSession } from "$domain/inbox";
import { automationCall, type AutomationReply } from "./transport";

export type { Automation, AutomationRun };
export type AutomationState = "on" | "paused" | "running" | "waiting";
/** How a write settled. `outcome_unknown` is a reply never seen: it may have landed. */
export type Written =
  | { ok: true; automation: Automation }
  | { ok: true; run: AutomationRun }
  | { ok: true; deleted: true }
  | { ok: false; refusal: AutomationRefusal };

const MAX_PAGES = 3;
const DECIMAL = /^\d{1,16}$/u;

const isObject = (value: unknown): value is Record<string, unknown> =>
  typeof value === "object" && value !== null;
const validAutomation = (value: unknown): value is Automation =>
  isObject(value) &&
  typeof value.id === "string" &&
  typeof value.revision === "number" &&
  isObject(value.draft) &&
  typeof value.draft.name === "string" &&
  isObject(value.draft.trigger) &&
  isObject(value.draft.recipe);
const validRun = (value: unknown): value is AutomationRun =>
  isObject(value) &&
  typeof value.id === "string" &&
  typeof value.automation === "string" &&
  typeof value.status === "string" &&
  typeof value.started_at === "string" &&
  isObject(value.summary);

function watch(
  profile: string,
  topics: readonly SystemTopicV1[],
  changed: (change: SystemChanged) => void,
) {
  return events.systemChanged.listen(({ payload }) => {
    if (!isObject(payload) || payload.profile !== profile || !Array.isArray(payload.topics)) return;
    if (topics.some((topic) => payload.topics.includes(topic))) changed(payload);
  });
}

/** One read at a time; asked again meanwhile, it reads once more afterwards. */
function coalesce(read: () => Promise<void>): () => Promise<void> {
  let running: Promise<void> | null = null;
  let again = false;
  return () => {
    if (running) {
      again = true;
      return running;
    }
    running = (async () => {
      do {
        again = false;
        await read();
      } while (again);
    })().finally(() => (running = null));
    return running;
  };
}

const refusedBy = (reply: AutomationReply): Written => ({
  ok: false,
  refusal: reply.kind === "error" ? reply.error : "unavailable",
});

/**
 * The automations waiting on the person, as the needs-you source holds them: Inbox
 * decisions whose reason is an automation's run. Read only while something shows them.
 */
export class AutomationNeeds {
  readonly profile: string;
  #inbox = $state.raw<InboxSession | null>(null);

  constructor(profile: string) {
    this.profile = profile;
    this.#inbox = new InboxSession(profile, "needs_you");
  }

  ids: readonly string[] = $derived(
    (this.#inbox?.items ?? []).flatMap((item) =>
      item.reason?.kind === "automation_run" ? [item.reason.automation] : [],
    ),
  );

  start = () => this.#inbox?.start() ?? Promise.resolve();
  dispose = () => this.#inbox?.dispose();
}

/**
 * One area's automations as Rust keeps them, each with its newest run, read again when
 * native says automations changed. A write names the revision it was made against; nothing
 * shows as saved, paused or deleted until Rust's reply or its next list says so.
 */
export class AutomationsSession {
  readonly profile: string;
  readonly area: string;
  readonly needs: AutomationNeeds;
  items = $state.raw<Automation[]>([]);
  ready = $state(false);
  error = $state<AutomationRefusal | null>(null);
  #latest = $state.raw<Readonly<Record<string, AutomationRun | null>>>({});
  #next = $state.raw<Readonly<Record<string, number | null>>>({});
  #pending = new SvelteSet<string>();
  #generation = 0;
  #active = false;
  #stop: (() => void) | null = null;

  constructor(profile: string, area: string) {
    this.profile = profile;
    this.area = area;
    this.needs = new AutomationNeeds(profile);
  }

  find(id: string): Automation | undefined {
    return this.items.find((one) => one.id === id);
  }

  latest(id: string): AutomationRun | null {
    return this.#latest[id] ?? null;
  }

  /** When Rust runs it next, in ms since the epoch; undefined when its list did not say. */
  nextRun(id: string): number | null | undefined {
    return id in this.#next ? (this.#next[id] ?? null) : undefined;
  }

  /** A write to it is on its way. */
  pending(id: string): boolean {
    return this.#pending.has(id);
  }

  state(automation: Automation): AutomationState {
    const status = this.latest(automation.id)?.status;
    if (status === "waiting_on_you" || this.needs.ids.includes(automation.id)) return "waiting";
    if (status === "running" || status === "queued") return "running";
    return automation.draft.enabled ? "on" : "paused";
  }

  async start(): Promise<void> {
    if (this.#active) return;
    this.#active = true;
    const stop = await watch(this.profile, ["automations"], () => void this.refresh());
    if (!this.#active) return stop();
    this.#stop = stop;
    void this.needs.start();
    await this.refresh();
  }

  refresh = coalesce(() => this.#read());

  async #read() {
    if (!this.#active) return;
    const generation = ++this.#generation;
    const items: Automation[] = [];
    const latest: Record<string, AutomationRun | null> = {};
    const next: Record<string, number | null> = {};
    let after: string | null = null;
    for (let page = 0; page < MAX_PAGES; page++) {
      const reply = await automationCall(this.profile, this.area, { kind: "list", after });
      if (generation !== this.#generation || !this.#active) return;
      if (reply.kind !== "list" || !Array.isArray(reply.items)) {
        this.error = reply.kind === "error" ? reply.error : "unavailable";
        this.ready = true;
        return;
      }
      const listed = reply.items.filter(validAutomation);
      items.push(...listed);
      // Each automation's newest run and next run come with the list, so no run is read here.
      const times: unknown[] = Array.isArray(reply.times) ? reply.times : [];
      for (const time of times) {
        if (!isObject(time) || typeof time.automation !== "string") continue;
        if (!listed.some((one) => one.id === time.automation)) continue;
        latest[time.automation] = validRun(time.last_run) ? time.last_run : null;
        next[time.automation] =
          typeof time.next_run === "string" && DECIMAL.test(time.next_run)
            ? Number(time.next_run)
            : null;
      }
      after = typeof reply.next === "string" ? reply.next : null;
      if (!after) break;
    }
    this.error = null;
    this.items = items;
    this.#latest = latest;
    this.#next = next;
    this.ready = true;
  }

  async #write(id: string | null, send: () => Promise<AutomationReply>): Promise<Written> {
    if (id && this.#pending.has(id)) return { ok: false, refusal: "conflict" };
    if (id) this.#pending.add(id);
    try {
      const reply = await send();
      if (reply.kind === "saved" && validAutomation(reply.automation))
        return { ok: true, automation: reply.automation };
      if (reply.kind === "run" && validRun(reply.run)) return { ok: true, run: reply.run };
      if (reply.kind === "deleted") return { ok: true, deleted: true };
      return refusedBy(reply);
    } finally {
      if (id) this.#pending.delete(id);
      void this.refresh();
    }
  }

  create(draft: AutomationDraft): Promise<Written> {
    return this.#write(null, () =>
      automationCall(this.profile, this.area, { kind: "create", draft }),
    );
  }

  update(automation: Automation, draft: AutomationDraft): Promise<Written> {
    const { id, revision } = automation;
    return this.#write(id, () =>
      automationCall(this.profile, this.area, { kind: "update", id, revision, draft }),
    );
  }

  setEnabled(automation: Automation, enabled: boolean): Promise<Written> {
    const { id, revision } = automation;
    return this.#write(id, () =>
      automationCall(this.profile, this.area, { kind: "set_enabled", id, revision, enabled }),
    );
  }

  remove(automation: Automation): Promise<Written> {
    const { id, revision } = automation;
    return this.#write(id, () =>
      automationCall(this.profile, this.area, { kind: "delete", id, revision }),
    );
  }

  runNow(automation: Automation): Promise<Written> {
    const { id } = automation;
    return this.#write(id, () => automationCall(this.profile, this.area, { kind: "run_now", id }));
  }

  dispose() {
    this.#active = false;
    this.#generation++;
    this.#stop?.();
    this.#stop = null;
    this.needs.dispose();
  }
}

/** One automation's living result and its run history, newest first, kept current. */
export class AutomationHistory {
  readonly profile: string;
  readonly area: string;
  readonly id: string;
  runs = $state.raw<AutomationRun[]>([]);
  result = $state.raw<AutomationResult | null>(null);
  ready = $state(false);
  error = $state<AutomationRefusal | null>(null);
  loading = $state(false);
  #next = $state<string | null>(null);
  #generation = 0;
  #active = false;
  #stop: (() => void) | null = null;

  constructor(profile: string, area: string, id: string) {
    this.profile = profile;
    this.area = area;
    this.id = id;
  }

  get more(): boolean {
    return this.#next !== null;
  }

  async start(): Promise<void> {
    if (this.#active) return;
    this.#active = true;
    const stop = await watch(this.profile, ["automations"], () => void this.refresh());
    if (!this.#active) return stop();
    this.#stop = stop;
    await this.refresh();
  }

  refresh = coalesce(() => this.#read());

  async #read() {
    if (!this.#active) return;
    const generation = ++this.#generation;
    this.loading = true;
    const [runs, result] = await Promise.all([
      automationCall(this.profile, this.area, { kind: "runs", id: this.id, before: null }),
      automationCall(this.profile, this.area, { kind: "result", id: this.id, version: null }),
    ]);
    if (generation !== this.#generation || !this.#active) return;
    this.loading = false;
    this.ready = true;
    if (runs.kind !== "runs" || !Array.isArray(runs.items)) {
      this.error = runs.kind === "error" ? runs.error : "unavailable";
      return;
    }
    this.error = null;
    this.runs = runs.items.filter(validRun);
    this.#next = typeof runs.next === "string" ? runs.next : null;
    if (result.kind === "result")
      this.result =
        isObject(result.value) && typeof result.value.text === "string" ? result.value : null;
  }

  async loadMore(): Promise<void> {
    const before = this.#next;
    if (!this.#active || before === null || this.loading) return;
    const generation = ++this.#generation;
    this.loading = true;
    const reply = await automationCall(this.profile, this.area, {
      kind: "runs",
      id: this.id,
      before,
    });
    if (generation !== this.#generation || !this.#active) return;
    this.loading = false;
    if (reply.kind !== "runs" || !Array.isArray(reply.items)) {
      this.error = reply.kind === "error" ? reply.error : "unavailable";
      return;
    }
    const shown = this.runs;
    this.runs = [
      ...shown,
      ...reply.items.filter((run) => validRun(run) && !shown.some((one) => one.id === run.id)),
    ];
    this.#next = typeof reply.next === "string" ? reply.next : null;
  }

  dispose() {
    this.#active = false;
    this.#generation++;
    this.#stop?.();
    this.#stop = null;
  }
}
