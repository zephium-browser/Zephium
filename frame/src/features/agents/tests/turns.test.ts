import { expect, test } from "vitest";
import type { AgentItemV1, FileDiff, ItemBody } from "$shared/ipc/bindings";
import {
  duration,
  extension,
  fileFolder,
  fileName,
  parseDiff,
  toolSubject,
  transcriptRows,
  turnFiles,
  workCounts,
} from "../lib/turns";
import { reviewerFor, whenSaid, workSummary } from "../lib/words";

const file = (
  path: string,
  added: number,
  diff = "",
  kind: FileDiff["kind"] = { kind: "update" },
) => ({ path, kind, diff, added, removed: 0 }) satisfies FileDiff;

function items(...bodies: [string, ItemBody, AgentItemV1["status"]?][]) {
  const all = bodies.map(([turn, body, status], index): AgentItemV1 => ({
    id: `i${index}`,
    seq: String(index),
    turn,
    rev: 1,
    status: status ?? "done",
    body,
  }));
  const byId = new Map(all.map((item) => [item.id, item]));
  return { ids: all.map((item) => item.id), item: (id: string) => byId.get(id), all };
}

const user: ItemBody = { kind: "user", text: "Go", attachments: [], handoff: null };
const agent = { kind: "agent", markdown: "Done" } as const;
const command = (exit: number | null) =>
  ({
    kind: "command",
    command: "pnpm test",
    cwd: "/w",
    output_tail: "",
    exit_code: exit,
    duration_ms: 10,
  }) as const;
const change = (...files: FileDiff[]) => ({ kind: "file_change", files }) as const;

test("work between messages folds into one row and a turn that changed files ends with its changes", () => {
  const { ids, item } = items(
    ["t1", user],
    ["t1", { kind: "reasoning", summary: "Look" }],
    ["t1", command(0)],
    ["t1", change(file("a.ts", 2))],
    ["t1", agent],
    ["t2", user],
    ["t2", command(1)],
  );
  expect(transcriptRows(ids, item)).toEqual([
    { kind: "item", key: "i0", id: "i0" },
    { kind: "work", key: "work:i1", ids: ["i1", "i2", "i3"], turn: "t1" },
    { kind: "item", key: "i4", id: "i4" },
    { kind: "changes", key: "changes:t1", turn: "t1" },
    { kind: "item", key: "i5", id: "i5" },
    { kind: "work", key: "work:i6", ids: ["i6"], turn: "t2" },
  ]);
});

test("the open turn holds its changes back, a turn diff alone counts, and missing items drop out", () => {
  const { ids, item } = items(["t1", user], ["t1", change(file("a.ts", 1))], ["t2", agent]);
  expect(transcriptRows(ids, item, new Map(), "t1").map((row) => row.kind)).toEqual([
    "item",
    "work",
    "item",
  ]);
  expect(transcriptRows(["ghost", ...ids], item, new Map([["t2", "diff"]])).at(-1)).toEqual({
    kind: "changes",
    key: "changes:t2",
    turn: "t2",
  });
  const empty = items(["t1", change()]);
  expect(transcriptRows(empty.ids, empty.item).map((row) => row.kind)).toEqual(["work"]);
  const errored = items(["t1", { kind: "notice", level: "error", text: "Stopped" }]);
  expect(transcriptRows(errored.ids, errored.item)[0]?.kind).toBe("item");
});

test("a turn's files merge by path, keep a new file new and sum their lines", () => {
  const { ids, item } = items(
    ["t1", change(file("a.ts", 3, "+a", { kind: "add" }), file("b.ts", 1, "+b"))],
    ["t1", change(file("a.ts", 2, "+c"))],
    ["t2", change(file("a.ts", 9))],
  );
  expect(turnFiles(ids, item, "t1")).toEqual([
    { path: "a.ts", kind: { kind: "add" }, diff: "+a\n+c", added: 5, removed: 0 },
    file("b.ts", 1, "+b"),
  ]);
  expect(turnFiles(ids, item, "none")).toEqual([]);
});

test("work counts and their sentence", () => {
  const { all } = items(
    ["t", command(0)],
    ["t", command(2)],
    ["t", { kind: "tool", server: null, name: "Read", input: "{}", result: "", error: false }],
    [
      "t",
      { kind: "tool", server: "x", name: "deploy", input: "", result: "", error: true },
      "failed",
    ],
    ["t", { kind: "search", query: "hono" }],
    ["t", change(file("a.ts", 1), file("b.ts", 1))],
    ["t", change(file("a.ts", 1))],
  );
  const counts = workCounts(all);
  expect(counts).toEqual({ commands: 3, reads: 1, edits: 2, searches: 1, failed: 2 });
  expect(workSummary(counts)).toBe(
    "Ran 3 commands, read a file, edited 2 files, searched the web · 2 failed",
  );
  expect(workSummary(workCounts([]))).toBe("Thought it through");
});

test("a unified diff becomes numbered lines without file headers", () => {
  const diff = [
    "diff --git a/x b/x",
    "index 1..2",
    "--- a/x",
    "+++ b/x",
    "@@ -10,3 +10,4 @@ export function x()",
    " keep",
    "-old",
    "+new",
    "+more",
    "\\ No newline at end of file",
    "",
  ].join("\n");
  expect(parseDiff(diff).lines).toEqual([
    { kind: "hunk", text: "export function x()", old: null, new: null },
    { kind: "context", text: "keep", old: 10, new: 10 },
    { kind: "remove", text: "old", old: 11, new: null },
    { kind: "add", text: "new", old: null, new: 11 },
    { kind: "add", text: "more", old: null, new: 12 },
  ]);
  expect(parseDiff(diff, 2)).toMatchObject({ more: 3 });
  expect(parseDiff("").lines).toEqual([]);
  expect(parseDiff("@@ broken @@\nplain").lines).toEqual([
    { kind: "context", text: "@ broken @@", old: 1, new: 1 },
    { kind: "context", text: "lain", old: 2, new: 2 },
  ]);
});

test("tool subjects, paths and durations read the way a person says them", () => {
  expect(toolSubject('{"file_path":"src/a.ts","limit":3}')).toBe("src/a.ts");
  expect(toolSubject('{"broken"')).toBe('{"broken"');
  expect(toolSubject("ls -la\nsecond")).toBe("ls -la");
  expect(toolSubject("x".repeat(400))).toHaveLength(160);
  expect([fileName("src/a/b.ts"), fileFolder("src/a/b.ts"), extension("src/a/b.TS")]).toEqual([
    "b.ts",
    "src/a/",
    "ts",
  ]);
  expect([fileName("README"), fileFolder("/x"), extension(".env"), extension("Makefile")]).toEqual([
    "README",
    "",
    ".env",
    "makefile",
  ]);
  expect([duration(null), duration(-1), duration(Number.NaN), duration(0.2)]).toEqual([
    "",
    "",
    "",
    "1 ms",
  ]);
  expect([duration(2_340), duration(42_000), duration(125_000)]).toEqual([
    "2.3 s",
    "42 s",
    "2 min 5 s",
  ]);
});

test("the counterpart reviewer and relative times", () => {
  expect(reviewerFor({ kind: "codex", label: "Codex", acp_agent: null })?.agent).toBe(
    "claude_code",
  );
  expect(reviewerFor({ kind: "claude", label: "Claude Code", acp_agent: null })?.agent).toBe(
    "codex",
  );
  expect(reviewerFor({ kind: "acp", label: "Gemini", acp_agent: "gemini" })).toBeNull();
  const now = Date.parse("2026-12-04T12:00:00Z");
  expect(whenSaid("not a date", now)).toBe("");
  expect(whenSaid("2026-12-04T11:18:00Z", now)).toMatch(/42/u);
  expect(whenSaid("2026-12-03T10:00:00Z", now)).not.toBe("");
});
