import { agentChannel } from "$shared/ipc/agent-channel";
import type { AgentTransport } from "$domain/agent-sessions";
import { commands, type ProviderSel } from "$shared/ipc/bindings";

async function value<T>(
  result: Promise<{ status: "ok"; data: T } | { status: "error"; error: string }>,
) {
  const reply = await result;
  if (reply.status === "error") throw reply.error;
  return reply.data;
}
async function done(result: Parameters<typeof value<null>>[0]) {
  await value(result);
}
async function admitted(result: Promise<{ accepted: boolean }>) {
  if (!(await result).accepted) throw "invalid";
}

export const nativeTransport: AgentTransport = {
  subscribe({ space }, receive) {
    const life = new AbortController();
    let sessionsChanged = false;
    let needsChanged = false;
    function listen<T>(name: string, handle: (event: T) => void) {
      window.addEventListener(name, (event) => handle((event as CustomEvent<T>).detail), {
        signal: life.signal,
      });
    }
    listen<Parameters<typeof receive.sessions>[0]>("zephium:agent-sessions-changed", (event) => {
      if (event.space === space) {
        sessionsChanged = true;
        receive.sessions(event);
      }
    });
    listen("zephium:agent-tiles-changed", receive.tiles);
    if (receive.links) listen("zephium:agent-links-changed", receive.links);
    listen<Parameters<typeof receive.needs>[0]>("zephium:agent-needs-changed", (event) => {
      if (event.space === space) {
        needsChanged = true;
        receive.needs(event);
      }
    });
    void value(commands.agentsSessions(space)).then(
      (sessions) => {
        if (!life.signal.aborted && !sessionsChanged) receive.sessions({ space, sessions });
      },
      () => {},
    );
    void value(commands.agentsNeeds(space)).then(
      (items) => {
        if (!life.signal.aborted && !needsChanged) receive.needs({ space, items });
      },
      () => {},
    );
    return () => life.abort();
  },
  providers: (refresh) => value(commands.agentsProviders(refresh)),
  launchOptions: (provider) => value(commands.agentsLaunchOptions(provider)),
  pickFolder: () => value(commands.agentsPickFolder()),
  defaultFolder: (space, task) => value(commands.agentsDefaultFolder(space, task)),
  trustFolder: (grant) => done(commands.agentsTrustFolder(grant)),
  start: (input) => value(commands.agentsStart(input)),
  discover: (input) => value(commands.agentsDiscover(input)),
  preview: (found) => {
    const label = found.provider;
    const provider: ProviderSel =
      label.kind === "acp"
        ? { kind: "acp", preset_or_custom: label.acp_agent ?? "" }
        : { kind: label.kind };
    return value(commands.agentsPreview(provider, found.native));
  },
  continue: (input) => value(commands.agentsContinue(input)),
  copy: (session) => value(commands.agentsCopy(session)),
  focus(session, receive) {
    return value(commands.agentsFocus(session, agentChannel(receive)));
  },
  items: (session, before, limit) => value(commands.agentsItems(session, before, limit)),
  send: (input) => value(commands.agentsSend(input)),
  interrupt: (session) => done(commands.agentsInterrupt(session)),
  stop: (session) => done(commands.agentsStop(session)),
  restart: (session) => done(commands.agentsRestart(session, false)),
  restartInFolder: (session, grant) => done(commands.agentsRestartInFolder(session, grant)),
  answer: (session, request, answer) => done(commands.agentsAnswer(session, request, answer)),
  configure: (input) => done(commands.agentsConfigure(input)),
  browserAccess: (session, on) => done(commands.agentsBrowserAccess(session, on)),
  rename: (session, title) => done(commands.agentsRename(session, title)),
  async resolveHandoff(_target, from) {
    let source = from.source;
    if (!source) {
      const page = await value(commands.agentsItems(from.session, null, 100));
      const last = page.items.findLast(
        (i) => i.status === "done" && (i.body.kind === "agent" || i.body.kind === "file_change"),
      );
      if (!last) throw "not_found";
      source = { kind: "turn", turn: last.turn };
    }
    return value(commands.agentsResolveHandoff({ session: from.session, source }));
  },
  attach: (kind, tab) => value(commands.agentsAttach(kind, tab)),
  recover: (session, action) => done(commands.agentsRecover(session, action)),
  place: (session, desk) => admitted(commands.agentSessionPlaceOnDesk(session, desk)),
  leave: (session) => admitted(commands.agentSessionLeaveDesk(session)),
  links: (desk) => commands.agentLinks(desk),
  link: (desk, from, to) => value(commands.agentLink(desk, from, to)),
  linkBack: (link, back, limit) => value(commands.agentLinkBack(link, back, limit)),
  unlink: (link) => done(commands.agentUnlink(link)),
};
