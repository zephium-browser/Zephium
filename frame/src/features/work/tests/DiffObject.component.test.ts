import "$styles/global.css";
import { expect, test } from "vitest";
import { render } from "vitest-browser-svelte";
import { page } from "vitest/browser";
import Diff from "../components/objects/Diff.svelte";
import type { DiffView } from "../lib/board/types";

const hunk = (newStart: number, count: number): DiffView["hunks"][number] => ({
  oldStart: newStart,
  newStart,
  lines: Array.from({ length: count }, (_, line) => ({ op: "ctx" as const, text: `line ${line}` })),
});
const diff = (hunks: DiffView["hunks"]): DiffView => ({
  id: "diff",
  kind: "diff",
  path: "/tmp/a.rs",
  language: "rust",
  summary: "",
  hunks,
});

test("the show-all button names the diff’s lines, not the folds between its hunks", async () => {
  await page.viewport(1000, 800);
  // A hunk that opens past the file’s first line has a fold above it. The fold
  // is a row of the list, so the first window shows one line less than its
  // height; the button must still name all thirty lines the diff has.
  const screen = await render(Diff, { object: diff([hunk(5, 30)]), actions: {} });
  await expect.element(screen.getByRole("button")).toHaveTextContent("Show all 30 lines");
});
