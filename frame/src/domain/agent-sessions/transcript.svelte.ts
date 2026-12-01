import { SvelteMap } from "svelte/reactivity";
import type {
  AgentItemV1,
  AgentItemsPageV1,
  AgentRefusalV1,
  AgentRequestV1,
  AgentStateV1,
  AgentStreamV1,
  ItemBody,
} from "$shared/ipc/bindings";
import { itemSize } from "./item-size";
import { agentIntent, agentSessions } from "./sessions.svelte";

const MAX_ITEMS = 2500;
const MAX_TEXT_UNITS = 10 * 1024 * 1024;
const MAX_TEXT = 256 * 1024;
const validSequence = /^(0|[1-9][0-9]{0,19})$/u;

function compare(a: AgentItemV1, b: AgentItemV1) {
  return a.seq.length - b.seq.length || a.seq.localeCompare(b.seq) || a.id.localeCompare(b.id);
}

function append(body: ItemBody, text: string): ItemBody {
  switch (body.kind) {
    case "agent":
      return { ...body, markdown: (body.markdown + text).slice(0, MAX_TEXT) };
    case "reasoning":
      return { ...body, summary: (body.summary + text).slice(0, MAX_TEXT) };
    case "command":
      return { ...body, output_tail: (body.output_tail + text).slice(-MAX_TEXT) };
    default:
      return body;
  }
}

class Transcript {
  private retained = 0;
  readonly items = new SvelteMap<string, AgentItemV1>();
  readonly requests = new SvelteMap<string, AgentRequestV1>();
  readonly settled = new SvelteMap<string, true>();
  readonly diffs = new SvelteMap<string, string>();
  ids = $state.raw<readonly string[]>([]);
  cursor = $state<string | null>(null);
  loading = $state(true);
  paging = $state(false);
  error = $state<AgentRefusalV1 | null>(null);
  state = $state.raw<AgentStateV1 | null>(null);

  get hasEarlierHistory() {
    const first = this.ids[0];
    const seq = first === undefined ? undefined : this.items.get(first)?.seq;
    return !this.loading && !this.error && seq !== undefined && seq !== "0" && seq !== "1";
  }

  merge(items: AgentItemV1[]) {
    let changed = false;
    for (const item of items) {
      if (
        typeof item.seq !== "string" ||
        !validSequence.test(item.seq) ||
        (item.seq.length === 20 && item.seq > "18446744073709551615") ||
        !Number.isSafeInteger(item.rev) ||
        item.rev < 0
      )
        continue;
      const old = this.items.get(item.id);
      if (old && (old.rev >= item.rev || old.seq !== item.seq)) continue;
      this.store(item, old);
      if (!old) changed = true;
    }
    const ordered = changed
      ? [...this.items.values()].sort(compare).map((item) => item.id)
      : this.ids;
    this.prune(ordered);
  }

  private store(item: AgentItemV1, previous?: AgentItemV1) {
    this.retained += itemSize(item.body) - (previous ? itemSize(previous.body) : 0);
    this.items.set(item.id, item);
  }

  private prune(ordered: readonly string[]) {
    let removed = 0;
    for (const id of ordered) {
      if (ordered.length - removed <= MAX_ITEMS && this.retained <= MAX_TEXT_UNITS) break;
      const item = this.items.get(id);
      if (!item) continue;
      this.retained -= itemSize(item.body);
      this.items.delete(id);
      removed += 1;
    }
    if (removed || ordered !== this.ids) this.ids = removed ? ordered.slice(removed) : ordered;
  }

  receive(event: AgentStreamV1) {
    switch (event.kind) {
      case "item":
        this.merge([event.value]);
        break;
      case "delta": {
        const item = this.items.get(event.value.item);
        if (item?.status !== "running" || !event.value.append) break;
        const body = append(item.body, event.value.append.slice(-MAX_TEXT));
        if (body !== item.body) {
          this.store({ ...item, body }, item);
          if (this.retained > MAX_TEXT_UNITS) this.prune(this.ids);
        }
        break;
      }
      case "request":
        if (!this.settled.has(event.value.id)) this.requests.set(event.value.id, event.value);
        break;
      case "settled":
        this.requests.delete(event.value.request);
        if (this.settled.size >= 512) {
          const oldest = this.settled.keys().next().value;
          if (oldest !== undefined) this.settled.delete(oldest);
        }
        this.settled.set(event.value.request, true);
        break;
      case "state":
        this.state = event.value;
        break;
      case "diff":
        if (this.diffs.size >= 8 && !this.diffs.has(event.value.turn)) {
          const oldest = this.diffs.keys().next().value;
          if (oldest !== undefined) this.diffs.delete(oldest);
        }
        this.diffs.set(event.value.turn, event.value.diff.slice(0, 512 * 1024));
        break;
    }
  }

  page(page: AgentItemsPageV1) {
    const oldest = this.ids[0];
    this.merge(page.items);
    this.cursor =
      page.cursor === this.cursor ||
      (this.cursor && oldest && this.ids[0] === oldest) ||
      this.ids.length >= MAX_ITEMS
        ? null
        : page.cursor;
  }
}

let active: Transcript | null = null;
let focusQueue = Promise.resolve();

export function openAgentTranscript(session: string) {
  const transcript = new Transcript();
  active = transcript;

  focusQueue = focusQueue.then(async () => {
    if (active !== transcript) return;
    const result = await agentIntent(
      (client) =>
        client.focus(session, (event) => {
          if (active !== transcript) return;
          transcript.receive(event);
        }),
      session,
    );
    if (active !== transcript) return;
    if (result.kind === "settled") {
      transcript.page(result.value);
      agentSessions.seen(session);
    } else {
      transcript.error = result.reason;
    }
    transcript.loading = false;
  });

  return {
    transcript,
    async older() {
      const before = transcript.cursor;
      if (active !== transcript || !before || transcript.paging) return;
      transcript.paging = true;
      transcript.error = null;
      const result = await agentIntent((client) => client.items(session, before, 100), session);
      if (active !== transcript) return;
      if (result.kind === "settled") transcript.page(result.value);
      else transcript.error = result.reason;
      transcript.paging = false;
    },
    close() {
      transcript.items.clear();
      transcript.requests.clear();
      transcript.settled.clear();
      transcript.diffs.clear();
      transcript.ids = [];
      if (active !== transcript) return;
      active = null;
      focusQueue = focusQueue.then(async () => {
        if (active === null) await agentIntent((client) => client.focus(null, () => {}));
      });
    },
  };
}
