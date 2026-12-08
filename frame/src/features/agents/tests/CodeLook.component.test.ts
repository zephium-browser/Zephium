import "$styles/global.css";
import { afterEach, expect, test, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import { agentSessions } from "$domain/agent-sessions";
import {
  agentCapabilities,
  agentFound,
  agentScope,
  claudeProvider,
  codexProvider,
} from "$shared/testing/agent-sessions";
import SessionStart from "../components/SessionStart.svelte";
import StartSheet from "../components/StartSheet.svelte";
import WorkingView from "../components/WorkingView.svelte";
import {
  recordedClaude,
  recordedCodex,
  recordedItems,
  recordedNeed,
  recordedReview,
} from "./recorded-session";
import { transportFixture } from "./transport-fixture";

vi.mock("$domain/surface", () => ({ holdChromeModal: () => () => {}, surface: {} }));

const shots = "../../../../../target/look/code";
const settle = () => new Promise((done) => setTimeout(done, 400));
let dispose: (() => void) | undefined;
afterEach(() => {
  dispose?.();
  dispose = undefined;
  delete document.documentElement.dataset.theme;
});

function install(needs = true) {
  dispose = agentSessions.install(
    transportFixture({
      subscribe: (scope, receive) => {
        receive.sessions({ space: scope.space, sessions: [recordedCodex, recordedClaude] });
        receive.needs({ space: scope.space, items: needs ? [recordedNeed] : [] });
        return () => {};
      },
      focus: async (id) => ({
        items: id === recordedClaude.session ? recordedReview : id ? recordedItems : [],
        cursor: null,
      }),
      providers: async () => [codexProvider, claudeProvider],
      launchOptions: async (provider) =>
        provider.kind === "claude"
          ? {
              ...agentCapabilities,
              models: [
                { id: "opus", label: "Opus 4.5" },
                { id: "sonnet", label: "Sonnet 4.5" },
              ],
              efforts: [],
              modes: [
                { id: "default", label: "Ask before edits" },
                { id: "acceptEdits", label: "Accept edits" },
                { id: "plan", label: "Plan first" },
                { id: "bypassPermissions", label: "Full access" },
              ],
            }
          : recordedCodex.capabilities,
      defaultFolder: async () => ({
        grant: "g",
        display: "/Users/sam/Code/ledger-api",
        trusted: true,
        settings_files: [],
      }),
      resolveHandoff: async () => ({
        source: { session: recordedCodex.session, source: { kind: "turn", turn: "turn-1" } },
        provider: codexProvider.provider,
        task: recordedCodex.title,
        folder_display: recordedCodex.folder_display,
        excerpt: "Rate limiting is on for GET /v1/search.",
        diff: null,
        files: ["src/middleware/rate-limit.ts", "src/routes/search.ts"],
      }),
      discover: async () => ({
        rows: [
          {
            ...agentFound,
            title: "Migrate invoices to the new PDF renderer",
            folder_display: "/Users/sam/Code/ledger-api",
            branch: "feat/pdf-renderer",
            updated_at: new Date(Date.now() - 42 * 60_000).toISOString(),
          },
          {
            ...agentFound,
            native: "two",
            title: "Fix flaky webhook retry test",
            folder_display: "/Users/sam/Code/ledger-web",
            branch: "main",
            updated_at: new Date(Date.now() - 26 * 3_600_000).toISOString(),
          },
        ],
        cursor: null,
      }),
      preview: async () => recordedReview,
    }),
    () => agentScope,
  );
}

async function shoot(name: string, widths: readonly [number, number][]) {
  for (const [width, height] of widths) {
    await page.viewport(width, height);
    for (const theme of ["light", "dark"]) {
      document.documentElement.dataset.theme = theme;
      await settle();
      await page.screenshot({ path: `${shots}/${name}-${theme}-${width}.png` });
    }
  }
}

function frame(container: HTMLElement) {
  Object.assign(container.style, {
    position: "fixed",
    inset: "0",
    background: "var(--color-page)",
  });
}

test("the full session view with a recorded Codex run", async () => {
  install();
  const ui = await render(WorkingView, {
    profile: agentScope.profile,
    session: recordedCodex.session,
    insetTop: 0,
    onclose: vi.fn(),
    onreview: vi.fn(),
  });
  frame(ui.container);
  await expect.element(ui.getByText("Rate limiting is on for")).toBeVisible();
  await shoot("session", [
    [1200, 800],
    [1680, 1000],
  ]);
  await ui.getByText("3 files changed").click();
  const file = ui.getByRole("button", { name: /rate-limit\.ts.*src\/middleware/u }).first();
  await file.click();
  file.element().scrollIntoView({ block: "start" });
  await shoot("session-diff", [[1200, 800]]);
  await ui.unmount();
});

test("the review session from Claude Code", async () => {
  install(false);
  const ui = await render(WorkingView, {
    profile: agentScope.profile,
    session: recordedClaude.session,
    insetTop: 0,
    onclose: vi.fn(),
  });
  frame(ui.container);
  await expect.element(ui.getByText("Window reset.")).toBeVisible();
  await shoot("review", [[1200, 800]]);
  await ui.unmount();
});

test("one start: the running session's first screen, a folder to trust, and continue", async () => {
  let trustAsked = false;
  const start = () => new Promise<never>(() => {});
  dispose = agentSessions.install(
    transportFixture({
      subscribe: (scope, receive) => {
        receive.sessions({ space: scope.space, sessions: [recordedCodex, recordedClaude] });
        return () => {};
      },
      providers: async () => [codexProvider, claudeProvider],
      launchOptions: async () => recordedCodex.capabilities,
      defaultFolder: async () => ({
        grant: "g",
        display: "/Users/sam/Code/ledger-api",
        trusted: !trustAsked,
        settings_files: trustAsked ? ["AGENTS.md", ".codex/config.toml"] : [],
      }),
      start,
    }),
    () => agentScope,
  );
  const first = await render(SessionStart, {
    ...agentScope,
    area: null,
    agent: "codex",
    mode: "new",
    onclose: vi.fn(),
    onstarted: vi.fn(),
  });
  frame(first.container);
  await expect.element(first.getByText("Starting", { exact: true }).first()).toBeVisible();
  await shoot("start", [[1200, 800]]);
  await first.unmount();
  trustAsked = true;
  const trust = await render(SessionStart, {
    ...agentScope,
    area: null,
    agent: "codex",
    mode: "new",
    onclose: vi.fn(),
    onstarted: vi.fn(),
  });
  frame(trust.container);
  await expect.element(trust.getByRole("button", { name: "Trust folder" })).toBeVisible();
  await shoot("start-trust", [[1200, 800]]);
  await trust.unmount();
  dispose?.();
  install(false);
  const ui = await render(StartSheet, {
    ...agentScope,
    area: null,
    agent: "codex",
    mode: "continue",
    onclose: vi.fn(),
    onstarted: vi.fn(),
  });
  await ui.getByRole("button", { name: /Migrate invoices/u }).click();
  await shoot("continue", [[1200, 800]]);
  await ui.unmount();
});

test("the header row's model and access choices", async () => {
  install(false);
  const ui = await render(WorkingView, {
    profile: agentScope.profile,
    session: recordedClaude.session,
    insetTop: 0,
    onclose: vi.fn(),
  });
  frame(ui.container);
  await expect.element(ui.getByText("Window reset.")).toBeVisible();
  await ui.getByRole("button", { name: "Model", exact: true }).click();
  await expect.element(page.getByRole("menuitemcheckbox", { name: "Medium" })).toBeVisible();
  await shoot("header-model", [[1200, 800]]);
  await ui.unmount();
});
