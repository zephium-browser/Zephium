import type { AgentPort } from "$shared/ipc/desk-agent-wire";
import type { DeskAgents } from "./desk-agents.svelte";

/**
 * All startup holds of the agent: whether it is offered on the desk in front.
 * The controller, and everything drawn from it, is fetched only once native
 * connects a port, so a window without the agent never pays for it.
 */
class AgentGate {
  private controller = $state.raw<DeskAgents | null>(null);
  private port: AgentPort | null = null;
  private scope: string | null = null;
  private desk: string | null = null;
  private serial = 0;

  /** The controller, only while it can take requests on the desk in front. */
  get current(): DeskAgents | null {
    return this.controller?.available ? this.controller : null;
  }
  get available() {
    return this.current !== null;
  }

  async connect(port: AgentPort | null): Promise<void> {
    this.port = port;
    const serial = ++this.serial;
    if (!port || !this.scope || !this.desk) {
      this.controller?.connect(null);
      this.controller = null;
      return;
    }
    const controller = this.controller ?? new (await import("./desk-agents.svelte")).DeskAgents();
    if (serial !== this.serial) return;
    controller.follow(this.scope, this.desk);
    controller.connect(port);
    this.controller = controller;
  }

  follow(scope: string | null, desk: string | null) {
    this.scope = scope;
    this.desk = desk;
    if (this.controller) this.controller.follow(scope, desk);
    else if (this.port) return this.connect(this.port);
  }
}

export const deskAgents = new AgentGate();
