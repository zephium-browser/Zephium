import { commands } from "$shared/ipc/bindings";
import type {
  WorkModelEntry,
  WorkModelProvider,
  WorkModelReasoning,
  WorkModelRole,
  WorkModelsFaultV1,
  WorkModelsV1,
} from "$shared/ipc/bindings";
import { events } from "$shared/ipc/native-events";
import { observe } from "$shared/lib/observe";

const TIMEOUT = 9000;
/** A key check asks the provider over the network. */
const KEY_TIMEOUT = 20000;

/**
 * The picker's and Settings → AI's view of models and keys. Rust owns the
 * catalog, the choices and the Keychain; this mirrors its last answer. A key
 * passes through once on its way to the Keychain and is never kept here.
 */
export class ModelsSession {
  models = $state.raw<WorkModelsV1 | null>(null);
  unavailable = $state(false);
  reading = $state(false);
  /** The action in flight, such as `key:anthropic` or `choose:lead`. */
  busy = $state<string | null>(null);
  /** What the last action could not do, with the action it belongs to. */
  fault = $state.raw<{ action: string; fault: WorkModelsFaultV1 } | null>(null);
  /** The models the person's own server serves, once asked. */
  endpoint = $state.raw<WorkModelEntry[]>([]);
  more = $state.raw<WorkModelEntry[]>([]);
  listingMore = $state(false);
  /** The server address last asked for its models; each is asked once. */
  private endpointVersion = 0;
  private listed: string | null = null;
  private readSequence = 0;
  private readPending = false;
  private active = false;
  private generation = 0;
  private stop: (() => void) | null = null;
  private lifetime = new AbortController();
  constructor(readonly profile: string) {}

  /** Subscribe before the first read: a change in between is never lost. */
  async start() {
    if (this.active) return;
    this.active = true;
    const generation = ++this.generation;
    this.lifetime = new AbortController();
    const stop = await events.workModelsChanged.listen(() => void this.read());
    if (!this.active || generation !== this.generation) {
      stop();
      return;
    }
    this.stop = stop;
    await this.read();
  }

  async retry() {
    if (!this.active || !this.unavailable || this.models || this.reading || this.busy) return;
    await this.read();
  }

  private async read() {
    if (this.busy || this.reading) {
      this.readPending = true;
      return;
    }
    this.reading = true;
    const sequence = ++this.readSequence;
    const generation = this.generation;
    const response = await observe(
      Promise.resolve().then(() => commands.workModels(this.profile)),
      TIMEOUT,
      this.lifetime.signal,
    );
    if (generation !== this.generation) return;
    this.reading = false;
    if (sequence === this.readSequence) {
      if (response.state !== "received") this.unavailable = true;
      else this.adopt(response.value);
    }
    // Changes that arrived during the read are answered by one more, not one each.
    if (this.readPending && !this.busy) {
      this.readPending = false;
      void this.read();
    }
  }

  private adopt(response: WorkModelsV1) {
    if (response.version !== 1 || response.profile !== this.profile) {
      this.unavailable = true;
      return;
    }
    if (response.fault === "unavailable") {
      this.unavailable = true;
      return;
    }
    this.unavailable = false;
    const previousBase = this.models?.providers.find((row) => row.provider === "compatible")?.base;
    const nextBase = response.providers.find((row) => row.provider === "compatible")?.base;
    if (previousBase !== nextBase) {
      this.endpoint = [];
      this.listed = null;
      this.endpointVersion++;
      this.more = this.more.filter((item) => item.model.provider !== "compatible");
    }
    // An identical answer is not a change: dependants would ask again for nothing.
    if (this.models && JSON.stringify(this.models) === JSON.stringify(response)) return;
    this.models = response;
  }

  private async act(action: string, request: () => Promise<WorkModelsV1>, timeout = TIMEOUT) {
    if (this.busy) return false;
    this.busy = action;
    this.readSequence++;
    this.fault = null;
    const generation = this.generation;
    const response = await observe(Promise.resolve().then(request), timeout, this.lifetime.signal);
    if (generation !== this.generation) return false;
    this.busy = null;
    if (response.state !== "received") {
      this.fault = { action, fault: "unreachable" };
      if (this.readPending) {
        this.readPending = false;
        void this.read();
      }
      return false;
    }
    this.adopt(response.value);
    // A reply rejected by adopt cannot confirm a write, even if it carries no fault.
    const fault = this.unavailable ? "unavailable" : response.value.fault;
    if (fault) this.fault = { action, fault };
    if (this.readPending) {
      this.readPending = false;
      void this.read();
    }
    return !fault;
  }

  choose(role: WorkModelRole, id: string | null) {
    return this.act(`choose:${role}`, () => commands.workChooseModel(this.profile, role, id));
  }

  /** The lead's effort for this profile; null returns it to each model's default. */
  setEffort(effort: WorkModelReasoning | null) {
    return this.act("effort", () => commands.workSetModelEffort(this.profile, effort));
  }

  /** The key goes straight to Rust, which checks it with the provider first. */
  setKey(provider: WorkModelProvider, key: string) {
    return this.act(
      `key:${provider}`,
      () => commands.workSetProviderKey(this.profile, provider, key),
      KEY_TIMEOUT,
    );
  }

  testKey(provider: WorkModelProvider) {
    return this.act(
      `test:${provider}`,
      () => commands.workTestProviderKey(this.profile, provider),
      KEY_TIMEOUT,
    );
  }

  clearKey(provider: WorkModelProvider) {
    return this.act(`clear:${provider}`, () =>
      commands.workClearProviderKey(this.profile, provider),
    );
  }

  setEndpoint(base: string | null) {
    return this.act("endpoint", () => commands.workSetModelEndpoint(this.profile, base));
  }

  /** The person's own server's models, asked once per address it is set to.
   *  An empty answer or a fault settles it; a new address asks again. */
  async listEndpoint() {
    const base =
      this.models?.providers.find((provider) => provider.provider === "compatible")?.base ?? null;
    if (base === null || base === this.listed) return;
    const version = this.endpointVersion;
    this.listed = base;
    this.endpoint = [];
    const generation = this.generation;
    const response = await observe(
      Promise.resolve().then(() => commands.workMoreModels(this.profile, "compatible")),
      KEY_TIMEOUT,
      this.lifetime.signal,
    );
    if (generation !== this.generation || version !== this.endpointVersion || base !== this.listed)
      return;
    if (response.state === "received" && !response.value.fault)
      this.endpoint = response.value.entries;
  }

  async listMore(providers: readonly WorkModelProvider[]) {
    if (this.listingMore) return;
    this.listingMore = true;
    if (this.fault?.action === "more") this.fault = null;
    const version = this.endpointVersion;
    const generation = this.generation;
    const results = await Promise.all(
      providers.map((provider) =>
        observe(
          Promise.resolve().then(() => commands.workMoreModels(this.profile, provider)),
          KEY_TIMEOUT,
          this.lifetime.signal,
        ),
      ),
    );
    if (generation !== this.generation) return;
    this.listingMore = false;
    const entries = results.flatMap((result) =>
      result.state === "received" && !result.value.fault ? result.value.entries : [],
    );
    this.more =
      version === this.endpointVersion
        ? entries
        : entries.filter((item) => item.model.provider !== "compatible");
    const failed = results.find((result) => result.state !== "received" || result.value.fault);
    if (failed)
      this.fault = {
        action: "more",
        fault: failed.state === "received" ? (failed.value.fault ?? "unreachable") : "unreachable",
      };
  }

  dispose() {
    this.active = false;
    this.generation++;
    this.stop?.();
    this.stop = null;
    this.lifetime.abort();
    this.models = null;
    this.busy = null;
    this.fault = null;
    this.endpoint = [];
    this.more = [];
    this.listingMore = false;
    this.listed = null;
    this.readPending = false;
    this.reading = false;
    this.readSequence++;
  }
}
