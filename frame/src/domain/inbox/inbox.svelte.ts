import { SvelteSet } from "svelte/reactivity";
import type {
  BatchPlan,
  InboxCounts,
  InboxId,
  InboxItem_Serialize as InboxItem,
  InboxKind,
  InboxSection_Serialize as InboxSection,
  SystemChanged,
} from "$shared/ipc/bindings";
import { events } from "$shared/ipc/native-events";
import { settle } from "$domain/operations";
import {
  inboxCall,
  itemKey,
  validId,
  validOutcome,
  type InboxError,
  type InboxOutcome,
  type InboxReply,
  type Unseen,
} from "./transport";
import { joinSections } from "./join";

/** How an answer settled. `pending` is admitted work native has not finished; `unknown`
 *  a reply never seen, which the next read of the Inbox settles. */
type Answered =
  | { kind: "applied" }
  | { kind: "pending"; operation: string }
  | { kind: "refused"; error: InboxError }
  | { kind: "unknown" };

/** What a batch did to each item it named, by item key. */
type Batched = { ok: true; outcomes: Record<string, Answered> } | { ok: false; error: InboxError };

const PAGE_SIZE = 100;
const DEFERRED_WAIT_MS = 30_000;
const unavailable: InboxError = { kind: "unavailable" };

const isObject = (value: unknown): value is Record<string, unknown> =>
  typeof value === "object" && value !== null;
const isCount = (value: unknown) =>
  typeof value === "number" && Number.isInteger(value) && value >= 0;

/** Native's four Inbox counts, or null when what it sent is not that. */
export function inboxCounts(value: unknown): InboxCounts | null {
  if (!isObject(value)) return null;
  const { needs_you, results, updates, captures } = value;
  return [needs_you, results, updates, captures].every(isCount) ? (value as InboxCounts) : null;
}

const validItem = (item: unknown): item is InboxItem =>
  isObject(item) &&
  validId(item.id) &&
  typeof item.generation === "string" &&
  typeof item.title === "string" &&
  Array.isArray(item.options);

const validSections = (sections: unknown): sections is InboxSection[] =>
  Array.isArray(sections) &&
  sections.every(
    (section) =>
      isObject(section) &&
      typeof section.kind === "string" &&
      Array.isArray(section.groups) &&
      section.groups.every(
        (group) =>
          isObject(group) && Array.isArray(group.members) && group.members.every(validItem),
      ),
  );

async function settled(outcome: InboxOutcome): Promise<Answered> {
  if (outcome.kind === "applied") return { kind: "applied" };
  if (outcome.kind === "error") return { kind: "refused", error: outcome.error };
  const result = await settle(
    Promise.resolve({ operation_id: outcome.operation, accepted: true }),
    DEFERRED_WAIT_MS,
  );
  if (result.outcome !== "failed") {
    if (result.outcome === "rejected") return { kind: "refused", error: unavailable };
    return result.outcome === "deferred"
      ? { kind: "pending", operation: outcome.operation }
      : { kind: "applied" };
  }
  return result.reason === "timeout" || result.reason === "unresolved"
    ? { kind: "pending", operation: outcome.operation }
    : { kind: "unknown" };
}

/** Hears Inbox changes to one profile, and the counts native carries with them. */
function watchInbox(profile: string, changed: (change: SystemChanged) => void) {
  return events.systemChanged.listen(({ payload }) => {
    if (!isObject(payload) || payload.profile !== profile || !Array.isArray(payload.topics)) return;
    if (payload.topics.includes("inbox")) changed(payload);
  });
}

/**
 * The Inbox as Rust pages it: sections in Rust's order, each grouped as Rust groups them,
 * read again when native says the Inbox changed. An answer names the generation it was
 * given; a stale one is refused and the page read again. Nothing leaves the page until
 * Rust's next page says so.
 */
export class InboxSession {
  readonly profile: string;
  readonly section: InboxKind | null;
  sections = $state.raw<InboxSection[]>([]);
  counts = $state.raw<InboxCounts | null>(null);
  loading = $state(false);
  error = $state<InboxError | null>(null);
  #next = $state<string | null>(null);
  #pending = new SvelteSet<string>();
  #generation = 0;
  #active = false;
  #stop: (() => void) | null = null;
  #running: Promise<void> | null = null;
  #again = false;

  constructor(profile: string, section: InboxKind | null = null) {
    this.profile = profile;
    this.section = section;
  }

  items: InboxItem[] = $derived(
    this.sections.flatMap((section) => section.groups.flatMap((group) => group.members)),
  );
  get more(): boolean {
    return this.#next !== null;
  }

  /** Whether an answer to this item is on its way. */
  pending(id: InboxId): boolean {
    return this.#pending.has(itemKey(id));
  }

  find(id: InboxId): InboxItem | undefined {
    const key = itemKey(id);
    return this.items.find((item) => itemKey(item.id) === key);
  }

  async start(): Promise<void> {
    if (this.#active) return;
    this.#active = true;
    const stop = await watchInbox(this.profile, (change) => {
      const counts = inboxCounts(change.counts);
      if (counts) this.counts = counts;
      void this.refresh();
    });
    if (!this.#active) return stop();
    this.#stop = stop;
    await this.refresh();
  }

  /** One read at a time; asked again meanwhile, it reads once more afterwards. */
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

  #page(reply: InboxReply | Unseen): Extract<InboxReply, { kind: "page" }> | InboxError {
    if (reply.kind === "unseen") return unavailable;
    if (reply.kind === "error") return isObject(reply.error) ? reply.error : unavailable;
    if (reply.kind !== "page" || !validSections(reply.sections)) return unavailable;
    return reply;
  }

  async #read() {
    const generation = ++this.#generation;
    this.loading = true;
    const limit = Math.min(PAGE_SIZE, Math.max(PAGE_SIZE / 2, this.items.length));
    const reply = this.#page(
      await inboxCall(this.profile, { kind: "page", section: this.section, after: null, limit }),
    );
    if (generation !== this.#generation || !this.#active) return;
    this.loading = false;
    if (!("sections" in reply)) {
      this.error = reply;
      return;
    }
    this.error = null;
    this.sections = reply.sections;
    this.counts = inboxCounts(reply.counts) ?? this.counts;
    this.#next = typeof reply.next === "string" ? reply.next : null;
  }

  /** The next page, joined onto what is shown. A refresh meanwhile wins. */
  async loadMore(): Promise<void> {
    const after = this.#next;
    if (!this.#active || after === null || this.loading) return;
    const generation = ++this.#generation;
    this.loading = true;
    const reply = this.#page(
      await inboxCall(this.profile, {
        kind: "page",
        section: this.section,
        after,
        limit: PAGE_SIZE,
      }),
    );
    if (generation !== this.#generation || !this.#active) return;
    this.loading = false;
    if (!("sections" in reply)) {
      this.error = reply;
      return;
    }
    this.error = null;
    this.sections = joinSections(this.sections, reply.sections);
    this.counts = inboxCounts(reply.counts) ?? this.counts;
    this.#next = typeof reply.next === "string" ? reply.next : null;
  }

  /** Answers one item with one of its options, at the generation it was shown at. */
  async answer(item: InboxItem, option: string): Promise<Answered> {
    const key = itemKey(item.id);
    if (this.#pending.has(key)) return { kind: "refused", error: { kind: "invalid" } };
    this.#pending.add(key);
    try {
      const reply = await inboxCall(this.profile, {
        kind: "answer",
        item: item.id,
        generation: item.generation,
        option,
      });
      let answered: Answered;
      if (reply.kind === "unseen") answered = { kind: "unknown" };
      else if (reply.kind === "error")
        answered = { kind: "refused", error: isObject(reply.error) ? reply.error : unavailable };
      else if (
        reply.kind !== "answered" ||
        itemKey(reply.item) !== key ||
        !validOutcome(reply.outcome)
      )
        answered = { kind: "unknown" };
      else answered = await settled(reply.outcome);
      return answered;
    } finally {
      this.#pending.delete(key);
      // Whatever the answer did, or did not, the page says what is left.
      void this.refresh();
    }
  }

  /** What a typed instruction would do to the items in scope, without doing it. */
  async preview(
    line: string,
    scope: readonly InboxItem[],
    focused: InboxKind,
  ): Promise<{ ok: true; plan: BatchPlan } | { ok: false; error: InboxError }> {
    const text = line.trim();
    if (!text) return { ok: false, error: { kind: "invalid" } };
    const reply = await inboxCall(this.profile, {
      kind: "preview",
      line: text.slice(0, 500),
      scope: scope.map((item) => item.id),
      focused,
    });
    if (reply.kind === "preview" && isObject(reply.plan) && Array.isArray(reply.plan.apply))
      return { ok: true, plan: reply.plan };
    return {
      ok: false,
      error: reply.kind === "error" && isObject(reply.error) ? reply.error : unavailable,
    };
  }

  /** Applies a previewed plan at the generations its items were shown at. */
  applyBatch(plan: BatchPlan): Promise<Batched> {
    const generations: [InboxId, string][] = [];
    for (const [id] of plan.apply) {
      const item = this.find(id);
      if (!item) return Promise.resolve({ ok: false, error: { kind: "stale" } });
      generations.push([item.id, item.generation]);
    }
    return this.#batch(
      plan.apply.map(([id]) => id),
      { kind: "apply_batch", plan, generations },
    );
  }

  /** Lets items go by each one's own dismiss option. */
  dismiss(items: readonly InboxItem[]): Promise<Batched> {
    const ids = items.map((item) => item.id);
    return this.#batch(ids, { kind: "dismiss", items: ids });
  }

  async #batch(
    ids: InboxId[],
    call: Extract<Parameters<typeof inboxCall>[1], { kind: "apply_batch" | "dismiss" }>,
  ): Promise<Batched> {
    const keys = ids.map(itemKey);
    if (keys.some((key) => this.#pending.has(key)))
      return { ok: false, error: { kind: "invalid" } };
    for (const key of keys) this.#pending.add(key);
    try {
      const reply = await inboxCall(this.profile, call);
      const outcomes: Record<string, Answered> = {};
      // An item native did not answer for is not known to have been applied.
      for (const key of keys) outcomes[key] = { kind: "unknown" };
      if (reply.kind === "unseen") return { ok: true, outcomes };
      if (reply.kind === "error")
        return { ok: false, error: isObject(reply.error) ? reply.error : unavailable };
      if (reply.kind !== "batch" || !Array.isArray(reply.outcomes))
        return { ok: false, error: unavailable };
      for (const entry of reply.outcomes) {
        if (!Array.isArray(entry) || !validId(entry[0]) || !validOutcome(entry[1])) continue;
        const key = itemKey(entry[0]);
        if (keys.includes(key)) outcomes[key] = await settled(entry[1]);
      }
      return { ok: true, outcomes };
    } finally {
      for (const key of keys) this.#pending.delete(key);
      void this.refresh();
    }
  }

  dispose() {
    this.#active = false;
    this.#generation++;
    this.#stop?.();
    this.#stop = null;
    this.loading = false;
  }
}

/**
 * The Inbox's counts for a badge, as native carries them with each Inbox change and as one
 * read tells them on start. A read answered after a newer change was heard is dropped.
 */
export class InboxBadge {
  readonly profile: string;
  value = $state.raw<InboxCounts | null>(null);
  #heard = 0;
  #active = false;
  #stop: (() => void) | null = null;

  constructor(profile: string) {
    this.profile = profile;
  }

  async start(): Promise<void> {
    if (this.#active) return;
    this.#active = true;
    const stop = await watchInbox(this.profile, (change) => {
      const counts = inboxCounts(change.counts);
      if (!counts) return;
      this.#heard++;
      this.value = counts;
    });
    if (!this.#active) return stop();
    this.#stop = stop;
    const heard = this.#heard;
    const reply = await inboxCall(this.profile, { kind: "counts" });
    if (!this.#active || heard !== this.#heard || reply.kind !== "counts") return;
    this.value = inboxCounts(reply.counts) ?? this.value;
  }

  dispose() {
    this.#active = false;
    this.#stop?.();
    this.#stop = null;
  }
}
