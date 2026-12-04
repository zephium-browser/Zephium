import { SvelteMap, SvelteSet } from "svelte/reactivity";
import type {
  BatchPlan,
  InboxErrorV1 as InboxError,
  InboxKind,
  SpaceId,
  TaskAgent,
} from "$shared/ipc/bindings";
import type { InboxSession } from "$domain/inbox";
import * as m from "$shared/i18n/messages";
import type { InboxKey } from "./keyboard";
import {
  dangerous,
  dismissOption,
  itemsOf,
  keyOf,
  navigates,
  recommended,
  reversible,
  rowsOf,
  sectionItems,
  stops,
  type BatchVerb,
  type InboxItem,
  type InboxOption,
  type Row,
} from "./model";
import type { CaptureWrites, Outcome } from "./task-writes.svelte";
import { heldText, planSummary, refusalText, sourceName } from "./words";

type Session = Pick<
  InboxSession,
  | "sections"
  | "counts"
  | "items"
  | "find"
  | "pending"
  | "answer"
  | "preview"
  | "applyBatch"
  | "dismiss"
  | "refresh"
>;
type Answered = Awaited<ReturnType<InboxSession["answer"]>>;
type Batched = Awaited<ReturnType<InboxSession["dismiss"]>>;

/** Where Open and the answers that only go somewhere take the person. */
export type InboxPlaces = {
  openTask: (task: string) => void;
  openPage: (url: string) => void;
  openSettings: () => void;
  /** "Make these tasks" from a result; without it the result's task opens. */
  makeTasks?: (item: InboxItem) => void;
  /** A coding agent's session, opened full size where it works, while it stands here. */
  session?: { can: (session: string) => boolean; open: (session: string) => void };
};

/** What the Inbox says about one item, in place, until the item changes or leaves. */
export type Note =
  | { kind: "failed"; text: string }
  | { kind: "changed" }
  | { kind: "separately" }
  | { kind: "waiting"; text: string }
  | { kind: "timed_out" };

export type Notice = { id: number; text: string; undo?: string; show?: string };

export type Preview =
  | { line: string; kind: "plan"; plan: BatchPlan; text: string }
  | { line: string; kind: "which"; phrase: string; candidates: InboxItem[] }
  | { line: string; kind: "none"; text: string };

export type CaptureMenu = "schedule" | "move" | "owner";

/** A reversible answer waits this long, for Undo, before it is sent. */
export const HOLD_MS = 6000;
const NOTICE_MS = 6000;
const PREVIEW_DELAY_MS = 120;
/** A timed-out approval says so for a moment, then goes. */
const TIMED_OUT_MS = 2000;
const ORDINALS = ["1st", "2nd", "3rd", "4th", "5th", "6th", "7th", "8th", "9th"];
const NAME = /^[A-Za-z0-9_.-]{1,100}$/u;

type Held = {
  generation: string;
  timer: ReturnType<typeof setTimeout>;
  run: () => Promise<boolean>;
};

/** GitHub's own page for an item, built only from validated parts of a fixed origin. */
function githubPage(item: InboxItem): string | null {
  const reason = item.reason;
  if (reason?.kind !== "github_state") return null;
  const { owner, repo, kind, number } = reason.item;
  if (!NAME.test(owner) || !NAME.test(repo) || !Number.isSafeInteger(number) || number < 1)
    return null;
  return `https://github.com/${owner}/${repo}/${kind === "pull" ? "pull" : "issues"}/${number}`;
}

/**
 * Triage over one Inbox session: the cursor, the selection, answers on their way and
 * what the Inbox says about them. Nothing here decides an answer landed: an item leaves
 * when Rust's next page no longer has it, and until then it is only held out of sight
 * at the generation it was answered at, so a changed item comes back.
 */
export class InboxTriage {
  needsOnly = $state(false);
  /** Captures have a home in Tasks; with Tasks on they are left out here. */
  leaveCaptures = $state(false);
  /** Results and updates, folded to their headings until asked for. */
  readonly unfolded = new SvelteSet<InboxKind>();
  cursor = $state<string | null>(null);
  readonly selected = new SvelteSet<string>();
  readonly opened = new SvelteSet<string>();
  readonly notes = new SvelteMap<string, Note>();
  notice = $state.raw<Notice | null>(null);
  line = $state("");
  preview = $state.raw<Preview | null>(null);
  /** A capture's picker the keyboard asked for. */
  menu = $state.raw<{ key: string; which: CaptureMenu } | null>(null);
  /** An option the keyboard pointed at but may not choose by itself. */
  aim = $state.raw<{ key: string; option: string } | null>(null);
  readonly #held = new SvelteMap<string, Held>();
  readonly #leaving = new SvelteMap<string, string>();
  #index = 0;
  #anchor: string | null = null;
  #notices = 0;
  #noticeTimer: ReturnType<typeof setTimeout> | undefined;
  #previewTimer: ReturnType<typeof setTimeout> | undefined;
  #lastHeld: string[] = [];
  #disposed = false;

  constructor(
    readonly session: Session,
    readonly writes: CaptureWrites,
    readonly places: InboxPlaces,
  ) {}

  #hidden = (item: InboxItem) => {
    const key = keyOf(item);
    return (
      this.#held.get(key)?.generation === item.generation ||
      this.#leaving.get(key) === item.generation
    );
  };

  rows: Row[] = $derived.by(() =>
    rowsOf(this.session.sections, {
      counts: this.session.counts,
      open: this.opened,
      hidden: this.#hidden,
      needsOnly: this.needsOnly,
      quiet: (["result", "update"] as const).filter((kind) => !this.unfolded.has(kind)),
      leave: this.leaveCaptures ? ["capture"] : [],
    }),
  );

  /** Opens or folds a quiet section. */
  foldSection(kind: InboxKind) {
    if (this.unfolded.has(kind)) this.unfolded.delete(kind);
    else this.unfolded.add(kind);
  }
  stops: Row[] = $derived(stops(this.rows));

  /** The line the cursor is on. When it leaves, the cursor stays at its place in the list. */
  current: Row | null = $derived.by(() => {
    const found = this.stops.find((row) => row.key === this.cursor);
    return found ?? this.stops[Math.min(this.#index, this.stops.length - 1)] ?? null;
  });

  selectedItems: InboxItem[] = $derived.by(() => {
    const items: Record<string, InboxItem> = {};
    for (const row of this.rows)
      for (const item of itemsOf(row))
        if (this.selected.has(keyOf(item))) items[keyOf(item)] = item;
    return Object.values(items);
  });

  /** The section a typed answer speaks to when nothing is selected. */
  get focusedSection(): InboxKind | null {
    return this.current?.section ?? this.rows[0]?.section ?? null;
  }

  held(key: string): boolean {
    return this.#held.has(key);
  }

  sending(item: InboxItem): boolean {
    return this.session.pending(item.id) || (item.task !== null && this.writes.pending(item.task));
  }

  point(key: string) {
    this.cursor = key;
    const index = this.stops.findIndex((row) => row.key === key);
    if (index >= 0) this.#index = index;
  }

  #say(text: string, extra: Omit<Notice, "id" | "text"> = {}) {
    clearTimeout(this.#noticeTimer);
    const notice = { id: ++this.#notices, text, ...extra };
    this.notice = notice;
    this.#noticeTimer = setTimeout(() => {
      if (this.notice?.id === notice.id) this.notice = null;
    }, NOTICE_MS);
  }

  dismissNotice() {
    clearTimeout(this.#noticeTimer);
    this.notice = null;
  }

  // Answers

  /** One answer to one item, chosen by the person. */
  async answer(item: InboxItem, option: InboxOption): Promise<void> {
    if (navigates(option)) return this.#go(item, option);
    const key = keyOf(item);
    if (this.sending(item) || this.#held.has(key)) return;
    this.aim = null;
    if (reversible(option))
      return this.#hold(item, heldText(option), () => this.#send(item, option));
    await this.#send(item, option);
  }

  async #send(item: InboxItem, option: InboxOption): Promise<boolean> {
    const key = keyOf(item);
    this.notes.delete(key);
    if (option.effect.kind === "merge")
      this.notes.set(key, { kind: "waiting", text: m.inbox_merge_waiting() });
    const answered = await this.session.answer(item, option.id);
    if (this.notes.get(key)?.kind === "waiting") this.notes.delete(key);
    return this.#answered(item, answered, option);
  }

  async #answered(item: InboxItem, answered: Answered, option?: InboxOption): Promise<boolean> {
    const key = keyOf(item);
    if (answered.kind === "applied" || answered.kind === "pending") {
      this.#leaving.set(key, item.generation);
      if (answered.kind === "pending") this.#say(m.inbox_waiting());
      else if (option && !reversible(option) && item.source.kind !== "system")
        this.#say(
          item.source.kind === "agent" || item.source.kind === "control"
            ? m.inbox_sent_to({ name: sourceName(item) })
            : m.inbox_sent(),
        );
      return true;
    }
    if (answered.kind === "unknown") {
      this.#say(m.inbox_unconfirmed());
      return true;
    }
    return this.#refused(item, answered.error);
  }

  async #refused(item: InboxItem, error: InboxError): Promise<boolean> {
    const key = keyOf(item);
    if (error.kind === "stale" || error.kind === "not_found") {
      await this.session.refresh();
      const now = this.session.find(item.id);
      if (!now) this.#say(m.inbox_already_answered());
      else this.notes.set(key, { kind: "changed" });
      return false;
    }
    this.notes.set(key, { kind: "failed", text: refusalText(error) });
    return false;
  }

  async #wrote(item: InboxItem, outcome: Promise<Outcome>): Promise<boolean> {
    const key = keyOf(item);
    this.notes.delete(key);
    const result = await outcome.catch((): Outcome => ({ kind: "refused", error: "unavailable" }));
    if (result.kind === "refused") {
      this.notes.set(key, { kind: "failed", text: refusalText(result.error) });
      return false;
    }
    if (result.kind === "pending") this.#say(m.inbox_waiting());
    return true;
  }

  #go(item: InboxItem, option: InboxOption) {
    if (option.effect.kind === "open_settings") return this.places.openSettings();
    if (option.effect.kind === "make_tasks" && this.places.makeTasks)
      return this.places.makeTasks(item);
    if (option.effect.kind === "review_on_github") {
      const page = githubPage(item);
      if (page) return this.places.openPage(page);
    }
    this.open(item);
  }

  /** Whether Open has somewhere to go: a GitHub page, a task, or a coding agent's session. */
  openable(item: InboxItem) {
    return (
      !!item.task ||
      (item.source.kind === "github" && !!githubPage(item)) ||
      (item.source.kind === "agent" && !!this.places.session?.can(item.source.session))
    );
  }

  /** Open: the item's GitHub page, else its task, else the coding session that asks. */
  open(item: InboxItem) {
    const page = item.source.kind === "github" ? githubPage(item) : null;
    if (page) this.places.openPage(page);
    else if (item.task) this.places.openTask(item.task);
    else if (item.source.kind === "agent" && this.places.session?.can(item.source.session))
      this.places.session.open(item.source.session);
  }

  // Holding for Undo

  #hold(item: InboxItem, text: string, run: () => Promise<boolean>) {
    const key = keyOf(item);
    const timer = setTimeout(() => void this.#release(key), HOLD_MS);
    this.#held.set(key, { generation: item.generation, timer, run });
    this.#lastHeld = [...this.#lastHeld.filter((one) => one !== key), key];
    this.selected.delete(key);
    this.#say(text, { undo: key });
  }

  async #release(key: string) {
    const held = this.#held.get(key);
    if (!held) return;
    clearTimeout(held.timer);
    this.#held.delete(key);
    this.#lastHeld = this.#lastHeld.filter((one) => one !== key);
    if (this.notice?.undo === key) this.dismissNotice();
    // Out of sight while it is sent; a refusal brings it back with the reason.
    this.#leaving.set(key, held.generation);
    const ok = await held.run();
    if (!ok && this.#leaving.get(key) === held.generation) this.#leaving.delete(key);
  }

  /** Takes back the latest held answer, or the one named. Nothing was sent. */
  undo(key = this.#lastHeld.at(-1)): boolean {
    const held = key === undefined ? undefined : this.#held.get(key);
    if (!held || key === undefined) return false;
    clearTimeout(held.timer);
    this.#held.delete(key);
    this.#lastHeld = this.#lastHeld.filter((one) => one !== key);
    if (this.notice?.undo === key) this.dismissNotice();
    this.point(key);
    return true;
  }

  // Captures

  done(item: InboxItem) {
    const task = item.task;
    if (!task || item.kind !== "capture" || this.sending(item)) return;
    this.#hold(item, m.inbox_held_done(), () =>
      this.#wrote(item, this.writes.complete(task, item.generation)),
    );
  }

  remove(item: InboxItem) {
    const option = dismissOption(item);
    if (!option || item.kind !== "capture" || this.sending(item)) return;
    this.#hold(item, m.inbox_held_delete(), () => this.#send(item, option));
  }

  /** Gives a capture a home, which makes it Ready there; a date schedules it too. */
  place(item: InboxItem, area: { id: SpaceId; name: string }, date?: string) {
    const task = item.task;
    if (!task || item.kind !== "capture" || this.sending(item)) return;
    this.menu = null;
    this.#hold(item, date ? m.inbox_held_schedule() : m.inbox_held_move({ area: area.name }), () =>
      this.#wrote(item, this.writes.home(task, area.id, date ?? null)),
    );
  }

  assign(item: InboxItem, agent: TaskAgent | null) {
    const task = item.task;
    if (!task || this.sending(item)) return;
    this.menu = null;
    void this.#wrote(item, this.writes.owner(task, agent));
  }

  // Many at once

  async batch(verb: BatchVerb, items: readonly InboxItem[]): Promise<void> {
    const open = items.filter((item) => !this.sending(item) && !this.#held.has(keyOf(item)));
    if (!open.length) return;
    if (verb === "dismiss") {
      const going = open.filter((item) => dismissOption(item));
      return this.#settleBatch(going, await this.session.dismiss(going), []);
    }
    const section = open[0]!.kind;
    const previewed = await this.session.preview(
      verb === "affirm" ? "yes to all" : "no to all",
      open,
      section,
    );
    if (!previewed.ok) return this.#say(refusalText(previewed.error));
    await this.#apply(previewed.plan);
  }

  async #apply(plan: BatchPlan) {
    const going = plan.apply
      .map(([id]) => this.session.find(id))
      .filter((item): item is InboxItem => !!item);
    const separately = plan.separately
      .map(([id]) => this.session.find(id))
      .filter((item): item is InboxItem => !!item);
    if (!going.length) {
      for (const item of separately) this.notes.set(keyOf(item), { kind: "separately" });
      return this.#say(m.inbox_plan_nothing(), separately[0] ? { show: keyOf(separately[0]) } : {});
    }
    this.#settleBatch(going, await this.session.applyBatch(plan), separately);
  }

  #settleBatch(going: InboxItem[], result: Batched, separately: InboxItem[]) {
    this.selected.clear();
    if (!result.ok) return this.#say(refusalText(result.error));
    let answered = 0;
    let failed: InboxItem | null = null;
    let failures = 0;
    for (const item of going) {
      const key = keyOf(item);
      const outcome = result.outcomes[key];
      if (outcome?.kind === "applied" || outcome?.kind === "pending") {
        answered++;
        this.#leaving.set(key, item.generation);
        this.notes.delete(key);
      } else if (outcome?.kind === "refused") {
        failures++;
        failed ??= item;
        this.notes.set(
          key,
          outcome.error.kind === "stale"
            ? { kind: "changed" }
            : { kind: "failed", text: refusalText(outcome.error) },
        );
      }
    }
    for (const item of separately) this.notes.set(keyOf(item), { kind: "separately" });
    const parts = [
      answered ? m.inbox_batch_answered({ count: answered }) : null,
      failures ? m.inbox_batch_failed({ count: failures }) : null,
      separately.length ? m.inbox_batch_separately({ count: separately.length }) : null,
    ].filter((part) => part !== null);
    const first = failed ?? separately[0];
    this.#say(parts.join(" · ") || m.inbox_unconfirmed(), first ? { show: keyOf(first) } : {});
  }

  // The typed answer

  /** What the typed line speaks to: the selection, else the focused section. */
  scope(): InboxItem[] {
    if (this.selectedItems.length) return this.selectedItems;
    const section = this.focusedSection;
    return section ? sectionItems(this.rows, section) : [];
  }

  type(line: string) {
    this.line = line;
    clearTimeout(this.#previewTimer);
    if (!line.trim()) {
      this.preview = null;
      return;
    }
    this.#previewTimer = setTimeout(() => void this.#read(line), PREVIEW_DELAY_MS);
  }

  async #read(line: string): Promise<Preview | null> {
    const scope = this.scope();
    const section = this.selectedItems[0]?.kind ?? this.focusedSection;
    if (!scope.length || !section) {
      const none: Preview = { line, kind: "none", text: m.inbox_plan_nothing() };
      if (this.line === line) this.preview = none;
      return none;
    }
    const result = await this.session.preview(line, scope, section);
    if (this.line !== line || this.#disposed) return null;
    let preview: Preview;
    if (result.ok)
      preview = {
        line,
        kind: "plan",
        plan: result.plan,
        text: planSummary(result.plan, (id) => this.session.find(id)),
      };
    else if (result.error.kind === "ambiguous") {
      const candidates = result.error.candidates
        .map((id) => this.session.find(id))
        .filter((item): item is InboxItem => !!item);
      preview = { line, kind: "which", phrase: result.error.phrase, candidates };
    } else if (result.error.kind === "no_match")
      preview = { line, kind: "none", text: m.inbox_no_match({ phrase: result.error.phrase }) };
    else preview = { line, kind: "none", text: m.inbox_answer_hint() };
    this.preview = preview;
    return preview;
  }

  /** Enter in the line: applies what the preview showed, reading it first if it has not come. */
  async submit(): Promise<void> {
    const line = this.line;
    if (!line.trim()) return;
    clearTimeout(this.#previewTimer);
    const preview = this.preview?.line === line ? this.preview : await this.#read(line);
    if (!preview || preview.kind !== "plan" || this.line !== line) return;
    this.line = "";
    this.preview = null;
    await this.#apply(preview.plan);
  }

  /** Narrows an ambiguous phrase to the item the person picked, by its place in scope. */
  choose(item: InboxItem) {
    const preview = this.preview;
    if (preview?.kind !== "which") return;
    const index = this.scope().findIndex((one) => keyOf(one) === keyOf(item));
    const by = index >= 0 && index < ORDINALS.length ? `the ${ORDINALS[index]}` : item.title;
    const at = preview.line.toLowerCase().lastIndexOf(preview.phrase.toLowerCase());
    if (at < 0) return;
    this.type(preview.line.slice(0, at) + by + preview.line.slice(at + preview.phrase.length));
  }

  clearLine() {
    clearTimeout(this.#previewTimer);
    this.line = "";
    this.preview = null;
  }

  // Selection

  toggle(row: Row, range = false) {
    if (range && this.#anchor) {
      const keys = this.stops.map((one) => one.key);
      const from = keys.indexOf(this.#anchor);
      const to = keys.indexOf(row.key);
      if (from >= 0 && to >= 0) {
        for (const line of this.stops.slice(Math.min(from, to), Math.max(from, to) + 1))
          for (const item of itemsOf(line)) this.selected.add(keyOf(item));
        return;
      }
    }
    this.#anchor = row.key;
    const items = itemsOf(row);
    const on = !items.every((item) => this.selected.has(keyOf(item)));
    for (const item of items) {
      if (on) this.selected.add(keyOf(item));
      else this.selected.delete(keyOf(item));
    }
  }

  selectSection() {
    const section = this.focusedSection;
    if (!section) return;
    for (const item of sectionItems(this.rows, section)) this.selected.add(keyOf(item));
  }

  // Keys

  /** Applies a key; true when it was the Inbox's to take. */
  key(command: InboxKey): boolean {
    const row = this.current;
    const item = row?.kind === "item" ? row.item : null;
    switch (command.kind) {
      case "move": {
        const index = row ? this.stops.findIndex((one) => one.key === row.key) : -1;
        const next = this.stops[Math.max(0, Math.min(this.stops.length - 1, index + command.by))];
        if (next) this.point(next.key);
        return true;
      }
      case "edge": {
        const next = command.to === "first" ? this.stops[0] : this.stops.at(-1);
        if (next) this.point(next.key);
        return true;
      }
      case "open":
        if (row?.kind === "group") this.#fold(row.key);
        else if (item?.kind === "capture") this.menu = { key: row!.key, which: "move" };
        else if (item) this.open(item);
        return !!row;
      case "recommended": {
        if (row?.kind === "group") {
          const all = row.members.every((one) => {
            const rec = recommended(one);
            return rec && rec.class === "affirm" && rec.once && !dangerous(one, rec);
          });
          if (all) void this.batch("affirm", row.members);
          return true;
        }
        const rec = item ? recommended(item) : null;
        if (item && rec) {
          if (dangerous(item, rec)) this.aim = { key: keyOf(item), option: rec.id };
          else void this.answer(item, rec);
        }
        return true;
      }
      case "option": {
        const option = item?.options[command.index];
        if (!item || !option) return !!item;
        if (dangerous(item, option)) this.aim = { key: keyOf(item), option: option.id };
        else void this.answer(item, option);
        return true;
      }
      case "dismiss": {
        if (this.selectedItems.length) void this.batch("dismiss", this.selectedItems);
        else if (row?.kind === "group") void this.batch("dismiss", row.members);
        else if (item) {
          const option = dismissOption(item);
          if (option) void this.answer(item, option);
        }
        return true;
      }
      case "select":
        if (row) this.toggle(row, command.range);
        return !!row;
      case "select_section":
        this.selectSection();
        return true;
      case "capture":
        if (item?.kind !== "capture") return command.action !== "delete";
        if (command.action === "done") this.done(item);
        else if (command.action === "delete") this.remove(item);
        else this.menu = { key: keyOf(item), which: command.action };
        return true;
      case "undo":
        return this.undo();
      case "escape":
        if (this.aim) {
          this.aim = null;
          return true;
        }
        if (this.selected.size) {
          this.selected.clear();
          return true;
        }
        return false;
      case "line":
        return true;
    }
  }

  #fold(key: string) {
    if (this.opened.has(key)) this.opened.delete(key);
    else this.opened.add(key);
  }

  fold(row: Row) {
    if (row.kind === "group") this.#fold(row.key);
  }

  // Expiry

  /** When the soonest open approval times out, if any does. */
  nextExpiry(): number | null {
    let soonest: number | null = null;
    for (const item of this.session.items) {
      const at = Number(item.expires_at);
      if (
        !item.expires_at ||
        !Number.isFinite(at) ||
        this.notes.get(keyOf(item))?.kind === "timed_out"
      )
        continue;
      if (soonest === null || at < soonest) soonest = at;
    }
    return soonest;
  }

  /** Marks what has timed out; it leaves a moment later and the page is read again. */
  expire(now: number) {
    for (const item of this.session.items) {
      const at = Number(item.expires_at);
      if (!item.expires_at || !Number.isFinite(at) || at > now) continue;
      const key = keyOf(item);
      if (this.notes.get(key)?.kind === "timed_out") continue;
      this.notes.set(key, { kind: "timed_out" });
      setTimeout(() => {
        if (this.#disposed) return;
        this.#leaving.set(key, item.generation);
        void this.session.refresh();
      }, TIMED_OUT_MS);
    }
  }

  /** Closing the Inbox sends what was held: the person chose it, and Undo goes with the panel. */
  dispose() {
    for (const key of [...this.#held.keys()]) void this.#release(key);
    this.#disposed = true;
    clearTimeout(this.#noticeTimer);
    clearTimeout(this.#previewTimer);
  }
}
