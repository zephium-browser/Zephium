import "$styles/global.css";
import { afterEach, expect, test, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import type { SessionTile } from "$domain/sessions";
import AgentCard from "../components/agents/AgentCard.svelte";

const shots = "../../../../../target/look/code";
const now = Date.parse("2026-12-04T10:00:00Z");
const base: SessionTile = {
  id: "s",
  area: "desk",
  agent: "codex",
  title: "Rate limit the public search endpoint",
  request: "Rate limit the public search endpoint",
  model: "GPT-5.2 Codex",
  folder: "/Users/sam/Code/ledger-api",
  continuity: "new",
  pair: null,
  state: "working",
  reason: null,
  tail: [],
  ask: null,
  lit: false,
  startedAt: now - 12 * 60_000,
  updatedAt: now,
  desk: "desk",
  changedFiles: 0,
  plan: null,
};

const tiles: SessionTile[] = [
  {
    ...base,
    id: "build",
    tail: [
      { id: "1", kind: "diff", text: "src/middleware/rate-limit.ts", at: now - 4000 },
      { id: "2", kind: "command", text: "pnpm vitest run test/rate-limit.test.ts", at: now - 3000 },
      { id: "3", kind: "diff", text: "src/routes/search.ts", at: now - 2000 },
      { id: "4", kind: "command", text: "pnpm tsc --noEmit", at: now - 1000 },
    ],
    changedFiles: 3,
    plan: { done: 2, total: 4 },
  },
  {
    ...base,
    id: "ask",
    title: "Move invoices to the new PDF renderer",
    state: "needs_you",
    ask: {
      id: "a",
      kind: "approval",
      text: "Run pnpm db:migrate --env staging?",
      options: [],
    },
    changedFiles: 5,
  },
  {
    ...base,
    id: "review",
    agent: "claude_code",
    title: "Review the rate limiting change",
    state: "done",
    startedAt: now - 4 * 60_000,
    tail: [
      {
        id: "1",
        kind: "message",
        at: now,
        text: "PASS. The window resets correctly and the 429 body matches the API guide.",
      },
    ],
    changedFiles: 0,
    pair: { role: "reviewer", round: 1, limit: 3 },
  },
  {
    ...base,
    id: "failed",
    agent: "claude_code",
    title: "Fix the flaky webhook retry test",
    state: "failed",
    reason: "The agent stopped unexpectedly. Restart it to pick up where it left off.",
    changedFiles: 1,
  },
];

const disposers: (() => Promise<void>)[] = [];
afterEach(async () => {
  for (const dispose of disposers.splice(0)) await dispose();
  delete document.documentElement.dataset.theme;
});

test("desk cards in their four states", async () => {
  await page.viewport(760, 520);
  const ground = document.createElement("div");
  Object.assign(ground.style, { position: "fixed", inset: "0", background: "var(--color-page)" });
  document.body.append(ground);
  disposers.push(async () => ground.remove());
  for (const [index, tile] of tiles.entries()) {
    const ui = await render(AgentCard, {
      id: `desk-agent:${tile.id}`,
      tile,
      now,
      round: tile.pair ? { round: tile.pair.round, limit: tile.pair.limit } : null,
      onopen: vi.fn(),
      onconnect: vi.fn(),
      onleave: vi.fn(),
      onreview: vi.fn(),
    });
    Object.assign(ui.container.style, {
      position: "fixed",
      left: `${48 + (index % 2) * 344}px`,
      top: `${48 + Math.floor(index / 2) * 232}px`,
    });
    disposers.push(() => ui.unmount());
  }
  const build = document.querySelector('[data-agent-card="build"]')!;
  expect([...build.querySelectorAll(".part")].map((part) => part.textContent?.trim())).toEqual([
    "Ran pnpm vitest run test/rate-limit.test.ts",
    "Edited search.ts",
  ]);
  expect(build.querySelector(".step")?.textContent).toContain("pnpm tsc --noEmit");
  const ask = document.querySelector('[data-agent-card="ask"]')!;
  expect(ask.querySelector(".parts")).toBeNull();
  for (const card of document.querySelectorAll<HTMLElement>(".agent-card .face"))
    expect(card.scrollHeight).toBeLessThanOrEqual(card.clientHeight);
  for (const theme of ["light", "dark"]) {
    document.documentElement.dataset.theme = theme;
    await new Promise((done) => setTimeout(done, 600));
    await page.screenshot({ path: `${shots}/cards-${theme}.png` });
  }
});
