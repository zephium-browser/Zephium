import type { TaskRow_Serialize as TaskRow } from "$shared/ipc/bindings";

type Session = InstanceType<(typeof import("$domain/tasks"))["TaskViewSession"]>;

/**
 * The parsed date and priority behind each capture, read from Rust's Inbox view
 * of tasks. The task model loads only once a capture is drawn.
 */
export class CaptureFacts {
  #session = $state.raw<Session | null>(null);
  #loading = false;
  #disposed = false;

  constructor(readonly profile: string) {}

  #rows = $derived<Record<string, TaskRow>>(
    Object.fromEntries((this.#session?.rows ?? []).map((row) => [row.id, row])),
  );

  want() {
    if (this.#loading || this.#disposed) return;
    this.#loading = true;
    import("$domain/tasks").then(
      ({ TaskViewSession }) => {
        if (this.#disposed) return;
        const session = new TaskViewSession(this.profile, { view: "inbox" });
        this.#session = session;
        void session.start();
      },
      () => (this.#loading = false),
    );
  }

  of(task: string | null): TaskRow | null {
    return task ? (this.#rows[task] ?? null) : null;
  }

  dispose() {
    this.#disposed = true;
    this.#session?.dispose();
  }
}
