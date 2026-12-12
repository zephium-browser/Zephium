import { commands } from "$shared/ipc/bindings";
import type {
  WorkMemoryChangeV1,
  WorkMemoryQueryV1,
  WorkMemoryRefusalV1,
  WorkMemoryResponseV1,
  WorkMemoryV1,
} from "$shared/ipc/bindings";
import { observe } from "$shared/lib/observe";

const TIMEOUT = 9000;

/**
 * What the agent remembers about the person, as Rust keeps it: all of it for
 * Settings, or one work's for the canvas. A change shows once Rust answers.
 */
export class WorkMemorySession {
  memories = $state.raw<WorkMemoryV1[]>([]);
  loaded = $state(false);
  unavailable = $state(false);
  busy = $state(false);
  /** Why the last fact written was refused. */
  refused = $state<WorkMemoryRefusalV1 | null>(null);
  private query: WorkMemoryQueryV1;
  private generation = 0;
  private reads = 0;
  private lifetime = new AbortController();
  constructor(
    readonly profile: string,
    query: Partial<WorkMemoryQueryV1> = {},
  ) {
    this.query = { query: query.query ?? null, work: query.work ?? null };
  }

  async start() {
    const generation = ++this.generation;
    this.lifetime = new AbortController();
    await this.read(generation);
  }

  /** Reads again, keeping what is shown until the answer comes. */
  refresh() {
    return this.read();
  }

  search(text: string) {
    this.query = { ...this.query, query: text.trim() || null };
    return this.refresh();
  }

  async change(change: WorkMemoryChangeV1) {
    if (this.busy) return false;
    this.busy = true;
    const query = this.query;
    const generation = this.generation;
    const ok = await this.settle(
      generation,
      () => commands.workChangeMemory(this.profile, query, change),
      query,
    );
    if (generation === this.generation) this.busy = false;
    return ok && !this.refused;
  }

  /** One read of the list; only the newest read may show its answer. */
  private read(generation = this.generation) {
    const query = this.query;
    const read = ++this.reads;
    return this.settle(
      generation,
      () => commands.workMemories(this.profile, query),
      query,
      () => read === this.reads,
    );
  }

  private async settle(
    generation: number,
    request: () => Promise<WorkMemoryResponseV1>,
    query: WorkMemoryQueryV1,
    current?: () => boolean,
  ) {
    const response = await observe(Promise.resolve().then(request), TIMEOUT, this.lifetime.signal);
    if (generation !== this.generation || (current && !current())) return false;
    if (
      response.state !== "received" ||
      response.value.version !== 1 ||
      response.value.profile !== this.profile ||
      response.value.error
    ) {
      this.unavailable = true;
      return false;
    }
    if (!current) {
      this.refused = response.value.refused;
      if (query !== this.query) {
        if (!this.refused) void this.refresh();
        return true;
      }
      if (!this.refused) this.reads++;
    }
    this.unavailable = false;
    this.loaded = true;
    this.refused = response.value.refused;
    this.memories = response.value.memories;
    return true;
  }

  dispose() {
    this.generation++;
    this.lifetime.abort();
    this.busy = false;
  }
}
