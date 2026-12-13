import { SvelteMap, SvelteSet } from "svelte/reactivity";
import { commands } from "$shared/ipc/bindings";
import type {
  WorkFailureV1,
  WorkHumanAccountV1,
  WorkHumanCheckOutcomeV1,
  WorkHumanPageIdV1,
  WorkHumanPageV1,
  WorkHumanRegionV1,
  WorkHumanResponseV1,
} from "$shared/ipc/bindings";
import { events } from "$shared/ipc/native-events";
import { observe } from "$shared/lib/observe";

export type WorkHumanFailure = WorkFailureV1 | "transport";
/** A page still held for a person; `released` and `reading` are settled states. */
const held = (page: WorkHumanPageV1) => page.phase !== "reading" && page.phase !== "released";
const BEAT = 1000;

/**
 * The pages each attached work is holding open for a person. Rust computes the
 * remaining wait on every read, so this refetches on invalidation and on a beat
 * while a page is held instead of ticking a stale number down.
 */
export class WorkHumanSession {
  readonly pages = new SvelteMap<string, WorkHumanPageV1[]>();
  private works: string[] = [];
  private active = false;
  private generation = 0;
  private stop: (() => void) | null = null;
  private lifetime = new AbortController();
  private reading = new SvelteMap<string, Promise<void>>();
  private again = new SvelteSet<string>();
  /** Works whose last read left no trustworthy list: the beat asks again. */
  private failed = new SvelteMap<string, number>();
  private beat: ReturnType<typeof setInterval> | undefined;
  private checks = new SvelteMap<string, Promise<WorkHumanCheckOutcomeV1>>();
  /** The newest read or action sent for each work; only its answer may apply. */
  private orders = new SvelteMap<string, number>();
  constructor(readonly profile: string) {}
  /** Subscribe before the first read: an invalidation in between is never lost. */
  async start() {
    if (this.active) return;
    this.active = true;
    const generation = ++this.generation;
    this.lifetime = new AbortController();
    const stop = await events.workHumanChanged.listen(({ payload }) => {
      if (payload.profile === this.profile && this.works.includes(payload.work))
        this.refresh(payload.work);
    });
    if (!this.active || generation !== this.generation) {
      stop();
      return;
    }
    this.stop = stop;
    for (const work of this.works) this.refresh(work);
  }
  /** The works on this canvas; pages of a work that left are dropped with it. */
  update(works: readonly string[]) {
    if (works.join(":") === this.works.join(":")) return;
    const wanted = [...works];
    const added = wanted.filter((work) => !this.works.includes(work));
    this.works = wanted;
    for (const work of [...this.pages.keys()]) if (!wanted.includes(work)) this.pages.delete(work);
    for (const work of [...this.failed.keys()])
      if (!wanted.includes(work)) this.failed.delete(work);
    this.pace();
    // Before the subscription is ready a read could miss the invalidation
    // that follows it; start() reads every work once it listens.
    if (this.active && this.stop !== null) for (const work of added) this.refresh(work);
  }
  private refresh(work: string) {
    if (!this.active) return;
    if (this.reading.has(work)) {
      this.again.add(work);
      return;
    }
    const generation = this.generation;
    const pending = this.read(work, generation);
    this.reading.set(work, pending);
    void pending.finally(() => {
      if (this.reading.get(work) !== pending) return;
      this.reading.delete(work);
      if (this.again.delete(work) && this.works.includes(work)) this.refresh(work);
    });
  }
  /** Marks a call as the newest for its work, so an older answer is dropped. */
  private order(work: string): number {
    const next = (this.orders.get(work) ?? 0) + 1;
    this.orders.set(work, next);
    return next;
  }
  private async read(work: string, generation: number) {
    const order = this.order(work);
    const response = await observe(
      Promise.resolve().then(() => commands.workHumanPages(this.profile, work)),
      9000,
      this.lifetime.signal,
    );
    if (response.state !== "received") {
      if (order === this.orders.get(work)) this.missed(work, generation);
      return;
    }
    this.adopt(work, generation, order, response.value);
  }
  /** Keeps the beat asking while the work stays: a failed read is not an empty list. */
  private missed(work: string, generation: number) {
    if (!this.active || generation !== this.generation || !this.works.includes(work)) return;
    this.failed.set(work, (this.failed.get(work) ?? 0) + 1);
    this.pace();
  }
  private adopt(work: string, generation: number, order: number, response: WorkHumanResponseV1) {
    if (!this.active || generation !== this.generation || !this.works.includes(work)) return;
    if (order !== this.orders.get(work)) return;
    if (
      response.version !== 1 ||
      response.profile !== this.profile ||
      response.work !== work ||
      response.error
    ) {
      this.missed(work, generation);
      return;
    }
    this.failed.delete(work);
    this.pages.set(work, response.pages ?? []);
    this.pace();
  }
  /** Whether a work needs the beat: a held page, or a read worth asking again. */
  private asks(work: string) {
    // Retry three times, then wait for a fresh native change event.
    const failures = this.failed.get(work);
    if (failures !== undefined) return failures <= 3;
    return (this.pages.get(work) ?? []).some(held);
  }
  /** The beat runs only while a work asks: at rest nothing ticks. */
  private pace() {
    const holding = this.active && this.works.some((work) => this.asks(work));
    if (holding && !this.beat)
      this.beat = setInterval(() => {
        for (const work of this.works) if (this.asks(work)) this.refresh(work);
      }, BEAT);
    else if (!holding && this.beat) {
      clearInterval(this.beat);
      this.beat = undefined;
    }
  }
  /** Asks Rust to put the agent's own view inside `region`; acceptance is not presentation. */
  present(work: string, page: WorkHumanPageIdV1, region: WorkHumanRegionV1) {
    return this.act(work, commands.workHumanPresent(this.profile, work, page, region));
  }
  /** The person's explicit account attestation; the read resumes under it. */
  continue(work: string, page: WorkHumanPageIdV1, account: WorkHumanAccountV1) {
    return this.act(work, commands.workHumanContinue(this.profile, work, page, account));
  }
  release(work: string, page: WorkHumanPageIdV1) {
    return this.act(work, commands.workHumanRelease(this.profile, work, page), true);
  }
  /** Keeps a short wait (a bot check's) going a while longer; Rust bounds it. */
  extend(work: string, page: WorkHumanPageIdV1) {
    return this.act(work, commands.workHumanExtend(this.profile, work, page));
  }
  /** Fresh native verification only: queue admission and clicks never imply clearance. */
  check(work: string, page: WorkHumanPageIdV1): Promise<WorkHumanCheckOutcomeV1> {
    const key = `${work}:${page.attempt}:${page.step}:${page.generation}`;
    const pending = this.checks.get(key);
    if (pending) return pending;
    const generation = this.generation;
    const request = (async (): Promise<WorkHumanCheckOutcomeV1> => {
      if (!this.active || !this.works.includes(work)) return "unavailable";
      const reply = await observe(
        Promise.resolve().then(() => commands.workHumanCheck(this.profile, work, page)),
        3000,
        this.lifetime.signal,
      );
      if (
        reply.state !== "received" ||
        !this.active ||
        generation !== this.generation ||
        !this.works.includes(work)
      )
        return "unavailable";
      const value = reply.value;
      if (
        value.version !== 1 ||
        value.profile !== this.profile ||
        value.work !== work ||
        value.page.attempt !== page.attempt ||
        value.page.step !== page.step ||
        value.page.generation !== page.generation
      )
        return "unavailable";
      this.refresh(work);
      return value.outcome;
    })().finally(() => {
      if (this.checks.get(key) === request) this.checks.delete(key);
    });
    this.checks.set(key, request);
    return request;
  }
  private async act(
    work: string,
    request: Promise<WorkHumanResponseV1>,
    reconcileRelease = false,
  ): Promise<WorkHumanFailure | null> {
    const generation = this.generation;
    const order = this.order(work);
    const response = await observe(request, 9000, this.lifetime.signal);
    if (response.state !== "received") return "transport";
    this.adopt(work, generation, order, response.value);
    // A newer poll owns the projection when it overtakes a release.
    // Wait for that bounded observation before checking whether the page remains held.
    if (reconcileRelease && generation === this.generation && order !== this.orders.get(work))
      await this.reading.get(work);
    return response.value.error ?? (response.value.accepted ? null : "conflict");
  }
  dispose() {
    this.active = false;
    this.generation++;
    clearInterval(this.beat);
    this.beat = undefined;
    this.stop?.();
    this.stop = null;
    this.lifetime.abort();
    this.checks.clear();
    this.orders.clear();
    this.reading.clear();
    this.again.clear();
    this.failed.clear();
    this.pages.clear();
    this.works = [];
  }
}
