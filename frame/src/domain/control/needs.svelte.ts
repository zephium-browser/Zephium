import {
  commands,
  type ControlNeedsV1,
  type ControlPairAnswerV1,
  type ControlUiErrorV1,
} from "$shared/ipc/bindings";
import { observe } from "$shared/lib/observe";

const WAIT = 5000;
const CHANGED = "zephium:control-needs-changed";

export class ControlNeedsSession {
  snapshot = $state.raw<ControlNeedsV1 | null>(null);
  count = $derived((this.snapshot?.confirms.length ?? 0) + (this.snapshot?.pairs.length ?? 0));

  private lifetime = new AbortController();
  private loading = false;
  private refreshQueued = false;
  private changed = (event: Event) => {
    if ((event as CustomEvent<unknown>).detail === this.profile) void this.refresh();
  };

  constructor(readonly profile: string) {}

  start() {
    window.addEventListener(CHANGED, this.changed);
    return this.refresh();
  }

  dispose() {
    window.removeEventListener(CHANGED, this.changed);
    this.lifetime.abort();
  }

  async refresh(): Promise<void> {
    const { signal } = this.lifetime;
    if (signal.aborted) return;
    if (this.loading) {
      this.refreshQueued = true;
      return;
    }
    this.loading = true;
    do {
      this.refreshQueued = false;
      const result = await observe(
        Promise.resolve().then(() => commands.controlNeeds(this.profile)),
        WAIT,
        signal,
      );
      if (signal.aborted) return;
      const reply = result.state === "received" ? result.value : null;
      this.snapshot = reply?.status === "ok" ? (reply.data ?? null) : null;
    } while (this.refreshQueued);
    this.loading = false;
  }

  async answerConfirm(id: string, allow: boolean): Promise<ControlUiErrorV1 | null> {
    const submit = () => commands.controlAnswerConfirm(this.profile, id, allow);
    if (!allow || !id.startsWith("proposal:")) return this.answer(submit);
    if (this.lifetime.signal.aborted) return "unavailable";
    try {
      const reply = await submit();
      if (this.lifetime.signal.aborted) return "unavailable";
      void this.refresh();
      return reply?.status === "ok" ? null : (reply?.error ?? "unavailable");
    } catch {
      return "unavailable";
    }
  }

  answerPair(id: string, answer: ControlPairAnswerV1) {
    return this.answer(() => commands.controlAnswerPair(this.profile, id, answer));
  }

  private async answer(
    request: () => ReturnType<typeof commands.controlAnswerConfirm>,
  ): Promise<ControlUiErrorV1 | null> {
    const { signal } = this.lifetime;
    if (signal.aborted) return "unavailable";
    const result = await observe(Promise.resolve().then(request), WAIT, signal);
    if (signal.aborted) return "unavailable";
    void this.refresh();
    const reply = result.state === "received" ? result.value : null;
    return reply?.status === "ok" ? null : (reply?.error ?? "unavailable");
  }
}
