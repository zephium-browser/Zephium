import "$styles/global.css";
import { afterEach, expect, test, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import { agentSessions, type AgentTransport } from "$domain/agent-sessions";
import type { AgentStreamV1, AttachmentV1 } from "$shared/ipc/bindings";
import {
  agentCapabilities,
  agentFolder,
  agentFound,
  agentItem,
  agentItems,
  agentNeed,
  agentScope,
  agentSession,
  claudeProvider,
  codexProvider,
  reviewerSession,
} from "$shared/testing/agent-sessions";
import { transportFixture } from "./transport-fixture";
import RequestCard from "../components/RequestCard.svelte";
import SessionStart from "../components/SessionStart.svelte";
import StartSheet from "../components/StartSheet.svelte";
import WorkingView from "../components/WorkingView.svelte";

vi.mock("$domain/surface", () => ({ holdChromeModal: () => () => {}, surface: {} }));

let dispose: (() => void) | undefined;

afterEach(() => {
  dispose?.();
  dispose = undefined;
});

function useAgentFixture(overrides: Partial<AgentTransport> = {}) {
  let stream: ((event: AgentStreamV1) => void) | undefined;
  const answer = vi.fn<AgentTransport["answer"]>().mockResolvedValue();
  const send = vi.fn<AgentTransport["send"]>().mockResolvedValue({ disposition: "steered" });
  const interrupt = vi.fn<AgentTransport["interrupt"]>().mockResolvedValue();
  const start = vi.fn<AgentTransport["start"]>().mockResolvedValue({ session: "new-session" });
  const continueSession = vi
    .fn<AgentTransport["continue"]>()
    .mockResolvedValue({ session: "copy-session" });
  const attach = vi.fn<AgentTransport["attach"]>();
  const trustFolder = vi.fn<AgentTransport["trustFolder"]>().mockResolvedValue();
  const focus = vi.fn<AgentTransport["focus"]>(async (id, receive) => {
    if (id) stream = receive;
    return { items: id ? agentItems : [], cursor: null };
  });
  const fixture = transportFixture({
    subscribe: (scope, receive) => {
      receive.sessions({ space: scope.space, sessions: [agentSession, reviewerSession] });
      receive.needs({ space: scope.space, items: [agentNeed] });
      return () => {};
    },
    providers: async () => [codexProvider, claudeProvider],
    launchOptions: async () => agentCapabilities,
    defaultFolder: async () => null,
    pickFolder: async () => agentFolder,
    trustFolder,
    start,
    discover: async () => ({
      rows: [
        { ...agentFound, running_elsewhere: true },
        { ...agentFound, native: "missing", title: "Missing project", folder_exists: false },
      ],
      cursor: null,
    }),
    preview: async () => [agentItems[0]!],
    continue: continueSession,
    attach,
    focus,
    answer,
    send,
    interrupt,
    ...overrides,
  });
  dispose = agentSessions.install(fixture, () => agentScope);
  return {
    answer,
    send,
    interrupt,
    start,
    continueSession,
    attach,
    trustFolder,
    focus,
    emit: (event: AgentStreamV1) => stream?.(event),
  };
}

test("the working header shows session details and keeps a refused rename open", async () => {
  const rename = vi.fn<AgentTransport["rename"]>().mockRejectedValue("busy");
  useAgentFixture({ rename });
  const onclose = vi.fn();
  const ui = await render(WorkingView, {
    profile: agentScope.profile,
    session: agentSession.session,
    insetTop: 0,
    onclose,
  });
  await expect.element(ui.getByRole("heading", { name: agentSession.title })).toBeVisible();
  await expect.element(ui.getByText("Ready", { exact: true })).toBeVisible();
  await expect
    .element(ui.getByRole("button", { name: "Model", exact: true }))
    .toHaveTextContent("Test model");
  await ui.getByRole("button", { name: "Session actions" }).click();
  await expect
    .element(page.getByRole("menuitemcheckbox", { name: "Browser access" }))
    .toHaveAttribute("aria-checked", "false");
  await page.getByRole("menuitem", { name: "Rename" }).click();
  const title = ui.getByRole("textbox", { name: "Session title" });
  await expect.element(title).toHaveFocus();
  await title.fill("   ");
  await userEvent.keyboard("{Enter}");
  expect(rename).not.toHaveBeenCalled();
  await title.fill("Review parser changes");
  await userEvent.keyboard("{Enter}");
  await expect.element(ui.getByRole("alert")).toHaveTextContent("The agent is busy.");
  expect(rename).toHaveBeenCalledExactlyOnceWith(agentSession.session, "Review parser changes");
  await expect.element(title).toHaveValue("Review parser changes");
  await userEvent.keyboard("{Escape}");
  await expect.element(ui.getByRole("heading", { name: agentSession.title })).toBeVisible();
  expect(onclose).not.toHaveBeenCalled();
  await ui.unmount();
});

test("the header row sets model, effort and access for the next turn and moves an untouched folder", async () => {
  const configure = vi.fn<AgentTransport["configure"]>().mockResolvedValue();
  const stop = vi.fn<AgentTransport["stop"]>().mockResolvedValue();
  const restartInFolder = vi.fn<AgentTransport["restartInFolder"]>().mockResolvedValue();
  const fresh = {
    ...agentSession,
    request: "",
    tail: [],
    model_label: "claude-opus-5-5",
    effort: "high",
    capabilities: {
      ...agentCapabilities,
      models: [
        { id: "claude-opus-5-5", label: "claude-opus-5-5" },
        { id: "claude-sonnet-5", label: "claude-sonnet-5" },
      ],
    },
  };
  let project: ((sessions: (typeof agentSession)[]) => void) | undefined;
  useAgentFixture({
    configure,
    stop: async (id) => {
      await stop(id);
      project?.([{ ...fresh, state: { kind: "stopped", value: "person" } }]);
    },
    restartInFolder,
    focus: async () => ({ items: [], cursor: null }),
    subscribe: (scope, receive) => {
      project = (sessions) => receive.sessions({ space: scope.space, sessions });
      project([fresh]);
      return () => {};
    },
  });
  const ui = await render(WorkingView, {
    profile: agentScope.profile,
    session: fresh.session,
    insetTop: 0,
    onclose: vi.fn(),
  });
  const model = ui.getByRole("button", { name: "Model", exact: true });
  await expect.element(model).toHaveTextContent("Opus 5.5 · High");
  await model.click();
  await page.getByRole("menuitemcheckbox", { name: "Sonnet 5" }).click();
  expect(configure).toHaveBeenLastCalledWith(
    expect.objectContaining({ session: fresh.session, model: "claude-sonnet-5", effort: null }),
  );
  await model.click();
  await page.getByRole("menuitemcheckbox", { name: "Low" }).click();
  expect(configure).toHaveBeenLastCalledWith(
    expect.objectContaining({ model: null, effort: "low", mode: null }),
  );
  await ui.getByRole("button", { name: "Mode", exact: true }).click();
  await page.getByRole("menuitemcheckbox", { name: "Full access" }).click();
  expect(configure).toHaveBeenCalledTimes(2);
  await ui.getByRole("button", { name: "Enable Full access" }).click();
  expect(configure).toHaveBeenLastCalledWith(
    expect.objectContaining({ mode: "danger-full-access", confirm_full_access: true }),
  );
  await ui.getByRole("button", { name: "Folder", exact: true }).click();
  await page.getByRole("menuitem", { name: "Choose folder…" }).click();
  await ui.getByRole("button", { name: "Trust folder" }).click();
  await expect.poll(() => restartInFolder.mock.calls.length).toBe(1);
  expect(stop).toHaveBeenCalledExactlyOnceWith(fresh.session);
  expect(restartInFolder).toHaveBeenCalledWith(fresh.session, agentFolder.grant);
  await ui.unmount();
});

test("a session that has been asked keeps its folder as a fact", async () => {
  useAgentFixture();
  const ui = await render(WorkingView, {
    profile: agentScope.profile,
    session: agentSession.session,
    insetTop: 0,
    onclose: vi.fn(),
  });
  await expect.element(ui.getByText("preview", { exact: true })).toBeVisible();
  expect(ui.getByRole("button", { name: "Folder", exact: true }).query()).toBeNull();
  await ui.unmount();
});

test("renders each transcript item and keeps native approval order through refusal and settlement", async () => {
  const { answer, emit, focus } = useAgentFixture();
  answer.mockRejectedValueOnce("busy");
  const onclose = vi.fn();
  const ui = await render(WorkingView, {
    profile: agentScope.profile,
    session: agentSession.session,
    insetTop: 0,
    onclose,
  });
  await expect.element(ui.getByText("Verified.")).toBeVisible();
  const kinds = (selector: string) =>
    [...ui.container.querySelectorAll(selector)].map((item) => item.getAttribute("data-kind"));
  expect(kinds("[data-agent-item]")).toEqual(["user", "plan", "agent"]);
  await ui
    .getByRole("button", { name: "Ran a command, read a file, edited a file, searched the web" })
    .click();
  await ui.getByRole("button", { name: "Thought it through" }).click();
  expect(kinds("[data-agent-item], .step[data-kind]")).toEqual(
    agentItems.map((item) => item.body.kind),
  );
  expect(ui.container.querySelector("img, a[href^=javascript]")).toBeNull();
  const changes = ui.getByRole("region", { name: "Changes" });
  await expect.element(changes).toHaveTextContent("1 file changed");
  await changes.getByRole("button", { name: /parser\.ts/u }).click();
  await expect.element(changes.getByText("return value;", { exact: true })).toBeVisible();

  const card = ui.getByRole("region", { name: "Codex wants to run a command" });
  await expect.element(card).toBeVisible();
  expect(
    [...card.element().querySelectorAll("button")].map((button) => button.textContent?.trim()),
  ).toEqual(agentNeed.options.map((option) => option.label));
  await card.getByRole("button", { name: "Always allow this command" }).click();
  await expect.element(card.getByRole("alert")).toHaveTextContent("The agent is busy.");
  expect(answer).toHaveBeenCalledExactlyOnceWith(agentSession.session, agentNeed.request, {
    kind: "option",
    native: "acceptWithExecpolicyAmendment",
  });
  await card.getByRole("button", { name: "Allow once" }).click();
  await expect.element(card.getByRole("status")).toBeVisible();
  emit({ kind: "settled", value: { request: agentNeed.request } });
  await expect.element(card).not.toBeInTheDocument();
  await ui.getByRole("textbox", { name: "Message" }).click();
  await userEvent.keyboard("{Escape}");
  expect(onclose).toHaveBeenCalledOnce();
  await ui.unmount();
  await expect.poll(() => focus.mock.calls.at(-1)?.[0]).toBeNull();
});

test("a new transcript renders nested lists with markers and has no history notice", async () => {
  useAgentFixture({
    focus: async (id) => ({
      items: id
        ? [
            agentItem(1, {
              kind: "agent",
              markdown: "- Inspect\n  - Read the source\n- Verify\n\n3. Check\n4. Review",
            }),
          ]
        : [],
      cursor: null,
    }),
  });
  const ui = await render(WorkingView, {
    profile: agentScope.profile,
    session: agentSession.session,
    insetTop: 0,
    onclose: vi.fn(),
  });
  const region = ui.getByRole("region", { name: "Transcript" });
  await expect.element(region.getByText("Read the source")).toBeVisible();
  const root = region.element();
  const nested = root.querySelector("ul > li > ul");
  const ordered = root.querySelector("ol");
  expect(nested).not.toBeNull();
  expect(getComputedStyle(root.querySelector("ul")!).listStyleType).toBe("disc");
  expect(getComputedStyle(nested!).listStyleType).toBe("circle");
  expect(getComputedStyle(nested!).paddingInlineStart).toBe("24px");
  expect(getComputedStyle(ordered!).listStyleType).toBe("decimal");
  expect(ordered?.getAttribute("start")).toBe("3");
  await expect.element(region.getByText("Earlier history is in Codex.")).not.toBeInTheDocument();
});

test("the provider history notice follows the last local page", async () => {
  const row = agentItem(4, { kind: "agent", markdown: "Current answer" });
  const earlier = agentItem(3, { kind: "agent", markdown: "Oldest retained answer" });
  const items = vi
    .fn<AgentTransport["items"]>()
    .mockResolvedValue({ items: [earlier], cursor: null });
  useAgentFixture({
    focus: async (id) => ({ items: id ? [row] : [], cursor: id ? row.seq : null }),
    items,
  });
  const ui = await render(WorkingView, {
    profile: agentScope.profile,
    session: agentSession.session,
    insetTop: 0,
    onclose: vi.fn(),
  });
  await expect.element(ui.getByText("Earlier history is in Codex.")).not.toBeInTheDocument();
  await ui.getByRole("button", { name: "Load earlier messages" }).click();
  await expect.element(ui.getByText("Earlier history is in Codex.")).toBeVisible();
  expect(items).toHaveBeenCalledExactlyOnceWith(agentSession.session, row.seq, 100);
});

test("keeps at most sixty transcript rows mounted for a long session", async () => {
  useAgentFixture({
    focus: async (id) => ({
      items: id
        ? Array.from({ length: 2000 }, (_, seq) =>
            agentItem(seq, { kind: "agent", markdown: `Row ${seq}` }),
          )
        : [],
      cursor: null,
    }),
  });
  const ui = await render(WorkingView, {
    profile: agentScope.profile,
    session: agentSession.session,
    insetTop: 0,
    onclose: vi.fn(),
  });
  await expect.element(ui.getByText("Row 1999", { exact: true })).toBeInTheDocument();
  expect(ui.container.querySelectorAll("[data-agent-item]").length).toBeLessThanOrEqual(60);
  expect(ui.container.querySelector('[data-agent-item="item-0"]')).toBeNull();
  await ui.unmount();
});

test("starts with composer focus, preserves refusals, steers, and interrupts with the keyboard", async () => {
  const { send, emit, interrupt } = useAgentFixture();
  send.mockRejectedValueOnce("full");
  const ui = await render(WorkingView, {
    profile: agentScope.profile,
    session: agentSession.session,
    insetTop: 0,
    onclose: vi.fn(),
  });
  const editor = ui.getByRole("textbox", { name: "Message" });
  await expect.element(editor).toHaveFocus();
  await expect.element(ui.getByText("Verified.")).toBeVisible();
  await editor.fill("First line");
  await userEvent.keyboard("{Shift>}{Enter}{/Shift}");
  await userEvent.keyboard("{Enter}");
  await expect.element(ui.getByRole("alert")).toHaveTextContent("Five agents are running.");
  await expect.element(editor).toHaveValue("First line\n");
  emit({ kind: "state", value: { kind: "working", value: { turn: "turn-one" } } });
  await expect.element(ui.getByRole("button", { name: "Steer" })).toBeEnabled();
  await userEvent.keyboard("{Enter}");
  await expect.element(ui.getByText("Message sent to the current turn")).toBeVisible();
  await expect.element(editor).toHaveValue("");
  expect(send.mock.calls[1]?.[0]).toEqual({
    session: agentSession.session,
    text: "First line",
    attachments: [],
    handoff: null,
  });
  await userEvent.keyboard("{Control>}.{/Control}");
  expect(interrupt).toHaveBeenCalledExactlyOnceWith(agentSession.session);
  await ui.unmount();
});

test("a just-started session waits calmly, and only a session that never comes reads as gone", async () => {
  let project: ((sessions: (typeof agentSession)[]) => void) | undefined;
  useAgentFixture({
    subscribe: (scope, receive) => {
      project = (sessions) => receive.sessions({ space: scope.space, sessions });
      project([agentSession]);
      return () => {};
    },
  });
  agentSessions.expect("new-session");
  const ui = await render(WorkingView, {
    profile: agentScope.profile,
    session: "new-session",
    insetTop: 0,
    onclose: vi.fn(),
  });
  await expect.element(ui.getByRole("status")).toHaveTextContent("Loading…");
  expect(document.body.textContent).not.toContain("no longer available");
  project?.([agentSession, { ...agentSession, session: "new-session", title: "Fresh" }]);
  await expect.element(ui.getByRole("textbox", { name: "Message" })).toHaveFocus();
  project?.([agentSession]);
  const gone = ui.getByText("This session is no longer available here.");
  await expect.element(gone).toBeVisible();
  expect(getComputedStyle(gone.element()).paddingInlineStart).toBe("24px");
  await ui.unmount();
});

test("the note after sending goes once the message shows in the transcript", async () => {
  const { send, emit } = useAgentFixture();
  send.mockResolvedValueOnce({ disposition: "started" });
  const ui = await render(WorkingView, {
    profile: agentScope.profile,
    session: agentSession.session,
    insetTop: 0,
    onclose: vi.fn(),
  });
  await expect.element(ui.getByText("Verified.")).toBeVisible();
  await ui.getByRole("textbox", { name: "Message" }).fill("Create hello.");
  await userEvent.keyboard("{Enter}");
  await expect.element(ui.getByText("Message accepted")).toBeVisible();
  emit({
    kind: "item",
    value: agentItem(90, { kind: "user", text: "Create hello.", attachments: [], handoff: null }),
  });
  await expect.element(ui.getByText("Message accepted")).not.toBeInTheDocument();
  await ui.unmount();
});

test("shows Queue and limits attachment grants to eight", async () => {
  const { attach, emit } = useAgentFixture();
  for (let index = 0; index < 8; index += 1) {
    const attachment: AttachmentV1 = { id: `grant-${index}`, label: `file-${index}`, kind: "file" };
    attach.mockResolvedValueOnce(attachment);
  }
  const ui = await render(WorkingView, {
    profile: agentScope.profile,
    session: reviewerSession.session,
    insetTop: 0,
    onclose: vi.fn(),
  });
  await expect.element(ui.getByText("Verified.")).toBeVisible();
  emit({ kind: "state", value: { kind: "working", value: { turn: "turn-one" } } });
  for (let index = 0; index < 8; index += 1) {
    await ui.getByRole("button", { name: "Add attachment" }).click();
    await page.getByRole("menuitem", { name: "File path" }).click();
    await expect.element(ui.getByText(`file-${index}`, { exact: true })).toBeVisible();
  }
  await expect.element(ui.getByRole("button", { name: "Add attachment" })).toBeDisabled();
  await expect.element(ui.getByRole("button", { name: "Queue" })).toBeEnabled();
  expect(attach).toHaveBeenCalledTimes(8);
  await ui.unmount();
});

function startProps(extra: Record<string, unknown> = {}) {
  return {
    ...agentScope,
    area: null,
    mode: "new" as const,
    onclose: vi.fn(),
    onstarted: vi.fn(),
    ...extra,
  };
}

test("choosing an agent starts it at once in its folder, with the composer focused", async () => {
  const recent = { ...agentFolder, trusted: true };
  const { start } = useAgentFixture({ defaultFolder: async () => recent });
  const props = startProps({ agent: "claude_code" });
  const ui = await render(SessionStart, props);
  await expect.poll(() => props.onstarted.mock.calls[0]?.[0]).toBe("new-session");
  expect(start).toHaveBeenCalledExactlyOnceWith(
    expect.objectContaining({
      folder: { kind: "grant", grant: recent.grant },
      provider: "claude",
      model: null,
      effort: null,
      mode: "ask",
      confirm_full_access: false,
      text: "",
    }),
  );
  await expect.element(ui.getByRole("heading", { name: "Claude Code" })).toBeVisible();
  await expect.element(ui.getByRole("textbox", { name: "Message" })).toHaveFocus();
  expect(ui.getByRole("button", { name: /Codex/u }).query()).toBeNull();
  expect(ui.getByRole("dialog").query()).toBeNull();
  await ui.unmount();
});

test("words from the field start the agent working, in a new folder when none is set", async () => {
  const { start } = useAgentFixture({ providers: async () => [codexProvider] });
  const props = startProps({ text: "  Fix the parser  " });
  const ui = await render(SessionStart, props);
  await expect.poll(() => props.onstarted.mock.calls.length).toBe(1);
  expect(start).toHaveBeenCalledExactlyOnceWith(
    expect.objectContaining({
      folder: { kind: "new_folder" },
      provider: "codex",
      text: "Fix the parser",
    }),
  );
  await ui.unmount();
});

test("an untrusted folder asks once, and trusting it, another folder or a new one starts", async () => {
  const { start, trustFolder } = useAgentFixture({ defaultFolder: async () => agentFolder });
  const props = startProps({ agent: "codex" });
  const ui = await render(SessionStart, props);
  await expect.element(ui.getByText("AGENTS.md", { exact: true })).toBeVisible();
  expect(start).not.toHaveBeenCalled();
  await ui.getByRole("button", { name: "Trust folder" }).click();
  expect(trustFolder).toHaveBeenCalledExactlyOnceWith(agentFolder.grant);
  await expect.poll(() => props.onstarted.mock.calls.length).toBe(1);
  expect(start).toHaveBeenCalledExactlyOnceWith(
    expect.objectContaining({ folder: { kind: "grant", grant: agentFolder.grant } }),
  );
  await ui.unmount();

  const other = startProps({ agent: "codex" });
  const again = await render(SessionStart, other);
  await again.getByRole("button", { name: "Use a new folder" }).click();
  await expect.poll(() => other.onstarted.mock.calls.length).toBe(1);
  expect(start).toHaveBeenLastCalledWith(
    expect.objectContaining({ folder: { kind: "new_folder" } }),
  );
  await again.unmount();
});

test("words typed while it starts carry into the session's composer", async () => {
  let settle!: (value: { session: string }) => void;
  const start = vi.fn<AgentTransport["start"]>(() => new Promise((resolve) => (settle = resolve)));
  useAgentFixture({ start, defaultFolder: async () => ({ ...agentFolder, trusted: true }) });
  const props = startProps({ agent: "codex" });
  const ui = await render(SessionStart, props);
  const editor = ui.getByRole("textbox", { name: "Message" });
  await expect.element(editor).toHaveFocus();
  await expect.poll(() => start.mock.calls.length).toBe(1);
  await userEvent.keyboard("Check the tests");
  await expect.element(ui.getByRole("button", { name: "Starting session…" })).toBeDisabled();
  settle({ session: agentSession.session });
  await expect.poll(() => props.onstarted.mock.calls.length).toBe(1);
  await ui.unmount();
  const view = await render(WorkingView, {
    profile: agentScope.profile,
    session: agentSession.session,
    insetTop: 0,
    onclose: vi.fn(),
  });
  await expect
    .element(view.getByRole("textbox", { name: "Message" }))
    .toHaveValue("Check the tests");
  await view.unmount();
});

test("a missing, outdated or signed-out agent says why in words with one action", async () => {
  const cases = [
    { providers: [codexProvider], text: "Claude Code isn't installed on this computer." },
    {
      providers: [{ ...claudeProvider, below_floor: true }],
      text: "This version of Claude Code is too old to start a session. Update it, then try again.",
    },
    {
      providers: [{ ...claudeProvider, signed_in: { kind: "no" } as const }],
      text: "Claude Code is signed out. Sign in to it, then try again.",
    },
  ];
  for (const { providers, text } of cases) {
    const { start } = useAgentFixture({ providers: async () => providers });
    const ui = await render(SessionStart, startProps({ agent: "claude_code" }));
    await expect.element(ui.getByRole("status")).toHaveTextContent(text);
    await expect.element(ui.getByRole("button", { name: "Open Settings" })).toBeVisible();
    expect(start).not.toHaveBeenCalled();
    await ui.unmount();
    dispose?.();
    dispose = undefined;
  }
});

test("a refused start says why and tries again from the same screen", async () => {
  const start = vi.fn<AgentTransport["start"]>();
  start.mockRejectedValueOnce("create_folder").mockResolvedValue({ session: "new-session" });
  useAgentFixture({ start });
  const props = startProps({ agent: "codex" });
  const ui = await render(SessionStart, props);
  await expect.element(ui.getByRole("status")).toHaveTextContent("Couldn't create a task folder");
  expect(props.onstarted).not.toHaveBeenCalled();
  await ui.getByRole("button", { name: "Try again" }).click();
  await expect.poll(() => props.onstarted.mock.calls[0]?.[0]).toBe("new-session");
  expect(start).toHaveBeenCalledTimes(2);
  await ui.unmount();
});

test("only offers copy for an active external session and gates a missing folder on a grant", async () => {
  const { continueSession } = useAgentFixture();
  const ui = await render(StartSheet, {
    ...agentScope,
    area: null,
    mode: "continue",
    onclose: vi.fn(),
    onstarted: vi.fn(),
  });
  await ui.getByRole("button", { name: /Repair the parser/u }).click();
  await expect
    .element(ui.getByRole("button", { name: "Continue", exact: true }))
    .not.toBeInTheDocument();
  await ui.getByRole("button", { name: "Open a copy" }).click();
  expect(continueSession).toHaveBeenCalledExactlyOnceWith(
    expect.objectContaining({ native: agentFound.native, how: "copy" }),
  );
  await ui.getByRole("button", { name: /Missing project/u }).click();
  await expect.element(ui.getByRole("button", { name: "Continue", exact: true })).toBeDisabled();
  await ui.getByRole("button", { name: "Choose folder…" }).click();
  await ui.getByRole("button", { name: "Trust folder" }).click();
  await ui.getByRole("button", { name: "Continue", exact: true }).click();
  expect(continueSession).toHaveBeenLastCalledWith(
    expect.objectContaining({
      native: "missing",
      how: "continue",
      folder_override: agentFolder.grant,
    }),
  );
  await ui.unmount();
});

test("the request card in list density does not auto-answer", async () => {
  const { answer } = useAgentFixture();
  const ui = await render(RequestCard, { need: agentNeed, density: "list" });
  await expect.element(ui.getByRole("region", { name: "Run a command" })).toBeVisible();
  expect(answer).not.toHaveBeenCalled();
  await ui.unmount();
});
