import { SvelteMap } from "svelte/reactivity";
import type {
  AreaErrorV1 as AreaError,
  AreaField,
  AreaV1_Serialize as Area,
  SpaceId,
} from "$shared/ipc/bindings";

/** What a section's last write settled as. `unknown` was never answered: it may have landed. */
export type WriteState =
  | { kind: "saving" }
  | { kind: "applied" }
  | { kind: "conflict" }
  | { kind: "unknown" }
  | { kind: "refused"; error: AreaError };

type Written =
  { kind: "applied"; area: Area } | { kind: "refused"; error: AreaError } | { kind: "unknown" };
type Writer = {
  find(space: SpaceId): Area | undefined;
  update(space: SpaceId, set: AreaField[]): Promise<Written>;
};

/**
 * An area's writes, one at a time. Each is built from the area as Rust last told it
 * when its turn comes, so two switches flipped quickly do not undo each other. A
 * section keeps how its latest write settled; an earlier answer never overwrites it.
 */
export class AreaWrites {
  readonly states = new SvelteMap<string, WriteState>();
  #chain: Promise<unknown> = Promise.resolve();
  #turn: Record<string, number> = {};

  constructor(
    readonly session: Writer,
    readonly space: SpaceId,
  ) {}

  state(section: string): WriteState | null {
    return this.states.get(section) ?? null;
  }

  saving(section: string): boolean {
    return this.states.get(section)?.kind === "saving";
  }

  clear(section: string) {
    if (!this.saving(section)) this.states.delete(section);
  }

  write(section: string, build: (area: Area) => AreaField[] | null): Promise<WriteState> {
    const turn = (this.#turn[section] ?? 0) + 1;
    this.#turn[section] = turn;
    this.states.set(section, { kind: "saving" });
    const run = this.#chain.then(() => this.#send(build));
    this.#chain = run.catch(() => {});
    return run.then(
      (state) => this.#settle(section, turn, state),
      () => this.#settle(section, turn, { kind: "unknown" }),
    );
  }

  async #send(build: (area: Area) => AreaField[] | null): Promise<WriteState> {
    const area = this.session.find(this.space);
    if (!area) return { kind: "refused", error: "not_found" };
    const set = build(area);
    if (!set?.length) return { kind: "applied" };
    const done = await this.session.update(this.space, set);
    if (done.kind === "applied" || done.kind === "unknown") return { kind: done.kind };
    return done.error === "conflict" ? { kind: "conflict" } : done;
  }

  #settle(section: string, turn: number, state: WriteState): WriteState {
    if (this.#turn[section] === turn) this.states.set(section, state);
    return state;
  }
}
