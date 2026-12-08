import { commands, type ControlSettingsV1 } from "$shared/ipc/bindings";
import { observe } from "$shared/lib/observe";

const WAIT = 5000;
const CHANGED = "zephium:control-settings-changed";

export class ControlSettingsSession {
  snapshot = $state.raw<ControlSettingsV1 | null>(null);
  busy = $state<string | null>(null);
  failed = $state(false);

  private lifetime = new AbortController();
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

  refresh() {
    if (this.busy) {
      this.refreshQueued = true;
      return;
    }
    return this.run("load", async () => {
      const [settings, path] = await Promise.all([
        commands.controlSettings(this.profile),
        commands.controlCliStatus(),
      ]);
      if (settings.status === "ok" && path.status === "ok") {
        settings.data.cli = {
          ...settings.data.cli,
          installed: path.data.installed,
          version: path.data.version,
        };
      }
      return settings;
    });
  }

  setBrowserAccess(on: boolean) {
    return this.run("browser", () => commands.controlSetCliBrowserAccess(this.profile, on));
  }

  revoke(id: string) {
    return this.run(id, () => commands.controlRevoke(this.profile, id));
  }

  stopBrowser(id: string) {
    return this.run(id, () => commands.controlStopBrowser(this.profile, id));
  }

  private async run(
    operation: string,
    request: () => ReturnType<typeof commands.controlSettings>,
  ): Promise<boolean> {
    const { signal } = this.lifetime;
    if (this.busy || signal.aborted) return false;
    this.busy = operation;
    this.failed = false;
    const result = await observe(Promise.resolve().then(request), WAIT, signal);
    if (signal.aborted) return false;
    this.busy = null;
    const snapshot =
      result.state === "received" && result.value.status === "ok" ? result.value.data : null;
    if (snapshot) {
      if (operation !== "load" && this.snapshot)
        snapshot.cli = {
          ...snapshot.cli,
          installed: this.snapshot.cli.installed,
          version: this.snapshot.cli.version,
        };
      this.snapshot = snapshot;
    } else this.failed = true;
    if (this.refreshQueued) {
      this.refreshQueued = false;
      void this.refresh();
    }
    return snapshot !== null;
  }
}
