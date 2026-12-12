import {
  commands,
  type PageAssistAttachV1,
  type PageAssistChangedV1,
  type PageAssistCiteV1,
  type PageAssistDecisionV1,
  type PageAssistFaultV1,
  type PageAssistPastV1,
  type PageAssistPickV1,
  type PageAssistStatusV1,
  type PageAssistSuggestionV1,
  type PageStylesV1,
} from "$shared/ipc/bindings";
import { events } from "$shared/ipc/native-events";
import { EMPTY, askedBy, fold, latestReply, open, type Conversation } from "./conversation";
import type { Arrival } from "./markdown";

/** Rust holds the same bound, in UTF-8 bytes; a character is at most four. */
export const MESSAGE_LIMIT = 2048;
/** The latest deltas of a streaming text that still ink in. */
const FRESH = 3;
const MAX_ATTACHMENTS = 6;
const MAX_OTHERS = 3;
// The native picker drops the oldest mark if a tab exceeds this limit.
const MAX_PICKS_PER_TAB = 3;

/** A picked element, with the address its page had when it was picked. */
export type Pick = PageAssistPickV1 & { url: string | null };

const quietly = <T>(promise: Promise<T>, fallback: T) => promise.catch(() => fallback);

/**
 * The panel's view of a Space's conversation. Rust owns it; this follows the
 * Space and the tab in front, takes Rust's snapshot, and folds each event once,
 * in `seq` order. Anything it cannot fold in order sends it back to the
 * snapshot. The composer's own choices (the page chip, the selection, picked
 * elements) live here until they are sent.
 */
export class AssistSession {
  space = $state<string | null>(null);
  tab = $state<string | null>(null);
  status = $state.raw<PageAssistStatusV1 | null>(null);
  conversation = $state.raw<Conversation>(EMPTY);
  /** The first read of this Space has not come back yet. */
  loading = $state(false);
  /** Rust could not be reached. */
  unavailable = $state(false);
  /** The words each streaming text block received last, by `reply:block`. */
  arrivals = $state.raw<Readonly<Record<string, readonly Arrival[]>>>({});
  picks = $state.raw<Pick[]>([]);
  private activePick = $state.raw<{ tab: string; url: string | null } | null>(null);
  // Choosing the same attachment again while Send is pending is a new choice.
  private omittedPage = $state<symbol | null>(null);
  private chosenSelection = $state<symbol | null>(null);
  private extraTabs = $state.raw<{ id: string }[]>([]);
  readonly others = $derived(this.extraTabs.map((tab) => tab.id));
  /** Why the last message or pick did not start. */
  notice = $state.raw<PageAssistFaultV1 | null>(null);
  private pendingQuestion = $state<symbol | null>(null);
  styles = $state.raw<PageStylesV1 | null>(null);
  past = $state.raw<PageAssistPastV1[] | null>(null);

  // A status refresh (for example on focus) keeps the same Space.
  private spaceVersion = 0;
  private historyRead: symbol | null = null;
  private generation = 0;
  private queue: PageAssistChangedV1[] | null = null;
  private stopListening: (() => void) | null = null;
  private active = false;

  constructor(readonly profile: string) {}

  get picking() {
    return this.activePick?.tab ?? null;
  }

  get sending() {
    return this.pendingQuestion !== null;
  }

  get latest() {
    return latestReply(this.conversation);
  }

  /** A reply is working or waiting on the person: Send becomes Stop. */
  get busy(): boolean {
    const latest = this.latest;
    return !!latest && open(latest);
  }

  get pageOff() {
    return this.omittedPage !== null;
  }

  set pageOff(off: boolean) {
    this.omittedPage = off ? Symbol() : null;
  }

  get selectionOn() {
    return this.chosenSelection !== null;
  }

  set selectionOn(on: boolean) {
    if (on && !this.selectionOn && this.attachmentsFull) return;
    this.chosenSelection = on ? Symbol() : null;
  }

  /** The page in front can go along with a message. */
  get attachable(): boolean {
    return this.status?.availability === "ready" && !!this.status.page;
  }

  // A pick already in progress needs a place when it comes back.
  private get chosenCount() {
    const selection = this.selectionOn && this.status?.selection ? 1 : 0;
    return this.others.length + this.picks.length + selection + (this.picking ? 1 : 0);
  }

  get pageAttached(): boolean {
    // Following the foreground tab must never displace a deliberate attachment.
    return this.attachable && !this.pageOff && this.chosenCount < MAX_ATTACHMENTS;
  }

  get attachmentsFull() {
    return this.chosenCount + (this.pageAttached ? 1 : 0) >= MAX_ATTACHMENTS;
  }

  get canAttachTab() {
    return !this.attachmentsFull && this.others.length < MAX_OTHERS;
  }

  get canPick() {
    return (
      !!this.status?.can_pick &&
      !this.picking &&
      !this.attachmentsFull &&
      this.picks.length < MAX_ATTACHMENTS - 2 &&
      this.picks.filter((pick) => pick.tab === this.tab).length < MAX_PICKS_PER_TAB
    );
  }

  /** A message can be sent at all: a conversation exists and the panel can talk. */
  get talks(): boolean {
    if (!this.status) return false;
    const availability = this.status.availability;
    return (
      !!this.conversation.id &&
      availability !== "ai_off" &&
      availability !== "private" &&
      availability !== "no_model"
    );
  }

  /** Listening starts before anything is read, so no event falls between. */
  async start() {
    if (this.active) return;
    this.active = true;
    const stop = await events.pageAssistChanged.listen(({ payload }) => this.receive(payload));
    if (!this.active) {
      stop();
      return;
    }
    this.stopListening = stop;
  }

  /** The Space and the tab in front. A new Space starts from its own snapshot. */
  follow(space: string | null, tab: string | null) {
    if (space !== this.space) {
      this.cancelPick();
      if (this.space) void quietly(commands.pageAssistClose(this.space), false);
      this.leaveSpace();
      this.space = space;
      this.tab = tab;
      this.status = null;
      this.conversation = EMPTY;
      this.arrivals = {};
      this.picks = [];
      this.extraTabs = [];
      this.past = null;
      this.reset();
      this.queue = null;
      this.unavailable = false;
      this.loading = space !== null;
      if (space !== null) void this.read();
      return;
    }
    if (tab === this.tab) return;
    this.cancelPick();
    this.tab = tab;
    this.status = null;
    this.pageOff = false;
    this.selectionOn = false;
    this.clearStyles();
    if (tab && this.others.includes(tab)) this.detachTab(tab);
    void this.read();
  }

  /** Reads what is true now, without losing the conversation. */
  refresh() {
    if (this.space) void this.read();
  }

  private reset() {
    this.pageOff = false;
    this.selectionOn = false;
    this.notice = null;
  }

  private async read() {
    const space = this.space;
    const tab = this.tab;
    if (!space) return;
    const generation = ++this.generation;
    this.queue ??= [];
    let status: PageAssistStatusV1;
    try {
      status = await commands.pageAssistStatus(space, tab);
    } catch {
      if (generation !== this.generation) return;
      this.unavailable = true;
      this.loading = false;
      this.flush();
      return;
    }
    if (generation !== this.generation) return;
    this.unavailable = !status.conversation.id && status.availability === "unavailable";
    // A site may have saved styles even when none are enabled.
    const refreshStyles = status.styled || this.styles !== null || this.styleRequest !== null;
    if (status.page?.host !== this.status?.page?.host) this.clearStyles();
    this.status = status;
    if (status.conversation.id !== this.conversation.id) {
      this.pendingQuestion = null;
      this.arrivals = {};
      this.cancelPick();
    }
    this.conversation = status.conversation;
    if (!status.selection) this.selectionOn = false;
    this.loading = false;
    this.flush();
    if (refreshStyles && tab) void this.readStyles();
  }

  private flush() {
    const queued = this.queue ?? [];
    this.queue = null;
    for (const event of queued) this.receive(event);
  }

  private receive(event: PageAssistChangedV1) {
    if (event.space !== this.space) return;
    if (this.queue) {
      this.queue.push(event);
      return;
    }
    const before = this.conversation;
    const next = fold(before, event);
    if (next === "reload") {
      this.refresh();
      return;
    }
    if (!next) return;
    this.conversation = next;
    this.track(before, event);
    const kind = event.kind;
    if (
      kind.type === "block" &&
      kind.value.kind === "style" &&
      kind.value.style.state === "applied"
    )
      void this.readStyles();
  }

  /** Keeps the last few deltas of each streaming block, so their words can ink in. */
  private track(before: Conversation, event: PageAssistChangedV1) {
    const kind = event.kind;
    if (kind.type === "text") {
      const reply = before.messages.find((message) => message.id === event.reply);
      const block = reply?.kind === "reply" ? reply.blocks[kind.block] : undefined;
      const at = block?.kind === "text" ? block.text.length : 0;
      const key = `${event.reply}:${kind.block}`;
      const known = this.arrivals[key] ?? [];
      this.arrivals = {
        ...this.arrivals,
        [key]: [...known, { at, length: kind.delta.length }].slice(-FRESH),
      };
    } else if (kind.type === "done" || kind.type === "failed" || kind.type === "cancelled") {
      const prefix = `${event.reply}:`;
      if (Object.keys(this.arrivals).some((key) => key.startsWith(prefix)))
        this.arrivals = Object.fromEntries(
          Object.entries(this.arrivals).filter(([key]) => !key.startsWith(prefix)),
        );
    }
  }

  private attachments(): PageAssistAttachV1[] {
    const tab = this.tab;
    const out: PageAssistAttachV1[] = [];
    if (tab && this.pageAttached) out.push({ kind: "page", tab });
    for (const other of this.others) if (other !== tab) out.push({ kind: "page", tab: other });
    if (tab && this.selectionOn && this.status?.selection) out.push({ kind: "selection", tab });
    for (const pick of this.picks) out.push({ kind: "element", tab: pick.tab, pick: pick.pick });
    return out;
  }

  /** True when Rust admitted a question for the conversation still on screen. */
  async ask(text: string, suggestion: PageAssistSuggestionV1 | null = null): Promise<boolean> {
    const words = text.trim().slice(0, MESSAGE_LIMIT);
    const space = this.space;
    if (!space || (!words && !suggestion) || this.busy || !this.talks || this.sending) return false;
    const attachments = this.attachments();
    if (attachments.length > MAX_ATTACHMENTS) {
      this.notice = { reason: "invalid" };
      return false;
    }
    return this.send(space, words, suggestion, attachments, true);
  }

  /** Sends the message a reply answered again, with the pages it had. */
  async retry(reply: number): Promise<boolean> {
    const space = this.space;
    const asked = askedBy(this.conversation, reply);
    if (!space || !asked || this.busy || this.sending) return false;
    const attachments = asked.attachments.flatMap<PageAssistAttachV1>((attachment) =>
      attachment.kind === "page"
        ? [{ kind: "page", tab: attachment.tab }]
        : attachment.kind === "selection"
          ? [{ kind: "selection", tab: attachment.tab }]
          : [],
    );
    return this.send(space, asked.text, asked.suggestion, attachments, false);
  }

  private async send(
    space: string,
    text: string,
    suggestion: PageAssistSuggestionV1 | null,
    attachments: PageAssistAttachV1[],
    composed: boolean,
  ): Promise<boolean> {
    const question = Symbol();
    this.pendingQuestion = question;
    this.notice = null;
    // What was attached as it was sent; anything chosen meanwhile stays.
    const sent = {
      picks: this.picks,
      others: this.extraTabs,
      pageOff: this.omittedPage,
      selectionOn: this.chosenSelection,
    };
    try {
      const response = await commands.pageAssistAsk({
        space,
        conversation: this.conversation.id,
        text,
        suggestion,
        attachments,
      });
      const admitted =
        response.reply !== null &&
        Number.isSafeInteger(response.reply) &&
        response.reply > 0 &&
        response.fault === null;
      // Native consumes element IDs on admission, even if another chat is now open.
      if (composed && admitted && sent.picks.length)
        this.picks = this.picks.filter((pick) => !sent.picks.includes(pick));
      if (this.pendingQuestion !== question) return false;
      if (!admitted) {
        this.notice = response.fault ?? { reason: "unavailable" };
        if (response.fault?.reason === "invalid") this.refresh();
        return false;
      }
      if (composed) {
        this.extraTabs = this.extraTabs.filter((tab) => !sent.others.includes(tab));
        if (this.omittedPage === sent.pageOff) this.pageOff = false;
        if (this.chosenSelection === sent.selectionOn) this.selectionOn = false;
      }
      return true;
    } catch {
      if (this.pendingQuestion === question) this.notice = { reason: "unavailable" };
      return false;
    } finally {
      if (this.pendingQuestion === question) this.pendingQuestion = null;
    }
  }

  stop() {
    if (this.space) void quietly(commands.pageAssistStop(this.space), false);
  }

  /** Brings the cite's page forward when it is behind, then its words into view. */
  async cite(reply: number, cite: PageAssistCiteV1, active: string | null): Promise<boolean> {
    const id = this.conversation.id;
    if (!id) return false;
    if (cite.tab !== active) await quietly(commands.tabsActivate(cite.tab), null);
    return quietly(commands.pageAssistCite(id, reply, cite.n), false);
  }

  focus(reply: number, block: number, n: number | null) {
    const id = this.conversation.id;
    if (id) void quietly(commands.pageAssistFocus(id, reply, block, n), false);
  }

  async decide(reply: number, block: number, decision: PageAssistDecisionV1): Promise<boolean> {
    const id = this.conversation.id;
    return id ? quietly(commands.pageAssistDecide(id, reply, block, decision), false) : false;
  }

  resume(reply: number) {
    const id = this.conversation.id;
    if (id) void quietly(commands.pageAssistResume(id, reply), false);
  }

  /** The new Work's id once it started; the block itself follows by events. */
  async continueWork(reply: number, block: number): Promise<string | null> {
    const id = this.conversation.id;
    if (!id) return null;
    const result = await quietly(commands.pageAssistContinue(id, reply, block), {
      work: null,
      fault: { reason: "unavailable" } as const,
    });
    return result.work;
  }

  /** The person points at a part of the page; it joins the next message. */
  async pick(url: string | null): Promise<void> {
    const space = this.space;
    const tab = this.tab;
    if (!space || !tab || !this.canPick) return;
    const request = { tab, url };
    this.activePick = request;
    this.notice = null;
    const result = await quietly(commands.pageAssistPick(space, tab), {
      pick: null,
      fault: { reason: "unavailable" } as const,
    });
    if (this.activePick !== request) {
      // A late success still owns its outline, even if another pick is using this tab.
      if (result.pick?.tab === tab)
        void quietly(commands.pageAssistDetach(tab, result.pick.pick), false);
      return;
    }
    this.activePick = null;
    if (result.pick) {
      const pick = { ...result.pick, url };
      this.picks = [...this.picks.filter((known) => known.pick !== pick.pick), pick];
    } else if (result.fault) this.notice = result.fault;
  }

  cancelPick() {
    const tab = this.picking;
    if (!tab) return;
    this.activePick = null;
    void quietly(commands.pageAssistPickCancel(tab), false);
  }

  detach(pick: Pick) {
    this.picks = this.picks.filter((known) => known !== pick);
    void quietly(commands.pageAssistDetach(pick.tab, pick.pick), false);
  }

  /** Another of the Space's tabs goes along with the next message; the one in front is the page chip. */
  attachTab(tab: string) {
    if (tab === this.tab) this.pageOff = false;
    else if (this.canAttachTab && !this.others.includes(tab))
      this.extraTabs = [...this.extraTabs, { id: tab }];
  }

  detachTab(tab: string) {
    this.extraTabs = this.extraTabs.filter((other) => other.id !== tab);
  }

  /** Picks on a page that navigated or closed went with it, as did closed tabs. */
  forget(urlOf: (tab: string) => string | null | undefined) {
    const request = this.activePick;
    if (request && urlOf(request.tab) !== request.url) this.cancelPick();
    const kept = this.picks.filter((pick) => urlOf(pick.tab) === pick.url);
    if (kept.length !== this.picks.length) this.picks = kept;
    const open = this.extraTabs.filter((tab) => urlOf(tab.id) !== undefined);
    if (open.length !== this.extraTabs.length) this.extraTabs = open;
  }

  async newConversation() {
    const space = this.space;
    if (!space || this.conversation.messages.length === 0) return;
    const created = await quietly(commands.pageAssistNew(space), false);
    if (created && this.space === space) this.refresh();
  }

  async history() {
    if (!this.space) return;
    const request = Symbol();
    this.historyRead = request;
    const view = await quietly(commands.pageAssistHistory(this.space), null);
    if (request !== this.historyRead) return;
    this.historyRead = null;
    this.past = view?.conversations ?? [];
  }

  async openPast(id: string) {
    const space = this.space;
    if (!space) return false;
    const version = this.spaceVersion;
    const opened = await quietly(commands.pageAssistOpen(space, id), false);
    // A previous visit can change the native selection, but may not close this visit's history.
    if (opened && this.space === space) this.refresh();
    return opened && version === this.spaceVersion;
  }

  async deletePast(id: string) {
    const space = this.space;
    if (!space) return;
    const version = this.spaceVersion;
    const deleted = await quietly(commands.pageAssistDelete(space, id), false);
    if (!deleted || this.space !== space) return;
    if (this.past && version === this.spaceVersion) {
      this.historyRead = null;
      this.past = this.past.filter((entry) => entry.id !== id);
    } else if (this.past || this.historyRead) {
      // The list belongs to a later visit or has not arrived yet.
      void this.history();
    }
    // A status requested before Delete may still contain the deleted chat.
    if (id === this.conversation.id || this.queue) this.refresh();
  }

  deleteCurrent() {
    if (this.conversation.messages.length) return this.deletePast(this.conversation.id);
  }

  private styleRequest: symbol | null = null;

  private clearStyles() {
    this.styleRequest = null;
    this.styles = null;
  }

  private async applyStyles(tab: string, reply: Promise<PageStylesV1>, changed = false) {
    const request = Symbol();
    this.styleRequest = request;
    const view = await quietly(reply, null);
    if (this.styleRequest !== request) {
      // A late edit can have landed after a newer read. Ask the current page what it holds.
      if (changed && this.tab === tab) await this.readStyles();
      return;
    }
    this.styleRequest = null;
    if (view?.tab === tab && this.tab === tab) this.styles = view;
  }

  async readStyles() {
    const tab = this.tab;
    if (tab) await this.applyStyles(tab, commands.pageStyles(tab));
  }

  async toggleStyle(id: string, enabled: boolean) {
    const tab = this.tab;
    if (tab) await this.applyStyles(tab, commands.pageStyleToggle(tab, id, enabled), true);
  }

  async removeStyle(id: string) {
    const tab = this.tab;
    if (tab) await this.applyStyles(tab, commands.pageStyleRemove(tab, id), true);
  }
  private leaveSpace() {
    this.clearStyles();
    this.generation++;
    this.spaceVersion++;
    this.historyRead = null;
    this.pendingQuestion = null;
  }

  dispose() {
    this.cancelPick();
    if (this.space) void quietly(commands.pageAssistClose(this.space), false);
    this.active = false;
    this.leaveSpace();
    this.stopListening?.();
    this.stopListening = null;
    this.queue = null;
    this.space = null;
    this.tab = null;
    this.conversation = EMPTY;
    this.status = null;
  }
}
