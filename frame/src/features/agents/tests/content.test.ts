import { expect, test } from "vitest";
import { offsetsOf } from "$shared/lib/virtual-window.svelte";
import { DIFF_LINES, diffLines, outputLines, transcriptWindow } from "../lib/content";
import { RESULT_MIME, resultDrop, textHandoff, writeResult } from "../lib/handoff";
import { selectChoice } from "../lib/request";

test("initial diffs and command output respect their line budgets", () => {
  const diff = Array.from({ length: 2100 }, (_, index) => `+${index}`).join("\n");
  const initial = diffLines(diff, false);
  expect(initial.lines).toHaveLength(DIFF_LINES);
  expect(initial.truncated).toBe(true);
  expect(diffLines(diff, true).lines).toHaveLength(2100);

  const output = Array.from({ length: 14 }, (_, index) => String(index + 1)).join("\n");
  const { first, rest } = outputLines(output);
  expect(first.split("\n")).toHaveLength(12);
  expect(rest).toBe("13\n14");
});

test("drag payloads contain only IDs and reject malformed, ambiguous and oversized data", () => {
  const values = new Map<string, string>();
  const data = {
    getData: (type: string) => values.get(type) ?? "",
    setData: (type: string, text: string) => {
      values.set(type, text);
    },
    effectAllowed: "none" as DataTransfer["effectAllowed"],
  };
  const ref = { session: "session-one", source: { kind: "item", item: "item-one" } } as const;
  writeResult(data, ref);
  expect([...values]).toEqual([[RESULT_MIME, '{"session":"session-one","item":"item-one"}']]);
  expect(resultDrop(data)).toEqual(ref);
  for (const malformed of [
    "null",
    "{",
    "[]",
    '{"session":"a","item":"b","turn":"c"}',
    '{"session":"a","item":"b.b/b"}',
    '{"session":"a","item":1}',
    JSON.stringify({ session: "s".repeat(1024), item: "b" }),
  ]) {
    values.set(RESULT_MIME, malformed);
    expect(resultDrop(data)).toBeNull();
  }
  expect(textHandoff("  Draft  ")).toEqual({ kind: "text", text: "Draft" });
  expect(textHandoff("💬".repeat(4097))).toBeNull();
  expect(textHandoff(" \n ")).toBeNull();
});

test("questions retain provider labels and respect single and multiple selection", () => {
  const question = {
    id: "one",
    text: "Platform",
    multiple: true,
    options: [
      { label: "macOS", description: null },
      { label: "Windows", description: "Device" },
    ],
  };
  expect(selectChoice(question, ["macOS"], "Windows")).toEqual(["macOS", "Windows"]);
  expect(selectChoice(question, ["macOS", "Windows"], "macOS")).toEqual(["Windows"]);
  expect(selectChoice({ ...question, multiple: false }, ["macOS"], "Windows")).toEqual(["Windows"]);
  expect(selectChoice(question, ["macOS"], "Linux")).toEqual(["macOS"]);
});

test("windows a 2,000-row transcript at both ends and in the middle", () => {
  const offsets = offsetsOf(Array.from({ length: 2000 }, () => 56));
  const pinned = transcriptWindow(offsets, 0, 1080, true);
  const middle = transcriptWindow(offsets, 56000, 1080, false);
  const top = transcriptWindow(offsets, 0, 1080, false);
  expect(pinned.last).toBe(2000);
  expect(pinned.last - pinned.first).toBe(36);
  expect(middle.last - middle.first).toBe(52);
  expect(top.first).toBe(0);
  expect(top.last).toBe(36);
  const large = transcriptWindow(offsets, 0, 2160, true);
  expect(large.last - large.first).toBeLessThanOrEqual(60);
  const compact = transcriptWindow(
    offsetsOf(Array.from({ length: 2000 }, () => 16)),
    0,
    1080,
    true,
  );
  expect(compact.last - compact.first).toBe(60);
});
