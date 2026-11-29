import type { TaskCountsLiteV1 } from "$shared/ipc/bindings";
import { count, watchSystem } from "./system";

/**
 * What is due today and overdue for one profile, as native's system changes carry it. It
 * asks nothing of its own: the counts arrive with native's first change after restore and
 * stay null until then, or while the task layer is off.
 */
export class TodayCounts {
  readonly profile: string;
  value = $state.raw<TaskCountsLiteV1 | null>(null);
  #stop: (() => void) | null = null;
  #active = false;

  constructor(profile: string) {
    this.profile = profile;
  }

  async start(): Promise<void> {
    if (this.#active) return;
    this.#active = true;
    const stop = await watchSystem(this.profile, ["tasks", "projects"], (change) => {
      const today = change.today;
      if (today === null) return;
      const due = count(today?.today);
      const overdue = count(today?.overdue);
      if (due !== null && overdue !== null) this.value = { today: due, overdue };
    });
    if (!this.#active) stop();
    else this.#stop = stop;
  }

  dispose() {
    this.#active = false;
    this.#stop?.();
    this.#stop = null;
  }
}
