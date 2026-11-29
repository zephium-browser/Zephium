import { Channel } from "@tauri-apps/api/core";
import type { AgentStreamV1 } from "./bindings";

export function agentChannel(receive: (event: AgentStreamV1) => void) {
  const channel = new Channel<AgentStreamV1>();
  channel.onmessage = receive;
  return channel;
}
