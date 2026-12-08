import type {
  AgentItemV1,
  AgentNeedV1,
  AgentSessionV1,
  ItemBody,
  ItemStatus,
} from "$shared/ipc/bindings";
import {
  agentCapabilities,
  claudeProvider,
  codexProvider,
  agentSession,
} from "$shared/testing/agent-sessions";

const FOLDER = "/Users/sam/Code/ledger-api";
const at = (minute: number) => `2026-12-04T09:${String(minute).padStart(2, "0")}:00Z`;

export const recordedCodex: AgentSessionV1 = {
  ...agentSession,
  session: "codex-rate-limit",
  task: "area-one",
  home_desk: "desk-one",
  request:
    "Add rate limiting to the public search endpoint. 60 requests a minute per API key, return 429 with Retry-After, and cover it with tests.",
  started_at: at(2),
  title: "Rate limit the public search endpoint",
  provider: codexProvider.provider,
  folder_name: "ledger-api",
  folder_display: FOLDER,
  model_label: "gpt-5.2-codex",
  state: { kind: "working", value: { turn: "turn-2" } },
  line: "Running pnpm vitest run test/rate-limit.test.ts",
  last_text: "",
  changed_files: 3,
  plan: { done: 3, total: 4 },
  attention: false,
  attention_reason: null,
  tail: [
    {
      id: "t1",
      kind: "diff",
      text: "Edited src/middleware/rate-limit.ts",
      at: at(9),
    },
    {
      id: "t2",
      kind: "command",
      text: "pnpm vitest run test/rate-limit.test.ts",
      at: at(10),
    },
  ],
  updated_at: at(10),
  mode: "ask",
  effort: "medium",
  capabilities: {
    ...agentCapabilities,
    modes: [
      { id: "ask", label: "Ask before changes" },
      { id: "auto", label: "Edit automatically" },
      { id: "danger-full-access", label: "Full access" },
    ],
    models: [
      { id: "gpt-5.2-codex", label: "gpt-5.2-codex" },
      { id: "gpt-5.2", label: "gpt-5.2" },
    ],
    efforts: ["low", "medium", "high"],
  },
  program_version: "0.81.0",
};

export const recordedClaude: AgentSessionV1 = {
  ...recordedCodex,
  session: "claude-review",
  request: "Review Codex's rate limiting change before it ships.",
  title: "Review the rate limiting change",
  provider: claudeProvider.provider,
  model_label: "claude-opus-4-5",
  mode: "default",
  effort: "high",
  capabilities: {
    ...recordedCodex.capabilities,
    modes: [
      { id: "default", label: "Ask before edits" },
      { id: "acceptEdits", label: "Accept edits" },
      { id: "plan", label: "Plan first" },
      { id: "bypassPermissions", label: "Full access" },
    ],
    models: [
      { id: "claude-opus-4-5", label: "claude-opus-4-5" },
      { id: "claude-sonnet-4-5", label: "claude-sonnet-4-5" },
      { id: "claude-haiku-4-5", label: "claude-haiku-4-5" },
    ],
  },
  state: { kind: "ready", value: { awake: true } },
  line: "Two notes on the window reset",
  changed_files: 0,
  plan: null,
  attention: true,
  attention_reason: "finished",
  pair_role: "reviewer",
  tail: [
    {
      id: "c1",
      kind: "message",
      text: "Looks good overall. Two notes on the window reset.",
      at: at(14),
    },
  ],
  updated_at: at(14),
};

const RATE_LIMIT = `@@ -0,0 +1,38 @@
+import type { MiddlewareHandler } from "hono";
+import { HTTPException } from "hono/http-exception";
+
+const WINDOW_MS = 60_000;
+const LIMIT = 60;
+
+type Bucket = { count: number; resetAt: number };
+const buckets = new Map<string, Bucket>();
+
+/** 60 requests a minute per API key; the rest get 429 with Retry-After. */
+export function rateLimit(limit = LIMIT, windowMs = WINDOW_MS): MiddlewareHandler {
+  return async (c, next) => {
+    const key = c.req.header("x-api-key") ?? "anonymous";
+    const now = Date.now();
+    let bucket = buckets.get(key);
+    if (!bucket || bucket.resetAt <= now) {
+      bucket = { count: 0, resetAt: now + windowMs };
+      buckets.set(key, bucket);
+    }
+    bucket.count += 1;
+    c.header("X-RateLimit-Limit", String(limit));
+    c.header("X-RateLimit-Remaining", String(Math.max(0, limit - bucket.count)));
+    if (bucket.count > limit) {
+      const retryAfter = Math.ceil((bucket.resetAt - now) / 1000);
+      c.header("Retry-After", String(retryAfter));
+      throw new HTTPException(429, { message: "Too many requests" });
+    }
+    await next();
+  };
+}`;

const SEARCH = `@@ -1,12 +1,14 @@
 import { Hono } from "hono";
 import { zValidator } from "@hono/zod-validator";
+import { rateLimit } from "../middleware/rate-limit";
 import { searchQuery } from "../schemas/search";
 import { searchLedger } from "../services/search";

 export const searchRoute = new Hono();

-searchRoute.get("/v1/search", zValidator("query", searchQuery), async (c) => {
+searchRoute.use("/v1/search", rateLimit());
+searchRoute.get("/v1/search", zValidator("query", searchQuery), async (c) => {
   const { q, limit } = c.req.valid("query");
   const results = await searchLedger(q, { limit });
   return c.json({ results });
 });`;

const TEST = `@@ -0,0 +1,24 @@
+import { describe, expect, it, vi } from "vitest";
+import { app } from "../src/app";
+
+describe("rate limit", () => {
+  it("allows 60 requests a minute per key", async () => {
+    for (let i = 0; i < 60; i++) {
+      const res = await app.request("/v1/search?q=invoice", { headers: { "x-api-key": "k1" } });
+      expect(res.status).toBe(200);
+    }
+  });
+
+  it("returns 429 with Retry-After past the limit", async () => {
+    const res = await app.request("/v1/search?q=invoice", { headers: { "x-api-key": "k1" } });
+    expect(res.status).toBe(429);
+    expect(Number(res.headers.get("retry-after"))).toBeGreaterThan(0);
+  });
+
+  it("resets when the window ends", async () => {
+    vi.advanceTimersByTime(60_000);
+    const res = await app.request("/v1/search?q=invoice", { headers: { "x-api-key": "k1" } });
+    expect(res.status).toBe(200);
+  });
+});`;

const VITEST = ` RUN  v3.2.4 /Users/sam/Code/ledger-api

 ✓ test/rate-limit.test.ts (3 tests) 412ms
   ✓ rate limit > allows 60 requests a minute per key 301ms
   ✓ rate limit > returns 429 with Retry-After past the limit 6ms
   ✓ rate limit > resets when the window ends 4ms
 ✓ test/search.test.ts (8 tests) 188ms

 Test Files  2 passed (2)
      Tests  11 passed (11)
   Start at  09:10:41
   Duration  1.94s`;

type Entry = [ItemBody, ItemStatus?, string?];
const turn1: Entry[] = [
  [
    {
      kind: "user",
      text: recordedCodex.request ?? "",
      attachments: [],
      handoff: null,
    },
  ],
  [
    {
      kind: "reasoning",
      summary:
        "The search route lives in src/routes/search.ts and the app wires middleware in src/app.ts. There is no rate limiting yet, so a small in-memory bucket per API key fits; the service runs as one process on Fly.",
    },
  ],
  [
    {
      kind: "command",
      command: 'rg -n "searchRoute|use\\(" src',
      cwd: FOLDER,
      output_tail:
        'src/app.ts:9:app.use("*", logger());\nsrc/app.ts:14:app.route("/", searchRoute);\nsrc/routes/search.ts:6:export const searchRoute = new Hono();',
      exit_code: 0,
      duration_ms: 64,
    },
  ],
  [
    {
      kind: "tool",
      server: null,
      name: "Read",
      input: '{"path":"src/routes/search.ts"}',
      result: "14 lines",
      error: false,
    },
  ],
  [
    {
      kind: "tool",
      server: null,
      name: "Read",
      input: '{"path":"test/search.test.ts"}',
      result: "62 lines",
      error: false,
    },
  ],
  [
    {
      kind: "plan",
      entries: [
        { text: "Add a per-key rate limit middleware", status: "completed" },
        { text: "Use it on GET /v1/search", status: "completed" },
        { text: "Cover the limit, the 429 and the reset with tests", status: "completed" },
        { text: "Run the whole suite", status: "in_progress" },
      ],
    },
  ],
  [
    {
      kind: "file_change",
      files: [
        {
          path: "src/middleware/rate-limit.ts",
          kind: { kind: "add" },
          diff: RATE_LIMIT,
          added: 31,
          removed: 0,
        },
      ],
    },
  ],
  [
    {
      kind: "file_change",
      files: [
        {
          path: "src/routes/search.ts",
          kind: { kind: "update" },
          diff: SEARCH,
          added: 2,
          removed: 1,
        },
      ],
    },
  ],
  [
    {
      kind: "file_change",
      files: [
        {
          path: "test/rate-limit.test.ts",
          kind: { kind: "add" },
          diff: TEST,
          added: 24,
          removed: 0,
        },
      ],
    },
  ],
  [
    {
      kind: "command",
      command: "pnpm vitest run test/rate-limit.test.ts test/search.test.ts",
      cwd: FOLDER,
      output_tail: VITEST,
      exit_code: 0,
      duration_ms: 1940,
    },
  ],
  [
    {
      kind: "agent",
      markdown: `Rate limiting is on for \`GET /v1/search\`: **60 requests a minute per API key**, counted in memory.

- Past the limit the endpoint answers \`429\` with \`Retry-After\` in seconds.
- Every response carries \`X-RateLimit-Limit\` and \`X-RateLimit-Remaining\`.
- Requests without a key share one \`anonymous\` bucket.

\`\`\`ts
searchRoute.use("/v1/search", rateLimit());
\`\`\`

The counters live in one process. If the API ever runs on more than one machine, move the buckets to Redis.`,
    },
  ],
];

const turn2: Entry[] = [
  [
    {
      kind: "user",
      text: "Also exempt our internal dashboard key, it polls every second.",
      attachments: [],
      handoff: null,
    },
  ],
  [
    {
      kind: "reasoning",
      summary:
        "The dashboard key is read from INTERNAL_API_KEY in src/env.ts. Skip the bucket for it before counting.",
    },
  ],
  [
    {
      kind: "file_change",
      files: [
        {
          path: "src/middleware/rate-limit.ts",
          kind: { kind: "update" },
          diff: `@@ -11,6 +11,8 @@ export function rateLimit(limit = LIMIT, windowMs = WINDOW_MS): MiddlewareHandler {
   return async (c, next) => {
     const key = c.req.header("x-api-key") ?? "anonymous";
+    // The internal dashboard polls every second.
+    if (key === env.INTERNAL_API_KEY) return next();
     const now = Date.now();
     let bucket = buckets.get(key);`,
          added: 2,
          removed: 0,
        },
      ],
    },
  ],
  [
    {
      kind: "command",
      command: "pnpm vitest run",
      cwd: FOLDER,
      output_tail: " RUN  v3.2.4 /Users/sam/Code/ledger-api\n",
      exit_code: null,
      duration_ms: null,
    },
    "running",
  ],
];

function items(entries: Entry[], turn: string, from: number): AgentItemV1[] {
  return entries.map(([body, status], index) => ({
    id: `${turn}-item-${index}`,
    seq: String(from + index),
    turn,
    rev: 1,
    status: status ?? "done",
    body,
  }));
}

export const recordedItems: AgentItemV1[] = [
  ...items(turn1, "turn-1", 1),
  ...items(turn2, "turn-2", 100),
];

export const recordedNeed: AgentNeedV1 = {
  session: recordedCodex.session,
  task: recordedCodex.task,
  request: "request-migrate",
  kind: {
    kind: "command",
    command: "pnpm db:migrate --env staging",
    cwd: FOLDER,
    reason: "Apply the new api_keys.exempt column on staging before the integration tests.",
  },
  summary: "Run the staging migration",
  options: [
    { native: "decline", label: "Don't allow", kind: "deny" },
    { native: "acceptForSession", label: "Allow for this session", kind: "allow_session" },
    { native: "accept", label: "Allow once", kind: "allow_once" },
  ],
  created_at: at(11),
};

export const recordedReview: AgentItemV1[] = items(
  [
    [
      {
        kind: "user",
        text: "Review the work. End with PASS on its own line when ready.",
        attachments: [],
        handoff: { session: recordedCodex.session, source: { kind: "turn", turn: "turn-1" } },
      },
    ],
    [
      {
        kind: "command",
        command: "git diff --stat",
        cwd: FOLDER,
        output_tail:
          " src/middleware/rate-limit.ts | 31 +++++++\n src/routes/search.ts         |  3 +-\n test/rate-limit.test.ts      | 24 +++++\n 3 files changed, 57 insertions(+), 1 deletion(-)",
        exit_code: 0,
        duration_ms: 40,
      },
    ],
    [
      {
        kind: "agent",
        markdown: `Looks good overall. Two notes:

1. **Window reset.** \`resetAt\` is set on the first request, so a burst at 0:59 and another at 1:01 lets 120 through in two seconds. A sliding window or a token bucket would smooth this.
2. **Memory.** \`buckets\` never shrinks. Drop expired buckets on read, or sweep them every few minutes.

Neither blocks the change.

PASS`,
      },
    ],
  ],
  "review-1",
  1,
);
