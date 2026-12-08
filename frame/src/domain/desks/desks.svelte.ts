import { untrack } from "svelte";
import { SvelteMap } from "svelte/reactivity";
import {
  commands,
  type DeskDestination,
  type DeskIntentV1,
  type DeskMoveItem,
  type DeskPageId,
  type DeskResponseV1,
  type DeskSaveRefusal,
  type HeldDeskV1,
  type OperationDisposition,
  type ThreadId,
  type WorkEnvironmentSummary,
} from "$shared/ipc/bindings";
import { commandId } from "$shared/ipc/work-identity";
import { cards, refusal, card, stableOrder, type DeskCard, type DeskRefusal } from "./model";
import { NativeDeskPlacement } from "./native-placement.svelte";
import { DeskPlacements, type DeskPlacementPort } from "./placement.svelte";

type DeskPort = { call: typeof commands.deskCall };
type PlacementOverride = (desk: string) => DeskPlacementPort;
type PlacementSession = { model: DeskPlacements; native: NativeDeskPlacement | null };
type Rejected = { ok: false; refusal: DeskRefusal } | { ok: false; ignored: true };
type Reply<K extends DeskResponseV1["kind"]> =
  { ok: true; value: Extract<DeskResponseV1, { kind: K }> } | Rejected;
export type Done = { ok: true } | Rejected;
export type Moved = { ok: true; to: string } | Rejected;
/** Someone asked to move things off a desk: the picker shows where to. */
export type DeskMoveAsk = {
  serial: number;
  from: string;
  items: DeskMoveItem[];
  /** What moves, in the person's words. */
  label: string;
  /** Where the ask came from, in window pixels. */
  at: { x: number; y: number };
};
export type SearchMark = "unsaved" | "failed";
export type DeskNotice = DeskSaveRefusal | "outcome_unknown";

const LIST_PAGE = 32;
const HELD_PAGE = 64;
const MAX_DESKS = 2048;
const FIND_LIMIT = 32;
const THREAD_PAGE = 32;
const QUERY_BYTES = 256;
export const TITLE_BYTES = 512;

const encoder = new TextEncoder();
const fitsTitle = (text: string) =>
  text.length <= TITLE_BYTES && encoder.encode(text).length <= TITLE_BYTES;
export function bounded(text: string, bytes: number): string {
  let out = "";
  for (const char of text.replace(/\s+/gu, " ").trim()) {
    bytes -= encoder.encode(char).length;
    if (bytes < 0) break;
    out += char;
  }
  return out;
}

const native: DeskPort = { call: (intent) => commands.deskCall(intent) };
const ignored = { ok: false, ignored: true } as const;
const rejected = (refusal: DeskRefusal): Rejected => ({ ok: false, refusal });
const done = { ok: true } as const;

export class Desks {
  private port = $state.raw<DeskPort | null>(native);
  private placementOverride = $state.raw<PlacementOverride | null | undefined>();
  get previewing() {
    return typeof this.placementOverride === "function";
  }
  private placementSessions = new SvelteMap<string, PlacementSession>();
  private shownPlacement: NativeDeskPlacement | null = null;
  private placementScope = $state(0);
  private list = $state.raw<WorkEnvironmentSummary[]>([]);
  private snapshot = $state.raw<{ profile: string; summary: WorkEnvironmentSummary } | null>(null);
  private scope = $state<string | null>(null);
  private space: string | null = null;
  private generation = 0;
  private revision = 0;
  private reads = 0;
  private notices = 0;
  private selectedDesk = $state<string | null>(null);
  held = $state(0);
  ready = $state(false);
  failure = $state<DeskRefusal | null>(null);
  notice = $state.raw<{ serial: number; desk: string | null; kind: DeskNotice } | null>(null);

  // Overrides used by the development look.
  readonly pages = new SvelteMap<string, string>();
  readonly marks = new SvelteMap<string, SearchMark>();

  available = $derived(this.port !== null && this.scope !== null);
  get selected() {
    return this.selectedDesk;
  }
  all: DeskCard[] = $derived(cards(this.list, this.selected));
  current: DeskCard | null = $derived(this.all.find((one) => one.front) ?? null);
  private order = $state.raw<string[]>([]);
  /**
   * Desks in the left side, in the order they keep there; Control Option 1–9 counts them.
   * A desk is saved work: one left empty and unnamed is listed only while it is in front.
   */
  listed: DeskCard[] = $derived(
    this.order.flatMap(
      (id) =>
        this.all.find(
          (one) => one.id === id && !one.archived && (one.front || one.titled || !one.empty),
        ) ?? [],
    ),
  );
  archived: DeskCard[] = $derived(this.all.filter((one) => one.archived));
  moving = $state.raw<DeskMoveAsk | null>(null);
  private asks = 0;

  askMove(ask: Omit<DeskMoveAsk, "serial">) {
    if (!this.available) return;
    this.moving = { ...ask, serial: ++this.asks };
  }

  projectSummary(profile: string | undefined, summary: WorkEnvironmentSummary | null) {
    this.snapshot = profile && summary ? { profile, summary } : null;
  }

  frontCard(profile: string | undefined, space: string | null, id: string | null | undefined) {
    const snapshot = this.snapshot;
    if (id === undefined) return this.current;
    if (
      snapshot &&
      snapshot.profile === profile &&
      snapshot.summary.space === space &&
      snapshot.summary.id === id
    ) {
      return card(snapshot.summary, id);
    }
    return this.all.find((desk) => desk.id === id) ?? null;
  }

  connect(port: DeskPort | null) {
    this.port = port;
    this.clear();
    if (this.available) void this.refresh();
  }

  connectPlacement(port: PlacementOverride | null | undefined) {
    this.placementOverride = port;
    this.clearPlacements();
  }

  placements(desk: string): DeskPlacements {
    return this.placementSession(desk).model;
  }

  showPlacements(desk: string): () => void {
    const shown = this.placementSession(desk).native;
    this.shownPlacement = shown;
    void shown?.refresh();
    return () => {
      if (this.shownPlacement === shown) this.shownPlacement = null;
    };
  }

  refreshPlacements(scope: string | null) {
    if (scope === this.scope) void this.shownPlacement?.refresh();
  }

  private placementSession(desk: string): PlacementSession {
    const scope = this.placementScope;
    return untrack(() => {
      const found = this.placementSessions.get(desk);
      if (found) return found;
      const port = this.port;
      const current = () => this.placementScope === scope;
      const native =
        this.placementOverride === undefined && port && this.available
          ? new NativeDeskPlacement(desk, (intent) => port.call(intent), current)
          : null;
      const session = {
        model: new DeskPlacements(native ?? this.placementOverride?.(desk) ?? null, current),
        native,
      };
      this.placementSessions.set(desk, session);
      return session;
    });
  }

  private clearPlacements() {
    this.placementScope++;
    this.placementSessions.clear();
    this.shownPlacement = null;
  }

  follow(scope: string | null, space: string | null = null) {
    if (scope === this.scope && space === this.space) return;
    this.scope = scope;
    this.space = space;
    this.clear();
    if (this.available) void this.refresh();
  }

  private clear() {
    this.generation++;
    this.clearPlacements();
    this.list = [];
    this.order = [];
    this.moving = null;
    this.select(null);
    this.held = 0;
    this.ready = false;
    this.failure = null;
    this.pages.clear();
    this.marks.clear();
    this.notice = null;
  }

  private select(id: string | null) {
    if (id === this.selected) return;
    this.selectedDesk = id;
    this.revision++;
    this.notice = null;
  }

  /** True only while the Space and its selected desk are still the ones that sent the intent. */
  watch(): () => boolean {
    const generation = this.generation;
    const revision = this.revision;
    return () => this.generation === generation && this.revision === revision;
  }

  private async call<K extends DeskResponseV1["kind"]>(
    intent: DeskIntentV1,
    kinds: readonly K[],
    current = this.watch(),
    allow?: (reply: DeskResponseV1) => boolean,
  ): Promise<Reply<K>> {
    const port = this.port;
    if (!port || !this.available || !current()) return ignored;
    let reply: DeskResponseV1;
    try {
      reply = await port.call(intent);
    } catch {
      const mutation = ![
        "list",
        "find",
        "held_list",
        "confirm_delete",
        "desk_threads",
        "moment_ledger",
      ].includes(intent.kind);
      return current() ? rejected(mutation ? "unknown" : "busy") : ignored;
    }
    if (!current() && !allow?.(reply)) return ignored;
    if (reply.kind === "error") return rejected(refusal(reply.error));
    if (!kinds.some((kind) => kind === reply.kind)) return rejected("busy");
    return { ok: true, value: reply as Extract<DeskResponseV1, { kind: K }> };
  }

  private owns(desks: readonly WorkEnvironmentSummary[]) {
    return !this.space || desks.every((desk) => desk.space === this.space);
  }

  async refresh(): Promise<void> {
    const read = ++this.reads;
    const watch = this.watch();
    const current = () => read === this.reads && watch();
    const list: WorkEnvironmentSummary[] = [];
    let after: string | null = null;
    let selected: string | null = null;
    for (let count = 0; count < MAX_DESKS; count += LIST_PAGE) {
      const reply: Reply<"listed"> = await this.call(
        { kind: "list", after, limit: LIST_PAGE },
        ["listed"],
        current,
      );
      if (!reply.ok) {
        if ("refusal" in reply) {
          this.ready = true;
          this.failure = reply.refusal;
        }
        return;
      }
      const page: Extract<DeskResponseV1, { kind: "listed" }> = reply.value;
      if (!this.owns(page.desks)) return;
      if (page.desks.length > LIST_PAGE || (after !== null && page.selected !== selected)) {
        this.failure = "busy";
        this.ready = true;
        return;
      }
      selected = page.selected;
      list.push(...page.desks);
      after = page.next;
      if (after === null) {
        this.select(selected);
        this.held = page.held;
        this.list = list;
        this.order = stableOrder(
          this.order,
          cards(list, selected)
            .filter((one) => !one.archived)
            .map((one) => one.id),
        );
        this.failure = null;
        this.ready = true;
        return;
      }
    }
    this.failure = "full";
    this.ready = true;
  }

  async find(query: string): Promise<{ ok: true; desks: DeskCard[] } | Rejected> {
    const words = bounded(query, QUERY_BYTES);
    if (!words) return { ok: true, desks: [] };
    const reply = await this.call({ kind: "find", query: words, limit: FIND_LIMIT }, ["found"]);
    if (!reply.ok) return reply;
    if (!this.owns(reply.value.desks)) return ignored;
    return {
      ok: true,
      desks: reply.value.desks.slice(0, FIND_LIMIT).map((one) => card(one, this.selected)),
    };
  }

  create(title = ""): Promise<Done> {
    return fitsTitle(title)
      ? this.switchTo({ kind: "create", title })
      : Promise.resolve(rejected("full"));
  }

  open(id: string): Promise<Done> {
    return this.switchTo({ kind: "open", id });
  }

  private async switchTo(
    intent: Extract<DeskIntentV1, { kind: "create" | "open" }>,
  ): Promise<Done> {
    const generation = this.generation;
    const reply = await this.call(
      intent,
      ["selected"],
      this.watch(),
      (answer) =>
        this.generation === generation && answer.kind === "selected" && answer.id === this.selected,
    );
    if (!reply.ok) {
      if ("refusal" in reply) void this.refresh();
      return reply;
    }
    if (intent.kind === "open" && reply.value.id !== intent.id) return rejected("busy");
    this.select(reply.value.id);
    void this.refresh();
    return done;
  }

  async rename(id: string, title: string): Promise<Done> {
    if (!fitsTitle(title)) return rejected("full");
    const desk = this.all.find((one) => one.id === id);
    if (!desk) return rejected("gone");
    const reply = await this.call({ kind: "rename", id, revision: desk.revision, title }, [
      "renamed",
    ]);
    if (reply.ok && reply.value.id !== id) return rejected("busy");
    return this.afterWrite(reply);
  }

  async ask(id: string) {
    const reply = await this.call({ kind: "confirm_delete", id }, ["confirmation"]);
    if (!reply.ok) return reply;
    if (reply.value.id !== id) return rejected("busy");
    return {
      ok: true as const,
      confirmation: reply.value.confirmation,
      unreadable: reply.value.unreadable,
    };
  }

  async remove(id: string, confirmation: string): Promise<Done> {
    return this.afterWrite(await this.call({ kind: "delete", id, confirmation }, ["erased"]));
  }

  async heldList(): Promise<{ ok: true; desks: HeldDeskV1[] } | Rejected> {
    const current = this.watch();
    const list: HeldDeskV1[] = [];
    let after: string | null = null;
    for (let count = 0; count < MAX_DESKS; count += HELD_PAGE) {
      const reply: Reply<"held"> = await this.call(
        { kind: "held_list", after, limit: HELD_PAGE },
        ["held"],
        current,
      );
      if (!reply.ok) return reply;
      const page: Extract<DeskResponseV1, { kind: "held" }> = reply.value;
      if (page.desks.length > HELD_PAGE) return rejected("busy");
      list.push(...page.desks);
      if (page.next === null) return { ok: true, desks: list };
      after = page.next;
    }
    return rejected("full");
  }

  async heldRemove(held: HeldDeskV1): Promise<Done> {
    return this.afterWrite(
      await this.call(
        {
          kind: "held_delete",
          key: held.key,
          confirmation: held.confirmation,
        },
        ["erased"],
      ),
    );
  }

  async heldMove(held: HeldDeskV1, space: string): Promise<Done> {
    if (this.space !== null && space !== this.space) return ignored;
    return this.afterWrite(
      await this.call(
        {
          kind: "held_move",
          key: held.key,
          confirmation: held.confirmation,
          space,
        },
        ["applied"],
      ),
    );
  }

  private async afterWrite(reply: { ok: true } | Rejected): Promise<Done> {
    if (!reply.ok && "ignored" in reply) return reply;
    const generation = this.generation;
    await this.refresh();
    if (this.generation !== generation) return ignored;
    return reply.ok ? done : reply;
  }

  /** Sets an idle desk aside; native refuses one with work still running. */
  async archive(id: string, command = commandId()): Promise<Done> {
    return this.afterWrite(await this.call({ kind: "archive", command, id }, ["applied"]));
  }

  async restore(id: string): Promise<Done> {
    return this.afterWrite(await this.call({ kind: "restore", id }, ["applied"]));
  }

  async move(
    from: string,
    to: DeskDestination,
    items: DeskMoveItem[],
    command = commandId(),
  ): Promise<Moved> {
    return this.moved(await this.call({ kind: "move", command, from, to, items }, ["moved"]));
  }

  /** Everything on one desk lands on another; the first is archived, never deleted. */
  async merge(from: string, into: string, command = commandId()): Promise<Moved> {
    return this.moved(await this.call({ kind: "merge", command, from, into }, ["moved"]));
  }

  private async moved(reply: Reply<"moved">): Promise<Moved> {
    const done = await this.afterWrite(reply.ok ? { ok: true } : reply);
    if (!reply.ok) return reply;
    return done.ok ? { ok: true, to: reply.value.to } : done;
  }

  async openPage(desk: string, page: DeskPageId): Promise<Done> {
    if (this.selected !== null && this.selected !== desk) return ignored;
    const reply = await this.call({ kind: "open_page", desk, page }, ["applied", "selected"]);
    if (!reply.ok) return reply;
    return reply.value.kind === "selected" && reply.value.id !== desk ? rejected("busy") : done;
  }

  /** Brings a kept page back from its captured frame, where it was left. */
  async restorePage(desk: string, page: DeskPageId): Promise<Done> {
    if (this.selected !== null && this.selected !== desk) return ignored;
    const reply = await this.call({ kind: "page_restore", desk, page }, ["applied", "selected"]);
    if (!reply.ok) return reply;
    return reply.value.kind === "selected" && reply.value.id !== desk ? rejected("busy") : done;
  }

  /** One page of a desk's threads, newest moments first. */
  async threads(
    desk: string,
    after: string | null,
    limit = THREAD_PAGE,
  ): Promise<Reply<"threads">> {
    return this.call({ kind: "desk_threads", desk, after, limit }, ["threads"]);
  }

  /** Every host a moment contacted, and how, as native recorded it. */
  async momentLedger(desk: string, moment: string): Promise<Reply<"moment_ledger">> {
    return this.call({ kind: "moment_ledger", desk, moment }, ["moment_ledger"]);
  }

  async moveMoment(desk: string, moment: string, thread: ThreadId): Promise<Done> {
    const reply = await this.call({ kind: "thread_move_moment", desk, moment, thread }, [
      "applied",
    ]);
    return reply.ok ? done : reply;
  }

  async splitMoment(desk: string, moment: string): Promise<Done> {
    const reply = await this.call({ kind: "thread_split", desk, moment }, ["applied"]);
    return reply.ok ? done : reply;
  }

  async pinPage(desk: string, page: DeskPageId, pinned: boolean): Promise<Done> {
    const reply = await this.call({ kind: "page_pin", desk, page, pinned }, ["applied"]);
    return reply.ok ? done : reply;
  }

  observe(disposition: OperationDisposition | null | undefined): DeskNotice | null {
    if (!this.available || !disposition) return null;
    const outcome = disposition.outcome;
    const kind =
      typeof outcome === "object" && "opened_not_kept" in outcome
        ? outcome.opened_not_kept.refusal
        : disposition.reason === "store_outcome_unknown"
          ? "outcome_unknown"
          : null;
    if (kind) this.pageNotKept(kind);
    return kind;
  }

  pageNotKept(kind: DeskNotice = "capacity") {
    if (this.notice?.desk === this.selected && this.notice.kind === kind) return;
    this.notice = { serial: ++this.notices, desk: this.selected, kind };
  }
}

export const desks = new Desks();
