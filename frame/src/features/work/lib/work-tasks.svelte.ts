import { SvelteSet } from "svelte/reactivity";
import type { ResourceSummary_Serialize as ResourceSummary } from "$shared/ipc/bindings";
import { events } from "$shared/ipc/native-events";
import type { ResourceCall, ResourceDraft, ResourceResponse } from "$shared/ipc/resource-wire";
import { resourceCall } from "$domain/resources";
import type { TaskContext } from "$domain/tasks";
import type { ArtifactView, DocumentNodeView, PlanStep } from "$shared/ui/data/Artifact";

/** A result's plan as tasks would carry it: one title per step, in order. */
export type StepPlan = {
  /** The result card the steps stand beside. */
  result: string;
  /** The lane's Work, written to the task's reserved `work` field. */
  work: string;
  steps: { title: string; detail: string; context: TaskContext | null }[];
};

export const workTasksKey = Symbol("work-tasks");
/** As Rust bounds a title. */
const TITLE_LIMIT = 256;
const WEB = /^https?:\/\//iu;

const taskTitle = (text: string) => text.replace(/\s+/gu, " ").trim().slice(0, TITLE_LIMIT).trim();
/** The manual position keeps the plan's order: fixed-width keys, as the board writes them. */
const position = (index: number) => String(1_000_000_000 + index * 65_536).padStart(12, "0");
const loose = (text: string) => text.replace(/\s+/gu, " ").trim().toLowerCase();

function plain(node: DocumentNodeView): string {
  if (node.type === "text") return node.text ?? "";
  return (node.content ?? []).map(plain).join(" ");
}
function firstLink(node: DocumentNodeView): string | null {
  for (const mark of node.marks ?? []) {
    const href = mark.type === "link" ? mark.attrs?.href : null;
    if (href && WEB.test(href)) return href;
  }
  for (const child of node.content ?? []) {
    const href = firstLink(child);
    if (href) return href;
  }
  return null;
}
/** The page a written step links to, found by its words in the formatted document. */
function stepLink(view: ArtifactView, text: string): string | null {
  const root = view.content.kind === "document" ? view.content.formatted?.document : null;
  const words = loose(text).slice(0, 40);
  if (!root || !words) return null;
  const blocks: DocumentNodeView[] = [];
  const walk = (node: DocumentNodeView) => {
    if (node.type === "listItem" || node.type === "heading" || node.type === "paragraph")
      blocks.push(node);
    else for (const child of node.content ?? []) walk(child);
  };
  walk(root);
  const block = blocks.find((node) => loose(plain(node)).includes(words));
  return block ? firstLink(block) : null;
}

/** A step's context: the page it links to, else the first page its result cites. */
export function stepPlan(
  result: string,
  work: string,
  view: ArtifactView,
  steps: readonly PlanStep[],
): StepPlan {
  const cited = view.evidence.find((entry) => entry.url && WEB.test(entry.url));
  const fallback = cited?.url ? { url: cited.url, title: cited.label || view.title } : null;
  return {
    result,
    work,
    steps: steps.flatMap((step) => {
      const title = taskTitle(step.text);
      if (!title) return [];
      const href = stepLink(view, step.text);
      const label = view.evidence.find((entry) => entry.url === href)?.label;
      return [
        {
          title,
          detail: (step.detail ?? "").slice(0, 4096),
          context: href ? { url: href, title: (label || title).slice(0, 256) } : fallback,
        },
      ];
    }),
  };
}

/** A step's task as the plan draws it. */
export type StepTask = { id: string; title: string; completed: boolean };

const PAGE = 100;
/** A few pages cover a working list; a lane's tasks may sit past the first. */
const MAX_READ = 500;
const REFRESH_MS = 100;

const madeHere = (summary: ResourceSummary) =>
  typeof summary.origin === "object" && summary.origin !== null && "agent" in summary.origin;

/**
 * A plan's steps as the person's tasks. Tasks are made only when asked, one per
 * step, through the resource boundary; what they are now is read from Rust's
 * task listing, never kept here.
 */
export class WorkTasks {
  readonly profile: string;
  #plans: () => ReadonlyMap<string, StepPlan>;
  #listed = $state.raw<ResourceSummary[]>([]);
  #making = new SvelteSet<string>();
  #failed = new SvelteSet<string>();
  /** Requests whose outcome was never seen, replayed rather than made twice. */
  #requests: Record<string, string> = {};
  #open: (id: string) => void;
  #stop: (() => void) | null = null;
  #active = false;
  #reading = 0;
  #timer: ReturnType<typeof setTimeout> | undefined;

  constructor(
    profile: string,
    plans: () => ReadonlyMap<string, StepPlan>,
    open: (id: string) => void,
  ) {
    this.profile = profile;
    this.#plans = plans;
    this.#open = open;
  }

  /** Reads the task listing and follows its changes until stopped. */
  async start(): Promise<void> {
    if (this.#active) return;
    this.#active = true;
    const stop = await events.resourceChanged.listen(({ payload }) => {
      if (payload?.profile !== this.profile || payload.kind !== "task") return;
      clearTimeout(this.#timer);
      this.#timer = setTimeout(() => void this.reload(), REFRESH_MS);
    });
    if (!this.#active) return stop();
    this.#stop = stop;
    await this.reload();
  }

  stop() {
    this.#active = false;
    this.#reading++;
    clearTimeout(this.#timer);
    this.#stop?.();
    this.#stop = null;
  }

  async reload(): Promise<void> {
    if (!this.#active) return;
    const reading = ++this.#reading;
    let listed: ResourceSummary[] = [];
    let after: string | null = null;
    do {
      const response = await resourceCall(this.profile, {
        kind: "list",
        query: { kind: "task", search: "", trashed: false, after, limit: PAGE },
      });
      if (reading !== this.#reading) return;
      if (response.kind !== "page") return;
      listed = [...listed, ...response.items];
      after = response.next;
    } while (after && listed.length < MAX_READ);
    this.#listed = listed;
  }

  /** Each step's task, by its title in the lane's Work, in the plan's order. */
  tasks(result: string): (StepTask | undefined)[] {
    const plan = this.#plans().get(result);
    if (!plan) return [];
    const mine = this.#listed
      .filter((row) => row.work === plan.work && madeHere(row))
      .toSorted((a, b) => (a.sort_key ?? "~").localeCompare(b.sort_key ?? "~"));
    const taken: Record<string, true> = {};
    return plan.steps.map((step) => {
      const row = mine.find((row) => !taken[row.id] && row.title === step.title);
      if (!row) return undefined;
      taken[row.id] = true;
      return {
        id: row.id,
        title: row.title,
        completed: row.completed === true || row.status === "done",
      };
    });
  }

  /** Whether a result has steps, is making them, or already made every one. */
  state(result: string): "none" | "ready" | "making" | "made" {
    if (!this.#plans().get(result)?.steps.length) return "none";
    if (this.#making.has(result)) return "making";
    const tasks = this.tasks(result);
    return tasks.length && tasks.every(Boolean) ? "made" : "ready";
  }

  get failed(): boolean {
    return this.#failed.size > 0;
  }

  dismiss() {
    this.#failed.clear();
  }

  open(id: string) {
    this.#open(id);
  }

  /** One task per step not yet made; a lane whose steps are all tasks is refused. */
  async make(result: string): Promise<boolean> {
    const plan = this.#plans().get(result);
    if (!plan || this.state(result) !== "ready") return false;
    this.#making.add(result);
    this.#failed.delete(result);
    const existing = this.tasks(result);
    let made = 0;
    let failed = false;
    try {
      for (const index of plan.steps.keys()) {
        if (existing[index]) continue;
        const key = `${plan.work}:${result}:${index}`;
        const request = this.#requests[key] ?? crypto.randomUUID();
        this.#requests[key] = request;
        const response = await this.#call({
          kind: "mutate",
          command: {
            version: 1,
            request_id: request,
            intent: { kind: "create", draft: draft(plan, index) },
          },
        });
        if (response.kind !== "applied" || response.request_id !== request) {
          if (response.kind === "error" && response.error !== "outcome_unknown")
            delete this.#requests[key];
          failed = true;
          break;
        }
        delete this.#requests[key];
        void this.#call({ kind: "acknowledge", request_id: request });
        made++;
      }
      // One settlement: the listing is read again; change events cover the rest.
      if (made) await this.reload();
    } finally {
      this.#making.delete(result);
    }
    if (failed) this.#failed.add(result);
    return !failed;
  }

  async #call(call: ResourceCall): Promise<ResourceResponse> {
    try {
      return await resourceCall(this.profile, call);
    } catch {
      return { kind: "error", error: "outcome_unknown" };
    }
  }
}

/** A step drafted as a task in the Inbox, with the agent's origin and the Work. */
function draft(plan: StepPlan, index: number): ResourceDraft {
  const step = plan.steps[index]!;
  return {
    title: step.title,
    pinned: false,
    related: [],
    content: {
      kind: "task",
      details: {
        priority: "none",
        steps: [],
        completed_at: null,
        deadline: null,
        duration: null,
      },
      description: step.detail,
      completed: false,
      status: "inbox",
      owner: "you",
      origin: { agent: { session: null } },
      area: null,
      project: null,
      agent: null,
      next_action: null,
      repeat: null,
      reminders: [],
      due_date: null,
      due_time: null,
      context: step.context,
      sort_key: position(index),
      work: plan.work,
    },
  };
}
