import type { AgentTransport } from "$domain/agent-sessions";

async function unavailable(): Promise<never> {
  throw new Error("Unexpected agent command");
}

export function transportFixture(overrides: Partial<AgentTransport>): AgentTransport {
  return {
    subscribe: () => () => {},
    providers: unavailable,
    launchOptions: unavailable,
    pickFolder: unavailable,
    defaultFolder: unavailable,
    trustFolder: unavailable,
    start: unavailable,
    discover: unavailable,
    preview: unavailable,
    continue: unavailable,
    copy: unavailable,
    focus: unavailable,
    items: unavailable,
    send: unavailable,
    interrupt: unavailable,
    stop: unavailable,
    restart: unavailable,
    restartInFolder: unavailable,
    answer: unavailable,
    configure: unavailable,
    browserAccess: unavailable,
    rename: unavailable,
    resolveHandoff: unavailable,
    attach: unavailable,
    recover: unavailable,
    place: unavailable,
    leave: unavailable,
    links: unavailable,
    link: unavailable,
    linkBack: unavailable,
    unlink: unavailable,
    ...overrides,
  };
}
