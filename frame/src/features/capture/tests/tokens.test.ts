import { expect, test } from "vitest";
import type { CaptureSpan, SpanKind } from "$shared/ipc/bindings";
import { isTaskCommand, taskCommand } from "..";
import {
  cleanSpans,
  homeWords,
  literal,
  localDay,
  pick,
  readingParts,
  segments,
  sourceOf,
  tokenBefore,
  type CaptureReading,
  type ReadingWords,
} from "../lib/tokens";
import { itemsFrom, listItems, makeTasksIntent } from "../lib/make-tasks";

const span = (start: number, end: number, kind: SpanKind = "date"): CaptureSpan => ({
  start_utf16: start,
  end_utf16: end,
  kind,
});

const reading = (patch: Partial<CaptureReading> = {}): CaptureReading => ({
  title: "Reply to the sponsor",
  notes: "",
  area: null,
  project: null,
  owner: "you",
  agent: null,
  priority: "none",
  date: null,
  time: null,
  repeat: null,
  spans: [],
  ambiguities: [],
  ...patch,
});

const words: ReadingWords = {
  inbox: "Inbox",
  today: "Today",
  tomorrow: "Tomorrow",
  priority: { urgent: "Urgent", high: "High", medium: "Medium", low: "Low" },
  you: "You",
  both: (agent) => `You and ${agent}`,
  chooseAgent: "Choose an agent",
  agent: (name) => name.toUpperCase(),
  repeat: (repeat) => `every ${repeat.unit}`,
  date: (iso) => `on ${iso}`,
};

test("the line is cut where Rust read tokens, and only there", () => {
  const text = "Call Ana tomorrow #home";
  expect(segments(text, [span(9, 17), span(18, 23, "area")])).toEqual([
    { text: "Call Ana ", kind: null, start: 0, end: 9 },
    { text: "tomorrow", kind: "date", start: 9, end: 17 },
    { text: " ", kind: null, start: 17, end: 18 },
    { text: "#home", kind: "area", start: 18, end: 23 },
  ]);
  expect(segments("", [])).toEqual([]);
  expect(segments("plain", [])).toEqual([{ text: "plain", kind: null, start: 0, end: 5 }]);
});

test("a malformed or stale reading draws nothing wrong", () => {
  const text = "Call Ana";
  // Past the end, empty, backwards, overlapping and fractional spans are all dropped.
  expect(
    cleanSpans(text, [span(5, 20), span(3, 3), span(4, 2), span(0, 4), span(2, 6), span(1.5, 3)]),
  ).toEqual([span(0, 4)]);
  // Out of order is put in order.
  expect(cleanSpans("a b c", [span(4, 5), span(0, 1)])).toEqual([span(0, 1), span(4, 5)]);
  // Spans are UTF-16 code units, which is what the field counts.
  const emoji = "🎉 party friday";
  expect(segments(emoji, [span(9, 15)]).at(-1)).toEqual({
    text: "friday",
    kind: "date",
    start: 9,
    end: 15,
  });
});

test("Backspace after a token quotes it so it stays words", () => {
  const text = "Meet tomorrow";
  const spans = [span(5, 13)];
  expect(tokenBefore(text, spans, 13)).toEqual(spans[0]);
  expect(tokenBefore(text, spans, 12)).toBeNull();
  expect(literal(text, spans[0]!)).toEqual({ text: 'Meet "tomorrow"', caret: 15 });
  // A token in the middle keeps what follows it.
  expect(literal("Ship !high now", span(5, 10, "priority"))).toEqual({
    text: 'Ship "!high" now',
    caret: 12,
  });
});

test("picking a place rewrites the token to a name only it matches", () => {
  const text = "Plan #wo trip";
  const ambiguous = span(5, 8, "area");
  expect(pick(text, ambiguous, { kind: "area", id: "a", label: "Work" })).toEqual({
    text: "Plan #Work trip",
    caret: 10,
  });
  expect(pick(text, ambiguous, { kind: "area", id: "a", label: "Work trips" }).text).toBe(
    'Plan #"Work trips" trip',
  );
  expect(
    pick(text, ambiguous, { kind: "project", id: "p", area: "a", label: "Q1 plan" }, "Work").text,
  ).toBe('Plan #Work/"Q1 plan" trip');
  // Quotes and slashes in a name cannot break the token.
  expect(pick(text, ambiguous, { kind: "area", id: "a", label: 'A/"B"' }).text).toBe(
    'Plan #"A B" trip',
  );
});

test("the reading says where, when, how often, how urgent and whose", () => {
  const today = "2026-11-29";
  expect(readingParts(reading(), "Reply", today, words)).toEqual(["Inbox"]);
  const typed = "Reply to the sponsor tomorrow 9 #you-tube !high @codex";
  expect(
    readingParts(
      reading({
        area: "space",
        date: "2026-11-30",
        time: "09:00",
        priority: "high",
        agent: { selected: { provider: "codex", acp_agent: null, model: null, folder: null } },
        owner: "agent",
        spans: [span(32, 41, "area")],
      }),
      typed,
      today,
      words,
    ),
  ).toEqual(["you tube", "Tomorrow 09:00", "High", "CODEX"]);
  expect(
    readingParts(
      reading({
        date: today,
        repeat: { every: 1, unit: "week", weekdays: 0, month_day: null, from: "due", until: null },
        agent: "needs_agent",
      }),
      "x",
      today,
      words,
    ),
  ).toEqual(["Inbox", "Today", "every week", "Choose an agent"]);
  expect(
    readingParts(
      reading({
        date: "2027-01-04",
        owner: "both",
        agent: { selected: { provider: "acp", acp_agent: "gemini", model: null, folder: null } },
      }),
      "x",
      today,
      words,
    ),
  ).toEqual(["Inbox", "on 2027-01-04", "You and GEMINI"]);
});

test("a home is named in the words it was typed, project after its area", () => {
  expect(homeWords("a #Life_admin", [span(2, 13, "area")])).toBe("Life admin");
  expect(homeWords('a #work/"Q1 plan"', [span(2, 17, "project")])).toBe("Q1 plan");
  expect(homeWords("a b", [])).toBeNull();
});

test("a page shows as its site and title, never its address", () => {
  const page = (url: string, title: string) => ({
    area: null,
    project: null,
    page: { url, title },
    selection: null,
  });
  expect(sourceOf(page("https://www.example.com/a/b?token=1", " A page "))).toEqual({
    site: "example.com",
    title: "A page",
  });
  expect(
    sourceOf(page("https://github.com/x/y/issues/1", "https://github.com/x/y/issues/1")),
  ).toEqual({ site: "github.com", title: "" });
  expect(sourceOf(page("not a url", "x"))).toBeNull();
  expect(sourceOf(null)).toBeNull();
});

test("today is the local calendar day", () => {
  expect(localDay(new Date(2026, 0, 5, 23, 59))).toBe("2026-01-05");
});

test("the field's task command takes task: or t: and a space", () => {
  expect(isTaskCommand("task: call Ana")).toBe("call Ana");
  expect(isTaskCommand("T:  call")).toBe("call");
  expect(isTaskCommand("task:call")).toBeNull();
  expect(isTaskCommand("taskforce: x")).toBeNull();
  expect(taskCommand.match("t: x")).toBe("x");
  expect(taskCommand.prefix).toBe("task: ");
});

test("made tasks are trimmed, unique, at most twenty, and only those kept", () => {
  const items = itemsFrom([
    " one ",
    "One",
    "",
    "two",
    ...Array.from({ length: 30 }, (_, i) => `n${i}`),
  ]);
  expect(items.map((item) => item.title).slice(0, 3)).toEqual(["one", "two", "n0"]);
  expect(items).toHaveLength(20);
  expect(itemsFrom(["x".repeat(300)])[0]!.title).toHaveLength(200);

  const source = { kind: "agent" as const, task: "t", session: "s" };
  const off = items.map((item) => ({ ...item, on: false }));
  expect(makeTasksIntent(off, { area: null, project: null }, "you", source)).toBeNull();
  const intent = makeTasksIntent(
    [
      { title: "a", on: true },
      { title: "b", on: false },
    ],
    { area: null, project: "ignored" },
    "you",
    source,
    ["t"],
  );
  expect(intent?.kind).toBe("create_tasks");
  if (intent?.kind !== "create_tasks") return;
  expect(intent.drafts).toHaveLength(1);
  expect(intent.drafts[0]!.related).toEqual(["t"]);
  const content = intent.drafts[0]!.content;
  expect(content.kind === "task" && [content.status, content.project, content.origin]).toEqual([
    "inbox",
    null,
    { agent: { session: "s" } },
  ]);
});

test("a result's list is read as Rust reads it for Make these tasks", () => {
  const text = [
    "Done. Next:",
    "- Ship the fix",
    "* [ ] Write the note",
    "1. Ship the fix",
    "2. Tell the team",
    "```",
    "- not a task",
    "```",
    "    - indented code",
    "- [ ]",
  ].join("\n");
  expect(listItems(text)).toEqual(["Ship the fix", "Write the note", "Tell the team"]);
  expect(listItems("No list here.")).toEqual([]);
});
