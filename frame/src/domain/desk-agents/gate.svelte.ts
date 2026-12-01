import type { AgentPort } from "./model";
import type { DeskAgents } from "./desk-agents.svelte";

class AgentGate {
  private controller = $state.raw<DeskAgents | null>(null);
  private port = $state.raw<AgentPort | null>(null);
  get previewing() {
    return this.port !== null;
  }
  private native = false;
  private scope: string | null = null;
  private desk: string | null = null;
  private serial = 0;

  get current(): DeskAgents | null {
    return this.controller?.available ? this.controller : null;
  }

  get available() {
    return !!this.current && !this.current.stale;
  }

  refresh() {
    return this.controller?.refresh();
  }

  startNative() {
    this.native = true;
    if (!this.port) return this.sync();
  }

  stopNative() {
    this.native = false;
    if (!this.port) return this.sync();
  }

  connect(port: AgentPort | null): Promise<void> {
    this.port = port;
    return this.sync();
  }

  follow(scope: string | null, desk: string | null) {
    if (scope === this.scope && desk === this.desk) return;
    this.scope = scope;
    this.desk = desk;
    if (this.controller && scope && desk) void this.controller.follow(scope, desk);
    return this.sync();
  }

  private async sync() {
    const serial = ++this.serial;
    const { scope, desk } = this;
    if ((!this.port && !this.native) || !scope || !desk) {
      void this.controller?.connect(null);
      this.controller = null;
      return;
    }
    const loaded = await import("./desk-agents.svelte");
    if (serial !== this.serial) return;
    const port = this.port ?? loaded.native;
    const controller = this.controller ?? new loaded.DeskAgents();
    this.controller = controller;
    controller.follow(scope, desk);
    await controller.connect(port);
  }
}

export const deskAgents = new AgentGate();
