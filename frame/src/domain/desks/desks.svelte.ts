import { untrack } from "svelte";
import { SvelteMap } from "svelte/reactivity";
import {
  commands,
  type DeskIntentV1,
  type DeskPageId,
  type DeskResponseV1,
  type DeskSaveRefusal,
  type OperationDisposition,
  type WorkEnvironmentSummary,
} from "$shared/ipc/bindings";
import { refusal, type DeskRefusal } from "./model";
import { NativeDeskPlacement } from "./native-placement.svelte";
import { DeskPlacements, type DeskPlacementPort } from "./placement.svelte";

type DeskPort = { call: typeof commands.deskCall };
type PlacementOverride = (desk: string) => DeskPlacementPort;
type PlacementSession = { model: DeskPlacements; native: NativeDeskPlacement | null };
type Rejected = { ok: false; refusal: DeskRefusal } | { ok: false; ignored: true };
type Reply<K extends DeskResponseV1["kind"]> =
  { ok: true; value: Extract<DeskResponseV1, { kind: K }> } | Rejected;
type Done = { ok: true } | Rejected;
export type SearchMark = "unsaved" | "failed";
type DeskNotice = DeskSaveRefusal | "outcome_unknown";

const LIST_PAGE = 32;
const MAX_DESKS = 2048;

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
  private scope = $state<string | null>(null);
  private space: string | null = null;
  private generation = 0;
  private revision = 0;
  private reads = 0;
  private notices = 0;
  private selectedDesk = $state<string | null>(null);
  failure = $state<DeskRefusal | null>(null);
  notice = $state.raw<{ serial: number; desk: string | null; kind: DeskNotice } | null>(null);

  // Overrides used by the development look.
  readonly pages = new SvelteMap<string, string>();
  readonly marks = new SvelteMap<string, SearchMark>();

  available = $derived(this.port !== null && this.scope !== null);
  get selected() {
    return this.selectedDesk;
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
    this.select(null);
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
      const mutation = intent.kind !== "list";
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
          this.failure = reply.refusal;
        }
        return;
      }
      const page: Extract<DeskResponseV1, { kind: "listed" }> = reply.value;
      if (!this.owns(page.desks)) return;
      if (page.desks.length > LIST_PAGE || (after !== null && page.selected !== selected)) {
        this.failure = "busy";
        return;
      }
      selected = page.selected;
      after = page.next;
      if (after === null) {
        this.select(selected);
        this.failure = null;
        return;
      }
    }
    this.failure = "full";
  }

  async open(id: string): Promise<Done> {
    const generation = this.generation;
    const reply = await this.call(
      { kind: "open", id },
      ["selected"],
      this.watch(),
      (answer) =>
        this.generation === generation && answer.kind === "selected" && answer.id === this.selected,
    );
    if (!reply.ok) {
      if ("refusal" in reply) void this.refresh();
      return reply;
    }
    if (reply.value.id !== id) return rejected("busy");
    this.select(reply.value.id);
    void this.refresh();
    return done;
  }

  async openPage(desk: string, page: DeskPageId): Promise<Done> {
    if (this.selected !== null && this.selected !== desk) return ignored;
    const reply = await this.call({ kind: "open_page", desk, page }, ["applied", "selected"]);
    if (!reply.ok) return reply;
    return reply.value.kind === "selected" && reply.value.id !== desk ? rejected("busy") : done;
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
