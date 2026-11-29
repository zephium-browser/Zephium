import type { SpaceId, TaskAgent } from "$shared/ipc/bindings";
import type { TaskWrites } from "$domain/tasks";

type Tasks = typeof import("$domain/tasks");
export type Outcome = Awaited<ReturnType<TaskWrites["update"]>>;

/** What the Inbox writes to a capture's task. */
export type CaptureWrites = {
  pending(task: string): boolean;
  home(task: string, area: SpaceId, date: string | null): Promise<Outcome>;
  owner(task: string, agent: TaskAgent | null): Promise<Outcome>;
  complete(task: string, revision: string): Promise<Outcome>;
};

/**
 * Task writes, loaded the first time a capture is processed: most Inbox visits answer
 * agents and never pay for the task model.
 */
export class LazyTaskWrites implements CaptureWrites {
  #writes = $state.raw<TaskWrites | null>(null);
  #loading: Promise<{ tasks: Tasks; writes: TaskWrites }> | null = null;

  constructor(readonly profile: string) {}

  #load() {
    this.#loading ??= import("$domain/tasks").then(
      (tasks) => {
        const writes = new tasks.TaskWrites(this.profile);
        this.#writes = writes;
        return { tasks, writes };
      },
      (error: unknown) => {
        // A chunk that failed to load is asked for again next time.
        this.#loading = null;
        throw error;
      },
    );
    return this.#loading;
  }

  pending(task: string): boolean {
    return this.#writes?.pending(task) ?? false;
  }

  async home(task: string, area: SpaceId, date: string | null): Promise<Outcome> {
    const { tasks, writes } = await this.#load();
    const { field } = tasks;
    return writes.update(task, [field.home(area), ...(date ? [field.schedule(date)] : [])]);
  }

  async owner(task: string, agent: TaskAgent | null): Promise<Outcome> {
    const { tasks, writes } = await this.#load();
    const { field } = tasks;
    return writes.update(task, [agent ? field.owner("agent", agent) : field.owner("you")]);
  }

  async complete(task: string, revision: string): Promise<Outcome> {
    const { writes } = await this.#load();
    return writes.complete(task, revision);
  }
}
