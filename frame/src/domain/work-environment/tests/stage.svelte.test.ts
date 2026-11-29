import { afterEach, expect, test, vi } from "vitest";
import { bindStage, stage } from "../stage.svelte";
import { WorkEnvironmentSession } from "../environment.svelte";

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

test("restores native focus and preserves both camera and focus through later canvas writes", () => {
  const env = new WorkEnvironmentSession("profile", "space", "desk");
  env.snapshot = {
    version: 1,
    id: "desk",
    profile: "profile",
    space: "space",
    title: "Desk",
    lifecycle: "active",
    revision: "2",
    areas: [{ id: "a", title: "A" }],
    elements: [{ id: "e", area: null, reference: { kind: "search", search: "saved" } }],
    view: {
      revision: "3",
      x: 0,
      y: 0,
      zoom_milli: 1000,
      placements: [],
      focus: { kind: "area", area: "a" },
    },
  };
  bindStage(env);
  try {
    expect(stage.focus).toEqual({ kind: "task", area: "a" });
    stage.focusTask("missing");
    expect(env.viewDraft).toBeNull();
    env.checkpoint({ ...env.snapshot.view, x: 81 });
    stage.focusSearch("saved");
    expect(env.viewDraft).toMatchObject({
      expected: "3",
      view: { focus: { kind: "element", element: "e" }, x: 81 },
    });
    env.checkpoint({ ...env.snapshot.view, x: 95 });
    expect(stage.focus).toEqual({ kind: "search", element: "e" });
    expect(env.viewDraft?.view.x).toBe(95);
    stage.showToday();
    expect(env.viewDraft?.view.focus).toBeUndefined();
    expect(stage.focus).toBeNull();
  } finally {
    bindStage(null);
    env.retire();
  }
});

test("delivers the pending onboarding request once and routes later requests to the live listener", () => {
  const first = vi.fn();
  const next = vi.fn();
  stage.requestAgentStart("claude_code");
  const off = stage.onagentstart(first);
  expect(first.mock.calls).toEqual([["claude_code"]]);
  off();
  const stop = stage.onagentstart(next);
  expect(next).not.toHaveBeenCalled();
  stage.requestAgentStart("gemini");
  expect(next.mock.calls).toEqual([["gemini"]]);
  stop();
});

test("a newly focused title enters edit once and only in its own task", () => {
  stage.focusTask("created", true);
  expect(stage.takeTitleEdit("another")).toBe(false);
  expect(stage.takeTitleEdit("created")).toBe(true);
  expect(stage.takeTitleEdit("created")).toBe(false);
  stage.focusTask("other", true);
  stage.showToday();
  expect(stage.takeTitleEdit("other")).toBe(false);
});

test("a menu start opens the provider chooser once when the stage mounts", () => {
  stage.requestAgentStart();
  const listener = vi.fn();
  const off = stage.onagentstart(listener);
  off();
  stage.onagentstart(listener)();
  expect(listener.mock.calls).toEqual([["choose"]]);
});
