import { expect } from "vitest";
import { render } from "vitest-browser-svelte";
import { installNativeAgentSessions } from "$features/agents";
import type { AgentLinkV1, AgentSessionV1 } from "$shared/ipc/bindings";
import Shell from "../Shell.svelte";
import { initDeskShell, projectDesk } from "./desk-workspace-fixtures";
import { mockDeskEnvironment } from "./desk-workspace-mocks";
import { agentNative, desk, deskId, profile, space } from "./desk-agents-native";

export function sendSessions(sessions: AgentSessionV1[]) {
  agentNative.sessions = sessions;
  window.dispatchEvent(
    new CustomEvent("zephium:agent-sessions-changed", { detail: { space, sessions } }),
  );
}

export function sendLinks(links: AgentLinkV1[]) {
  agentNative.links = links;
  window.dispatchEvent(
    new CustomEvent("zephium:agent-links-changed", { detail: { desk: deskId, links } }),
  );
}

let projected = 1200;

export async function openAgentDesk() {
  agentNative.call = mockDeskEnvironment(desk) as never;
  await initDeskShell();
  projectDesk(++projected, desk.id, profile, space);
  const uninstall = installNativeAgentSessions();
  const screen = await render(Shell);
  return { screen, uninstall };
}

export const cards = () => [
  ...document.querySelectorAll<HTMLElement>(".work-canvas [data-agent-card]"),
];
export const cardOf = (session: string) =>
  document.querySelector<HTMLElement>(`.work-canvas [data-agent-card="${session}"]`);

export async function expectCards(count: number) {
  await expect.poll(() => cards().length, { timeout: 10_000 }).toBe(count);
}
