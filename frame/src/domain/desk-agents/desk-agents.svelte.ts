import { SvelteMap } from "svelte/reactivity";
import type { AgentPort } from "$shared/ipc/desk-agent-wire";
import { live } from "./live";
import { agentRefusalText } from "./words";
import {
  admit,
  ASK_BYTES,
  MAX_DESK_AGENTS,
  MAX_RUNNING,
  type AgentAnswer,
  type AgentElsewhere,
  type AgentIntent,
  type AgentRequest,
  type AgentSnapshot,
  type AskChoice,
  type AskRefusal,
} from "./model";

export type { AgentPort };

export type Asked = { ok: true; request: string } | { ok: false; refusal: AskRefusal | null };
export type Done = { ok: true } | { ok: false; refusal: AskRefusal | null };

const EMPTY: AgentSnapshot = { desk: null, requests: [], elsewhere: [], running: 0 };
const encoder = new TextEncoder();

/** The words asked, whitespace folded and cut to what native takes. */
export function askText(text: string): string {
  let out = "";
  let bytes = ASK_BYTES;
  for (const char of text.replace(/\s+/gu, " ").trim()) {
    bytes -= encoder.encode(char).length;
    if (bytes < 0) break;
    out += char;
  }
  return out;
}

/** In production there is no port yet: the agent is not available and nothing of it is drawn. */
export class DeskAgents {
  private port = $state.raw<AgentPort | null>(null);
  private scope = $state<string | null>(null);
  private desk = $state<string | null>(null);
  private snapshot = $state.raw<AgentSnapshot>(EMPTY);
  private generation = 0;
  private reads = 0;
  private unwatch: (() => void) | null = null;
  /** Requests a stop or an answer was sent for and native has not yet settled. */
  readonly pending = new SvelteMap<string, string | null>();

  /** The agent can take requests on this desk: native offers it, and a desk is in front. */
  available = $derived(this.port !== null && this.scope !== null && this.desk !== null);
  requests: readonly AgentRequest[] = $derived(this.available ? this.snapshot.requests : []);
  elsewhere: readonly AgentElsewhere[] = $derived(this.available ? this.snapshot.elsewhere : []);
  running = $derived(this.available ? this.snapshot.running : 0);
  /** Said before asking, from what native last reported; native still decides. */
  limit: AskRefusal | null = $derived(
    !this.available
      ? null
      : this.snapshot.running >= MAX_RUNNING
        ? "running"
        : this.snapshot.requests.length >= MAX_DESK_AGENTS
          ? "full"
          : null,
  );
  /** Tabs of this desk the agent is using now. */
  driving: readonly string[] = $derived(
    this.requests.flatMap((request) =>
      live(request.state)
        ? request.parts.flatMap((part) =>
            part.visits.flatMap((visit) =>
              visit.state === "live" && visit.tab ? [visit.tab] : [],
            ),
          )
        : [],
    ),
  );

  /** Why a request was or would be refused, in the person's words. */
  refusalText(refusal: AskRefusal): string {
    return agentRefusalText[refusal]();
  }

  connect(port: AgentPort | null) {
    this.unwatch?.();
    this.unwatch = null;
    this.port = port;
    this.clear();
    if (port) this.unwatch = port.watch(() => void this.refresh());
    void this.refresh();
  }

  follow(scope: string | null, desk: string | null) {
    if (scope === this.scope && desk === this.desk) return;
    this.scope = scope;
    this.desk = desk;
    this.clear();
    void this.refresh();
  }

  private clear() {
    this.generation++;
    this.snapshot = EMPTY;
    this.pending.clear();
  }

  /** True only while the scope and the desk are still the ones that sent the intent. */
  private watch(): () => boolean {
    const generation = this.generation;
    return () => this.generation === generation;
  }

  async refresh(): Promise<void> {
    const port = this.port;
    const scope = this.scope;
    const desk = this.desk;
    if (!port || !scope || !desk) return;
    const read = ++this.reads;
    const current = this.watch();
    let next: AgentSnapshot;
    try {
      next = admit(await port.read(scope, desk));
    } catch {
      return;
    }
    // A newer read outranks an older one, and nothing from another desk is drawn here.
    if (!current() || read !== this.reads || next.desk !== desk) return;
    this.snapshot = next;
    // A stop settles once the request ends; an answer once its ask is no longer waiting.
    for (const [id, ask] of [...this.pending]) {
      const now = next.requests.find((one) => one.id === id);
      const asked = now?.ask;
      const settled =
        !now ||
        !live(now.state) ||
        (ask !== null && (!asked || asked.id !== ask || asked.state !== "waiting"));
      if (settled) this.pending.delete(id);
    }
  }

  private async send(intent: AgentIntent): Promise<AgentAnswer | null> {
    const port = this.port;
    if (!port || !this.available) return null;
    const current = this.watch();
    let answer: AgentAnswer;
    try {
      answer = await port.call(intent);
    } catch {
      return current() ? { kind: "refused", refusal: "unknown" } : null;
    }
    if (!current()) return null;
    void this.refresh();
    return answer;
  }

  /** Admission is not success: the request is drawn from what native reports next. */
  async ask(text: string): Promise<Asked> {
    const words = askText(text);
    const desk = this.desk;
    if (!words || !desk) return { ok: false, refusal: null };
    const answer = await this.send({ kind: "ask", desk, text: words });
    if (!answer) return { ok: false, refusal: null };
    if (answer.kind === "admitted") return { ok: true, request: answer.request };
    return { ok: false, refusal: answer.kind === "refused" ? answer.refusal : "busy" };
  }

  private async act(
    request: string,
    intent: (desk: string) => AgentIntent,
    hold: string | null | false = false,
  ): Promise<Done> {
    const desk = this.desk;
    if (!desk || !this.requests.some((one) => one.id === request))
      return { ok: false, refusal: null };
    const current = this.watch();
    if (hold !== false) {
      if (this.pending.has(request)) return { ok: false, refusal: "busy" };
      this.pending.set(request, hold);
    }
    const answer = await this.send(intent(desk));
    if (answer?.kind === "applied" || answer?.kind === "admitted") return { ok: true };
    if (hold !== false && current()) this.pending.delete(request);
    return { ok: false, refusal: answer?.kind === "refused" ? answer.refusal : null };
  }

  stop(request: string) {
    return this.act(request, (desk) => ({ kind: "stop", desk, request }), null);
  }

  answer(request: string, ask: string, choice: AskChoice) {
    return this.act(request, (desk) => ({ kind: "answer", desk, request, ask, choice }), ask);
  }

  again(request: string) {
    return this.act(request, (desk) => ({ kind: "again", desk, request }));
  }

  keepGoing(request: string) {
    return this.act(request, (desk) => ({ kind: "keep_going", desk, request }));
  }

  openVisit(request: string, visit: string) {
    return this.act(request, (desk) => ({ kind: "open_visit", desk, request, visit }));
  }

  forget(request: string) {
    return this.act(request, (desk) => ({ kind: "forget", desk, request }));
  }
}
