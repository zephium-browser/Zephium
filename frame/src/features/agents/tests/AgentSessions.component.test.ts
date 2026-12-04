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

async function typeMessage(editor: HTMLTextAreaElement, text: string, settle: () => Promise<void>) {
  const blur = vi.fn();
  editor.addEventListener("blur", blur);
  try {
    for (const [index, key] of Array.from(text).entries()) {
      await new Promise((resolve) => setTimeout(resolve, 20));
      if (index === 14) await settle();
      expect(document.activeElement).toBe(editor);
      await userEvent.keyboard(key);
      expect(document.activeElement).toBe(editor);
      expect(editor.value).toBe(text.slice(0, index + 1));
    }
    expect(blur).not.toHaveBeenCalled();
  } finally {
    editor.removeEventListener("blur", blur);
  }
}

test("the working header shows session details and keeps a refused rename open", async () => {
  const rename = vi.fn<AgentTransport["rename"]>().mockRejectedValue("busy");
  useAgentFixture({ rename });
  const onclose = vi.fn();
  const ui = await render(WorkingView, {
    profile: agentScope.profile,
    session: agentSession.session,
    taskTitle: "Parser task",
    insetTop: 0,
    onclose,
  });
  await expect.element(ui.getByRole("heading", { name: agentSession.title })).toBeVisible();
  await expect.element(ui.getByText("Parser task", { exact: true })).toBeVisible();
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

test("requires folder trust and an explicit red Full access confirmation before admitting a start", async () => {
  const { start, trustFolder } = useAgentFixture();
  const onstarted = vi.fn();
  const ui = await render(StartSheet, {
    ...agentScope,
    area: null,
    mode: "new",
    onclose: vi.fn(),
    onstarted,
  });
  await ui.getByRole("button", { name: "Choose folder…" }).click();
  await expect.element(ui.getByText("AGENTS.md", { exact: true })).toBeVisible();
  await expect.element(ui.getByRole("button", { name: "Start session" })).toBeDisabled();
  await ui.getByRole("button", { name: "Trust folder" }).click();
  expect(trustFolder).toHaveBeenCalledExactlyOnceWith(agentFolder.grant);
  await ui.getByRole("button", { name: "Mode", exact: true }).click();
  await page.getByRole("menuitemcheckbox", { name: "Full access" }).click();
  await expect.element(ui.getByRole("button", { name: "Start session" })).toBeDisabled();
  expect(start).not.toHaveBeenCalled();
  await ui.getByRole("button", { name: "Enable Full access" }).click();
  await ui.getByRole("button", { name: "Start session" }).click();
  expect(start).toHaveBeenCalledExactlyOnceWith(
    expect.objectContaining({
      folder: { kind: "grant", grant: agentFolder.grant },
      mode: "danger-full-access",
      confirm_full_access: true,
    }),
  );
  await expect.poll(() => onstarted.mock.calls[0]?.[0]).toBe("new-session");
  await ui.unmount();
});

test("a new task folder is selected by default and Start waits for native settlement", async () => {
  const onstarted = vi.fn();
  let settle!: (value: { session: string }) => void;
  const start = vi.fn<AgentTransport["start"]>();
  start.mockRejectedValueOnce("create_folder");
  start.mockImplementationOnce(() => new Promise((resolve) => (settle = resolve)));
  const choose = vi.fn<AgentTransport["defaultFolder"]>().mockResolvedValue(null);
  useAgentFixture({ start, defaultFolder: choose });
  const ui = await render(StartSheet, {
    ...agentScope,
    area: null,
    mode: "new",
    onclose: vi.fn(),
    onstarted,
  });
  await expect.element(ui.getByText("A new folder for this task")).toBeVisible();
  await expect.element(ui.getByRole("button", { name: "Choose folder…" })).toBeVisible();
  const button = ui.getByRole("button", { name: "Start session" });
  await button.click();
  expect(choose).toHaveBeenCalledExactlyOnceWith(agentScope.space, null);
  expect(start).toHaveBeenCalledExactlyOnceWith(
    expect.objectContaining({ folder: { kind: "new_folder" } }),
  );
  await expect.element(ui.getByRole("alert")).toHaveTextContent("Couldn't create a task folder");
  expect(onstarted).not.toHaveBeenCalled();
  await button.click();
  await expect.element(ui.getByRole("button", { name: "Starting session…" })).toBeDisabled();
  expect(onstarted).not.toHaveBeenCalled();
  settle({ session: "new-session" });
  await expect.poll(() => onstarted.mock.calls[0]?.[0]).toBe("new-session");
  await ui.unmount();
});

test("typing in the start sheet keeps the same editor as launch options arrive", async () => {
  let resolveOptions!: (options: typeof agentCapabilities) => void;
  const options = new Promise<typeof agentCapabilities>((resolve) => (resolveOptions = resolve));
  const { start } = useAgentFixture({ launchOptions: () => options });
  start.mockRejectedValueOnce("busy");
  const ui = await render(StartSheet, {
    ...agentScope,
    area: null,
    mode: "new",
    onclose: vi.fn(),
    onstarted: vi.fn(),
  });
  const message = ui.getByRole("textbox", { name: "Message" });
  await message.click();
  const editor = message.element() as HTMLTextAreaElement;
  const text = "Review the parser changes and explain the shortest safe fix.";
  await typeMessage(editor, text, async () => {
    resolveOptions(agentCapabilities);
    await expect.element(ui.getByRole("button", { name: "Start session" })).toBeEnabled();
  });
  await expect.element(message).toHaveValue(text);
  expect(document.activeElement).toBe(editor);
  const committing = new KeyboardEvent("keydown", {
    key: "Enter",
    bubbles: true,
    cancelable: true,
  });
  Object.defineProperty(committing, "keyCode", { value: 229 });
  editor.dispatchEvent(committing);
  expect(start).not.toHaveBeenCalled();
  await userEvent.keyboard("{Enter}");
  await expect.element(ui.getByRole("alert")).toHaveTextContent("The agent is busy.");
  expect(start).toHaveBeenCalledExactlyOnceWith(expect.objectContaining({ text }));
  await expect.element(message).toHaveValue(text);
  expect(document.activeElement).toBe(editor);
  await ui.unmount();
}, 10000);

test("a typing burst in the settled start sheet stays in the dialog and submits intact", async () => {
  const { start } = useAgentFixture({
    defaultFolder: async () => ({ ...agentFolder, trusted: true }),
    providers: async () => [codexProvider],
  });
  const onclose = vi.fn();
  const onstarted = vi.fn();
  const ui = await render(StartSheet, {
    ...agentScope,
    area: null,
    mode: "new",
    onclose,
    onstarted,
  });
  await expect.element(ui.getByRole("button", { name: "Start session" })).toBeEnabled();
  const message = ui.getByRole("textbox", { name: "Message" });
  await message.click();
  const editor = message.element();
  const captured = vi.fn((event: KeyboardEvent) => event.target);
  const bubbled = vi.fn();
  const blur = vi.fn();
  window.addEventListener("keydown", captured, true);
  window.addEventListener("keydown", bubbled);
  editor.addEventListener("blur", blur);
  try {
    const text = "Three bullets: what changed, why it matters and how to verify it.";
    await userEvent.keyboard(text);
    expect(
      captured.mock.results.filter(({ value }) => value === editor).length,
    ).toBeGreaterThanOrEqual(text.length);
    expect(blur).not.toHaveBeenCalled();
    expect(document.activeElement).toBe(editor);
    await expect.element(message).toHaveValue(text);
    await userEvent.keyboard("{Enter}");
    expect(start).toHaveBeenCalledExactlyOnceWith(expect.objectContaining({ text }));
    await expect.poll(() => onstarted.mock.calls.length).toBe(1);
    await userEvent.keyboard("{Escape}");
    expect(onclose).toHaveBeenCalledTimes(1);
    expect(bubbled).not.toHaveBeenCalled();
  } finally {
    window.removeEventListener("keydown", captured, true);
    window.removeEventListener("keydown", bubbled);
    editor.removeEventListener("blur", blur);
    await ui.unmount();
  }
});

test("a long task folder keeps the start sheet controls inside the sheet", async () => {
  const title = "A-long-task-title-with-no-breaks-".repeat(4) + "final";
  const display = `/Users/qa/Zephium/Tasks/${title}`;
  useAgentFixture({ defaultFolder: async () => ({ ...agentFolder, display, trusted: true }) });
  const ui = await render(StartSheet, {
    ...agentScope,
    area: null,
    mode: "new",
    onclose: vi.fn(),
    onstarted: vi.fn(),
  });
  const sheet = ui.getByRole("dialog", { name: "New coding session" });
  const controls = ["Refresh", "Choose folder…", "Start session"].map((name) =>
    ui.getByRole("button", { name, exact: true }),
  );
  try {
    await expect.element(controls[2]!).toBeEnabled();
    const path = ui.container.querySelector<HTMLElement>(".folder-path")!;
    expect(path.title).toBe(display);
    expect(path.textContent).toBe(`~/Zephium/Tasks/${title}`);
    for (const width of [900, 400]) {
      await page.viewport(width, 800);
      const dialog = sheet.element();
      const bounds = dialog.getBoundingClientRect();
      expect(bounds.width).toBeLessThanOrEqual(Math.min(620, width - 32));
      expect(dialog.scrollWidth).toBe(dialog.clientWidth);
      const head = path.firstElementChild!;
      const tail = path.lastElementChild!.getBoundingClientRect();
      const suffix = path.lastElementChild!.firstElementChild!.getBoundingClientRect();
      expect(head.scrollWidth).toBeGreaterThan(head.clientWidth);
      expect(suffix.left).toBeLessThan(tail.left);
      expect(Math.abs(suffix.right - tail.right)).toBeLessThanOrEqual(1);
      expect(tail.right).toBeLessThanOrEqual(bounds.right);
      for (const control of controls) {
        await expect.element(control).toBeVisible();
        const button = control.element().getBoundingClientRect();
        expect(button.left).toBeGreaterThanOrEqual(bounds.left);
        expect(button.right).toBeLessThanOrEqual(bounds.right);
      }
    }
  } finally {
    await ui.unmount();
  }
});

test("preselects a recent folder and shows installed agents without account identifiers", async () => {
  const recent = { ...agentFolder, trusted: true };
  const claude = {
    ...claudeProvider,
    signed_in: { kind: "yes", value: "user@example.invalid" } as const,
  };
  const { start } = useAgentFixture({
    defaultFolder: async () => recent,
    providers: async () => [
      codexProvider,
      claude,
      {
        ...codexProvider,
        provider: { kind: "acp", label: "Gemini", acp_agent: "gemini" },
        path: null,
      },
    ],
  });
  const ui = await render(StartSheet, {
    ...agentScope,
    area: null,
    agent: "claude_code",
    mode: "new",
    onclose: vi.fn(),
    onstarted: vi.fn(),
  });
  await expect
    .poll(() => ui.container.querySelector(".folder-path")?.textContent)
    .toBe(recent.display);
  await expect
    .element(ui.getByRole("button", { name: /Claude Code Signed in · 1.0.0/ }))
    .toHaveAttribute("aria-pressed", "true");
  expect(ui.getByText("Gemini", { exact: true }).query()).toBeNull();
  expect(ui.getByText("user@example.invalid", { exact: true }).query()).toBeNull();
  await ui.getByRole("button", { name: "Start session" }).click();
  expect(start).toHaveBeenCalledExactlyOnceWith(
    expect.objectContaining({ folder: { kind: "grant", grant: recent.grant }, provider: "claude" }),
  );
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

test("sixty keystrokes keep their value and focus when a provider refresh returns empty", async () => {
  let finish!: (value: []) => void;
  const refreshed = new Promise<[]>((resolve) => (finish = resolve));
  const providers = vi
    .fn<AgentTransport["providers"]>()
    .mockResolvedValueOnce([codexProvider])
    .mockReturnValueOnce(refreshed)
    .mockResolvedValue([codexProvider]);
  const { start } = useAgentFixture({ providers });
  const ui = await render(StartSheet, {
    ...agentScope,
    area: null,
    mode: "new",
    onclose: vi.fn(),
    onstarted: vi.fn(),
  });
  const button = ui.getByRole("button", { name: "Start session" });
  await expect.element(button).toBeEnabled();
  const refresh = ui.getByRole("button", { name: "Refresh" });
  await refresh.click();
  const field = ui.getByRole("textbox", { name: "Message" });
  await field.click();
  const editor = field.element() as HTMLTextAreaElement;
  const text = "Review the parser changes and explain the shortest safe fix.";
  await typeMessage(editor, text, async () => {
    finish([]);
    await expect.element(ui.getByText("No agents installed.")).toBeVisible();
  });
  await expect.element(field).toHaveValue(text);
  await expect.element(button).toBeDisabled();
  await userEvent.keyboard("{Enter}");
  expect(start).not.toHaveBeenCalled();
  expect(document.activeElement).toBe(editor);
  await refresh.click();
  await button.click();
  expect(start).toHaveBeenCalledExactlyOnceWith(expect.objectContaining({ text }));
  await ui.unmount();
}, 10000);

test("choosing a protected folder warns before admission and choosing a safe folder clears it", async () => {
  const pickFolder = vi
    .fn<AgentTransport["pickFolder"]>()
    .mockResolvedValueOnce({ ...agentFolder, trusted: true, protected: true })
    .mockResolvedValueOnce({ ...agentFolder, trusted: true });
  const start = vi.fn<AgentTransport["start"]>();
  useAgentFixture({ pickFolder, start });
  const ui = await render(StartSheet, {
    ...agentScope,
    area: null,
    mode: "new",
    onclose: vi.fn(),
    onstarted: vi.fn(),
  });
  const pick = ui.getByRole("button", { name: "Choose folder…" });
  await pick.click();
  const warning = ui.getByText("macOS will ask to allow access to this folder.");
  await expect.element(warning).toBeVisible();
  expect(start).not.toHaveBeenCalled();
  await pick.click();
  await expect.poll(() => warning.query()).toBeNull();
  await ui.unmount();
});
