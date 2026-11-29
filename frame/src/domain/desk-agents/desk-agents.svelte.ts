import { SvelteMap } from "svelte/reactivity";
import { commandId } from "$domain/work";
import { commands } from "$shared/ipc/bindings";
import { events } from "$shared/ipc/native-events";
import {
  admit,
  MAX_DESK_AGENTS,
  MAX_RUNNING,
  type AgentIntent,
  type AgentPort,
  type AgentRequest,
  type AgentSnapshot,
  type AskRefusal,
} from "./model";
import { live } from "./live";
import { refusalOf, refusalText } from "./words";
import { activeAsk, answerChoices, type AskSelection } from "./asks";

export const native: AgentPort = {
  call: (intent) => commands.deskAgentCall(intent),
  watch: (changed) =>
    events.deskAgentsChanged.listen(({ payload }) => {
      if (payload) changed(payload);
    }),
};

export type AgentFailure =
  { kind: "refused"; refusal: AskRefusal } | { kind: "failed" } | { kind: "ignored" };
const failed: AgentFailure = { kind: "failed" };
const ignored: AgentFailure = { kind: "ignored" };
const refused = (refusal: AskRefusal): AgentFailure => ({ kind: "refused", refusal });
const unavailable = (reason: AskRefusal) =>
  reason === "private" || reason === "ai_off" || reason === "model";
const ASK_CHARS = 2000;

function askText(text: string): string {
  return Array.from(text.replace(/\s+/gu, " ").trim()).slice(0, ASK_CHARS).join("");
}

const requestVisits = (request: AgentRequest) => [
  ...request.visits,
  ...request.parts.flatMap((part) => part.visits),
];

export class DeskAgents {
  private port: AgentPort | null = null;
  private scope: string | null = null;
  private desk: string | null = null;
  private snapshot = $state.raw<AgentSnapshot | null>(null);
  private blocked = $state(false);
  private generation = 0;
  private reads = 0;
  private subscription = 0;
  private unwatch: (() => void) | null = null;
  private expired = new SvelteMap<string, string>();
  readonly pending = new SvelteMap<string, string | null>();
  stale = $state(false);
  readonly refusalText = refusalText;

  available = $derived(this.snapshot !== null && !this.blocked);
  requests: readonly AgentRequest[] = $derived(
    this.available
      ? (this.snapshot?.requests ?? []).map((request) =>
          request.asks.some((ask) => this.expired.get(ask.id) === request.id)
            ? {
                ...request,
                asks: request.asks.map((ask) =>
                  this.expired.get(ask.id) === request.id
                    ? {
                        ...ask,
                        state: "expired",
                        choices: [],
                        options: [],
                        elsewhere: null,
                        at: 0,
                        of: 0,
                      }
                    : ask,
                ),
              }
            : request,
        )
      : [],
  );
  incomplete = $derived(
    !!this.snapshot && (this.snapshot.unreadable > 0 || this.snapshot.omitted > 0),
  );
  elsewhere = $derived(this.available ? (this.snapshot?.elsewhere ?? []) : []);
  limit: AskRefusal | null = $derived(
    !this.available || !this.snapshot
      ? null
      : this.snapshot.running >= MAX_RUNNING
        ? "running"
        : this.snapshot.requests.length >= MAX_DESK_AGENTS
          ? "full"
          : null,
  );
  driving = $derived(
    this.requests.flatMap((request) =>
      live(request.state)
        ? requestVisits(request).flatMap((visit) =>
            visit.state === "live" && visit.tab ? [visit.tab] : [],
          )
        : [],
    ),
  );

  async connect(port: AgentPort | null): Promise<void> {
    if (this.port === port) return;
    this.unwatch?.();
    this.unwatch = null;
    this.port = port;
    this.clear();
    const subscription = ++this.subscription;
    if (!port) return;
    try {
      const off = await port.watch(({ desk }) => {
        if (subscription === this.subscription && desk === this.desk) void this.refresh();
      });
      if (subscription !== this.subscription) {
        off();
        return;
      }
      this.unwatch = off;
    } catch {
      if (subscription !== this.subscription) return;
    }
    await this.refresh();
  }

  follow(scope: string | null, desk: string | null) {
    if (scope === this.scope && desk === this.desk) return;
    this.scope = scope;
    this.desk = desk;
    this.clear();
    if (this.unwatch) return this.refresh();
  }

  private clear() {
    this.generation++;
    this.snapshot = null;
    this.stale = false;
    this.blocked = false;
    this.pending.clear();
    this.expired.clear();
  }

  watch() {
    const generation = this.generation;
    return () => this.generation === generation;
  }

  async refresh(): Promise<void> {
    const port = this.port;
    const desk = this.desk;
    if (!port || !this.scope || !desk) return;
    const read = ++this.reads;
    const scope = this.watch();
    const current = () => scope() && read === this.reads;
    try {
      const reply = await port.call({ kind: "read", desk });
      if (!current()) return;
      if (reply.kind !== "snapshot" || reply.snapshot.desk !== desk) {
        this.stale = this.snapshot !== null;
        if (reply.kind === "refused" && unavailable(refusalOf(reply.refusal))) this.blocked = true;
        return;
      }
      this.snapshot = admit(reply.snapshot);
      this.stale = false;
      this.blocked = false;
      for (const [id, step] of this.pending) {
        const now = this.snapshot.requests.find((one) => one.id === id);
        if (
          !now ||
          !live(now.state) ||
          (step !== null && !now.asks.some((ask) => ask.id === step && activeAsk(ask)))
        )
          this.pending.delete(id);
      }
      for (const [step, id] of this.expired) {
        const now = this.snapshot.requests.find((one) => one.id === id);
        if (!now?.asks.some((ask) => ask.id === step && activeAsk(ask))) this.expired.delete(step);
      }
    } catch {
      if (current()) this.stale = this.snapshot !== null;
    }
  }

  private async send(intent: AgentIntent) {
    const port = this.port;
    if (!port || !this.available) return ignored;
    if (this.stale) return refused("busy");
    const current = this.watch();
    try {
      const reply = await port.call(intent);
      if (!current()) return ignored;
      return reply.kind === "refused" ? refused(refusalOf(reply.refusal)) : reply;
    } catch {
      return current() ? failed : ignored;
    }
  }

  async ask(text: string) {
    const words = askText(text);
    const desk = this.desk;
    if (!desk) return ignored;
    if (!words) return refused("invalid");
    const reply = await this.send({
      kind: "ask",
      desk,
      command: commandId(),
      text: words,
      context: [],
      about: null,
    });
    if (reply.kind === "failed" || reply.kind === "ignored" || reply.kind === "refused") {
      if (reply.kind !== "ignored") void this.refresh();
      return reply;
    }
    void this.refresh();
    return reply.kind === "admitted" ? reply : refused("unknown");
  }

  private async act(
    intent: AgentIntent,
    request: string,
    receipt: "applied" | "admitted",
    hold: string | null | false = false,
  ) {
    if (this.pending.has(request)) return refused("busy");
    if (hold !== false) this.pending.set(request, hold);
    const current = this.watch();
    const reply = await this.send(intent);
    if (!current()) return ignored;
    if (reply.kind === receipt) {
      void this.refresh();
      return reply;
    }
    if (hold !== false) this.pending.delete(request);
    if (intent.kind === "answer" && reply.kind === "refused" && reply.refusal === "expired")
      this.expired.set(intent.ask, request);
    if (reply.kind !== "ignored") void this.refresh();
    return reply.kind === "failed" || reply.kind === "ignored" || reply.kind === "refused"
      ? reply
      : refused("unknown");
  }

  stop(request: string) {
    if (!this.desk || !this.requests.some((one) => one.id === request && live(one.state)))
      return Promise.resolve(refused("not_waiting"));
    return this.act(
      { kind: "stop", desk: this.desk, request, command: commandId() },
      request,
      "applied",
      null,
    );
  }

  answer(request: string, ask: string, selection: AskSelection) {
    const item = this.requests
      .find((one) => one.id === request)
      ?.asks.find((one) => one.id === ask);
    if (!this.desk || !item || !activeAsk(item)) return Promise.resolve(refused("not_waiting"));
    if (!answerChoices(item).includes(selection)) return Promise.resolve(refused("invalid"));
    const named = typeof selection === "string";
    return this.act(
      {
        kind: "answer",
        desk: this.desk,
        command: commandId(),
        request,
        ask,
        choice: named ? selection : null,
        option: named ? null : selection,
      },
      request,
      "applied",
      ask,
    );
  }

  again(request: string) {
    const item = this.requests.find((one) => one.id === request);
    if (!this.desk || !item) return Promise.resolve(refused("not_found"));
    if (item.state === "not_started") return this.ask(item.text);
    if (live(item.state) || item.state === "unknown") return Promise.resolve(refused("invalid"));
    return this.act(
      { kind: "again", desk: this.desk, request, command: commandId() },
      request,
      "admitted",
    );
  }

  keepGoing(request: string) {
    if (
      !this.desk ||
      !this.requests.some((one) => one.id === request && one.end?.kind === "budget")
    )
      return Promise.resolve(refused("not_waiting"));
    return this.act(
      { kind: "keep_going", desk: this.desk, request, command: commandId() },
      request,
      "admitted",
    );
  }

  openVisit(request: string, visit: string) {
    const item = this.requests.find((one) => one.id === request);
    if (!this.desk || !item || !requestVisits(item).some((one) => one.id === visit))
      return Promise.resolve(refused("not_found"));
    return this.act({ kind: "open_visit", desk: this.desk, request, visit }, request, "applied");
  }

  forget(request: string) {
    if (!this.desk || !this.requests.some((one) => one.id === request && !live(one.state)))
      return Promise.resolve(refused("not_found"));
    return this.act({ kind: "forget", desk: this.desk, request }, request, "applied");
  }

  async readArtifact(request: string, artifact: string) {
    const made = this.requests
      .find((one) => one.id === request)
      ?.made.find((one) => one.id === artifact);
    if (!this.desk || !made || made.withheld !== "size") return refused("not_found");
    const reply = await this.send({
      kind: "read_artifact",
      desk: this.desk,
      request,
      execution: made.execution,
      artifact,
    });
    return reply.kind === "failed" ||
      reply.kind === "ignored" ||
      reply.kind === "refused" ||
      reply.kind === "artifact"
      ? reply
      : refused("unknown");
  }
}
