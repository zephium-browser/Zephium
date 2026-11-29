import { commands } from "$shared/ipc/bindings";
import type {
  GithubCallV1 as GithubCall,
  GithubErrorV1 as GithubError,
  GithubKeepV1 as GithubKeep,
  GithubPausedReasonV1 as GithubPausedReason,
  GithubReplyV1 as GithubReply,
  GithubStatusV1,
  ResourceId,
} from "$shared/ipc/bindings";
import { events } from "$shared/ipc/native-events";
import { observe, pause } from "$shared/lib/observe";

type GithubStatus = {
  state: GithubStatusV1;
  login: string | null;
  paused: GithubPausedReason | null;
};
/** A device sign-in under way: the code the person types at GitHub's page. */
type DeviceCode = { code: string; uri: string; expiresAt: number };
type GithubDone = { ok: true } | { ok: false; error: GithubError };

const DEADLINE_MS = 15_000;
/** GitHub's device flow asks to be polled no faster than every five seconds. */
const POLL_MS = 5000;
const MAX_EXPIRY_S = 30 * 60;
const KINDS = new Set(["status", "device", "connected", "error"]);
const STATES = new Set(["disconnected", "connected", "paused"]);
const unavailable: GithubError = { kind: "unavailable" };
/** GitHub's own address for entering a device code: nothing else is shown to be followed. */
const DEVICE_PAGE = /^https:\/\/github\.com\/login\/device\/?$/u;

const isObject = (value: unknown): value is Record<string, unknown> =>
  typeof value === "object" && value !== null;

async function githubCall(profile: string, call: GithubCall, signal?: AbortSignal) {
  const result = await observe(
    Promise.resolve().then(() => commands.githubCall(profile, call)),
    DEADLINE_MS,
    signal,
  );
  if (result.state !== "received") return null;
  const reply = result.value;
  return isObject(reply) && KINDS.has(reply.kind)
    ? reply
    : ({ kind: "error", error: unavailable } as const);
}

const failure = (reply: GithubReply | null): GithubError =>
  reply?.kind === "error" && isObject(reply.error) ? reply.error : unavailable;

/**
 * The profile's GitHub connection as Rust tells it, read again when native says GitHub
 * changed, and the device sign-in that connects it. Signing in is polled at GitHub's pace
 * until it connects, is declined, expires or is cancelled.
 */
export class GithubSession {
  readonly profile: string;
  status = $state.raw<GithubStatus | null>(null);
  device = $state.raw<DeviceCode | null>(null);
  error = $state.raw<GithubError | null>(null);
  busy = $state(false);
  #generation = 0;
  #flow: AbortController | null = null;
  #active = false;
  #stop: (() => void) | null = null;

  constructor(profile: string) {
    this.profile = profile;
  }

  async start(): Promise<void> {
    if (this.#active) return;
    this.#active = true;
    const stop = await events.systemChanged.listen(({ payload }) => {
      if (
        isObject(payload) &&
        payload.profile === this.profile &&
        payload.topics?.includes("github")
      )
        void this.refresh();
    });
    if (!this.#active) return stop();
    this.#stop = stop;
    await this.refresh();
  }

  async refresh(): Promise<void> {
    if (!this.#active) return;
    const generation = ++this.#generation;
    const reply = await githubCall(this.profile, { kind: "status" });
    if (generation !== this.#generation || !this.#active) return;
    if (reply?.kind !== "status" || !STATES.has(reply.state)) {
      this.error = failure(reply);
      return;
    }
    this.error = null;
    this.status = {
      state: reply.state,
      login: typeof reply.login === "string" ? reply.login : null,
      paused: reply.paused_reason ?? null,
    };
  }

  /** Starts a device sign-in and waits for it to settle. Asked again, the earlier one stops. */
  async connect(): Promise<GithubDone> {
    this.cancel();
    const flow = new AbortController();
    this.#flow = flow;
    this.error = null;
    const started = await githubCall(this.profile, { kind: "connect_device" }, flow.signal);
    if (flow.signal.aborted) return { ok: false, error: { kind: "expired" } };
    if (
      started?.kind !== "device" ||
      typeof started.user_code !== "string" ||
      !DEVICE_PAGE.test(started.verification_uri) ||
      typeof started.flow !== "string" ||
      !Number.isFinite(started.expires_in)
    )
      return this.#end(flow, { ok: false, error: failure(started) });
    const expiresAt = Date.now() + Math.min(MAX_EXPIRY_S, Math.max(0, started.expires_in)) * 1000;
    this.device = { code: started.user_code, uri: started.verification_uri, expiresAt };
    return this.#poll(flow, started.flow, expiresAt);
  }

  async #poll(flow: AbortController, id: ResourceId, expiresAt: number): Promise<GithubDone> {
    while (!flow.signal.aborted) {
      if (Date.now() >= expiresAt)
        return this.#end(flow, { ok: false, error: { kind: "expired" } });
      await pause(POLL_MS, flow.signal);
      if (flow.signal.aborted) break;
      const reply = await githubCall(this.profile, { kind: "poll_device", flow: id }, flow.signal);
      if (flow.signal.aborted) break;
      if (reply?.kind === "connected") {
        this.#end(flow, { ok: true });
        await this.refresh();
        return { ok: true };
      }
      // Unanswered or still waiting on the person: ask again at the same pace.
      if (reply === null || (reply.kind === "error" && reply.error?.kind === "pending")) continue;
      return this.#end(flow, { ok: false, error: failure(reply) });
    }
    return { ok: false, error: { kind: "expired" } };
  }

  #end(flow: AbortController, done: GithubDone): GithubDone {
    if (this.#flow !== flow) return done;
    this.#flow = null;
    this.device = null;
    if (!done.ok) this.error = done.error;
    return done;
  }

  /** Stops a sign-in under way. A code already shown stops being asked about. */
  cancel() {
    this.#flow?.abort();
    this.#flow = null;
    this.device = null;
  }

  importGh(): Promise<GithubDone> {
    return this.#run({ kind: "import_gh" }, ["connected", "status"]);
  }

  disconnect(): Promise<GithubDone> {
    return this.#run({ kind: "disconnect" }, ["status"]);
  }

  /** Reads a linked task's GitHub state again, or every linked task's. */
  refreshLinks(task: ResourceId | null = null): Promise<GithubDone> {
    return this.#run({ kind: "refresh", task }, ["status"]);
  }

  /** Settles a link whose GitHub state and the task disagree, keeping one side. */
  resolve(link: ResourceId, keep: GithubKeep): Promise<GithubDone> {
    return this.#run({ kind: "resolve", link, keep }, ["status"]);
  }

  async #run(call: GithubCall, accepted: GithubReply["kind"][]): Promise<GithubDone> {
    if (this.busy) return { ok: false, error: unavailable };
    this.busy = true;
    try {
      const reply = await githubCall(this.profile, call);
      if (reply === null) {
        void this.refresh();
        return { ok: false, error: unavailable };
      }
      if (!accepted.includes(reply.kind) || reply.kind === "error")
        return { ok: false, error: failure(reply) };
      await this.refresh();
      return { ok: true };
    } finally {
      this.busy = false;
    }
  }

  dispose() {
    this.cancel();
    this.#active = false;
    this.#generation++;
    this.#stop?.();
    this.#stop = null;
  }
}
