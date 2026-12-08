import { commands, type ControlBrowserSessionV1 } from "$shared/ipc/bindings";
import { observe } from "$shared/lib/observe";

const CHANGED = "zephium:control-settings-changed";
const WAIT = 5000;

class ControlledTabs {
  private session = $state.raw<ControlBrowserSessionV1 | null>(null);
  private profile: string | null = null;
  private load = 0;
  pending = $state<string | null>(null);
  failed = $state<string | null>(null);

  follow(profile: string | null) {
    this.profile = profile;
    this.session = null;
    this.failed = null;
    this.pending = null;
    const lifetime = new AbortController();
    const refresh = async () => {
      if (!profile) return;
      const request = ++this.load;
      const result = await observe(
        Promise.resolve().then(() => commands.controlBrowserView(profile)),
        WAIT,
        lifetime.signal,
      );
      if (
        lifetime.signal.aborted ||
        request !== this.load ||
        result.state !== "received" ||
        result.value.status !== "ok"
      )
        return;
      const session = result.value.data;
      this.session = session?.stopping ? null : session;
    };
    const changed = (event: Event) => {
      if ((event as CustomEvent<unknown>).detail === profile) void refresh();
    };
    window.addEventListener(CHANGED, changed, { signal: lifetime.signal });
    void refresh();
    return () => lifetime.abort();
  }

  client(tab: string) {
    const session = this.session;
    return session?.tabs.some((item) => item.personal && item.id === tab) ? session.client : null;
  }

  async takeOver(tab: string) {
    const session = this.session;
    const profile = this.profile;
    if (!profile || !session || this.pending) return false;
    this.pending = tab;
    this.failed = null;
    const result = await observe(
      Promise.resolve().then(() => commands.controlTakeOverTab(profile, session.id, tab)),
      WAIT,
    );
    if (profile !== this.profile || this.pending !== tab) return false;
    this.pending = null;
    if (result.state !== "received" || result.value.status !== "ok") {
      this.failed = tab;
      return false;
    }
    if (this.session?.id === session.id) {
      ++this.load;
      this.session = { ...this.session, tabs: this.session.tabs.filter((item) => item.id !== tab) };
    }
    return true;
  }
}

export const controlledTabs = new ControlledTabs();
