import type { AgentDeskAreas, AgentTransport } from "$domain/agent-sessions";

export function installAgentSessions(client?: AgentTransport, areas?: AgentDeskAreas) {
  if (!client) return;
  let live = true;
  let uninstall: (() => void) | undefined;
  void import("./components/session-source").then(
    ({ installSessionSource }) => {
      if (!live) return;
      uninstall = installSessionSource(client, areas);
    },
    () => {},
  );
  return () => {
    live = false;
    uninstall?.();
  };
}

export function installNativeAgentSessions() {
  let live = true;
  let dispose: (() => void) | undefined;
  void Promise.all([
    import("./components/native-sessions"),
    import("$domain/work-environment"),
  ]).then(([{ nativeTransport }, { environmentSession }]) => {
    if (live)
      dispose = installAgentSessions(nativeTransport, ({ profile, space }, desk) => {
        const snapshot = environmentSession(profile, space, desk)?.snapshot;
        return snapshot?.id === desk
          ? snapshot.areas.map((a) => ({ area: a.id, task: a.task ?? null }))
          : [];
      });
  });
  return () => {
    live = false;
    dispose?.();
  };
}
