import { afterEach, expect, test, vi } from "vitest";
import { stage } from "../stage.svelte";

afterEach(() => stage.showToday());

test("only leaving a focused task emits its fold, once per subscriber", () => {
  const fold = vi.fn();
  const other = vi.fn();
  const off = stage.onfold(fold);
  const stop = stage.onfold(other);
  try {
    expect(stage.focus).toBeNull();
    stage.focusTask("a");
    const first = stage.focus;
    stage.focusTask("a");
    stage.focusTask(" ");
    stage.focusSearch("");
    expect(stage.focus).toBe(first);
    expect(fold).not.toHaveBeenCalled();
    stage.focusTask("b");
    expect(stage.focus).toEqual({ kind: "task", area: "b" });
    off();
    stage.focusSearch("element");
    const search = stage.focus;
    expect(search).toEqual({ kind: "search", element: "element" });
    stage.focusSearch("element");
    expect(stage.focus).toBe(search);
    stage.showToday();
    stage.focusSearch("other");
    stage.focusTask("c");
    stage.showToday();
    stage.showToday();
    expect(stage.focus).toBeNull();
    expect(fold.mock.calls).toEqual([["a"]]);
    expect(other.mock.calls).toEqual([["a"], ["b"], ["c"]]);
  } finally {
    off();
    stop();
  }
});
