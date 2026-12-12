import { describe, expect, test } from "vitest";
import type { WorkRuntimeProjection } from "$shared/ipc/bindings";
import {
  agentOf,
  changeCounts,
  computerRows,
  computerView,
  errorLine,
  firstFailure,
  testsIn,
} from "../lib/parts/computer";
import { connectionRows, connectionView, toolWords } from "../lib/parts/connection";
import { fixScene } from "./parts-look";

const projection = (stage: "done" | "working" | "handoff") =>
  [...fixScene(stage).objectives.values()][0]!;
const ids = (stage: "done" | "working" | "handoff", part: string) =>
  (projection(stage).executions[0]!.steps ?? [])
    .filter((step) => step.part === part)
    .map((step) => step.id);

describe("a computer part's view", () => {
  test("changes, commands, tests and what it read", () => {
    const view = computerView(projection("done"), ids("done", "code"));
    expect(view.folder).toBe("zephium");
    expect(view.files.map((f) => [f.name, f.folder, f.added, f.removed, f.state])).toEqual([
      ["duration.rs", "…/src/work", 1, 1, "done"],
      ["tests.rs", "…/src/work", 5, 0, "done"],
    ]);
    expect(view.commands.map((c) => [c.state, c.tests, c.ms])).toEqual([
      ["failed", null, 12],
      ["failed", { passed: 42, failed: 1 }, 4830],
      ["passed", { passed: 43, failed: 0 }, 3210],
    ]);
    expect(view.tests).toEqual({ passed: 43, failed: 0 });
    expect([view.reads, view.searches, view.working]).toEqual([2, 2, false]);
    // Every command, and under each what came of it: the first failing test by name.
    expect(view.commands[1]!.failure).not.toBeNull();
    // Looking for a folder that isn't there is a quiet fact, said in the command's own words.
    expect([view.commands[0]!.inspection, view.commands[0]!.said]).toEqual([
      true,
      "ls: crates/zephium-core/src/time: No such file or directory",
    ]);
    expect(computerRows(view)).toBe(9);
  });

  test("a change waiting on the person and a command still running", () => {
    const view = computerView(projection("working"), ids("working", "code"));
    expect(view.files[0]!.state).toBe("waiting");
    const running = view.commands.at(-1)!;
    expect(running.state).toBe("running");
    expect(running.live).toContain("Compiling zephium-store");
    expect(view.working).toBe(true);
  });

  test("a Windows file named two ways is one row", () => {
    const root = "C:\\Users\\ada\\Code\\zephium";
    const windows = "crates\\zephium-core\\src\\work\\duration.rs";
    const posix = "crates/zephium-core/src/work/duration.rs";
    const step = (id: string, kind: object, local: object = {}) => ({
      id,
      turn: 1,
      part: "code",
      status: "succeeded",
      kind,
      local,
    });
    const run = {
      id: "run-two-names",
      spec: {
        nodes: [
          {
            node: "agent",
            parent: null,
            capability: { kind: "agent", grant: { folders: [root] } },
            limits: {},
          },
        ],
      },
      steps: [
        step(
          "two-1",
          { kind: "write_file", path: `${root}\\${windows}`, content: "a", decision: true },
          { proposal: "@@ -1 +1 @@\n-a\n+b\n" },
        ),
        step(
          "two-2",
          { kind: "write_file", path: `${root}/${posix}`, content: "b", decision: true },
          { proposal: "@@ -1 +1 @@\n-a\n+c\n" },
        ),
        step("two-3", { kind: "read_file", path: `${root}\\src\\a.rs` }),
        step("two-4", { kind: "read_file", path: `\\\\?\\${root}/src/a.rs` }),
      ],
    };
    const view = computerView(
      { executions: [run] } as unknown as Parameters<typeof computerView>[0],
      ["two-1", "two-2", "two-3", "two-4"],
    );
    expect(view.files.map((file) => [file.name, file.added, file.removed, file.state])).toEqual([
      ["duration.rs", 2, 2, "done"],
    ]);
    expect(view.reads).toBe(1);
  });

  test("a hand-off names its agent and what it is editing", () => {
    const view = computerView(projection("handoff"), ids("handoff", "code"));
    const handoff = view.commands.at(-1)!;
    expect(handoff.agent).toBe("codex");
    expect(handoff.live).toBe("✎ duration.rs");
    expect(agentOf("claude -p --output-format stream-json -- 'x'")).toBe("claude");
    expect(agentOf("cargo test")).toBeNull();
  });

  test("a Windows path keeps its folder", () => {
    const root = "C:\\Users\\ada\\Code\\zephium";
    const run = {
      id: "run-windows",
      spec: { nodes: [{ capability: { kind: "agent", grant: { folders: [root] } } }] },
      steps: [
        {
          id: "win-1",
          turn: 1,
          part: "code",
          status: "succeeded",
          kind: {
            kind: "write_file",
            path: `${root}\\crates\\zephium-core\\src\\work\\duration.rs`,
            content: "fn main() {}\n",
            decision: true,
          },
          local: { proposal: "@@ -1,1 +1,2 @@\n-a\n+b\n+c\n" },
        },
      ],
    };
    const read = () =>
      computerView({ executions: [run] } as unknown as WorkRuntimeProjection, ["win-1"]);
    const view = read();
    run.steps[0]!.kind.path = "\\\\?\\c:\\users\\ada\\code\\zephium\\a.rs";
    expect(read().files[0]?.folder).toBe("");
    run.spec.nodes[0]!.capability.grant.folders = ["/Users/ada"];
    run.steps[0]!.kind.path = "/Users/ada/a\\b/file.rs";
    expect(read().files[0]?.folder).toBe("a\\b");
    expect(view.files.map((file) => [file.name, file.folder])).toEqual([
      ["duration.rs", "…/src/work"],
    ]);
  });

  test("a hand-off through a Windows pipeline is still its agent", () => {
    expect(agentOf("'Fix the bug' | codex.exe exec --json --sandbox workspace-write -")).toBe(
      "codex",
    );
    expect(agentOf("'Fix the bug' | claude.cmd -p --output-format stream-json")).toBe("claude");
    // A task's own words can hold a pipe; the direct command still comes first.
    expect(agentOf("codex exec --json -- 'compare a | b'")).toBe("codex");
    expect(agentOf("echo hi | grep codex")).toBeNull();
  });

  test("diff counts and test summaries", () => {
    expect(changeCounts("@@ -1,2 +1,3 @@\n a\n-b\n+c\n+d\n")).toEqual([2, 1]);
    expect(testsIn("=== 2 failed, 10 passed in 1.2s ===")).toEqual({ passed: 10, failed: 2 });
    // A collection error alone still names a failing test run.
    expect(testsIn("=== 1 error in 0.34s ===")).toEqual({ passed: 0, failed: 1 });
    expect(testsIn("Tests:       1 failed, 7 passed, 8 total")).toEqual({ passed: 7, failed: 1 });
    expect(testsIn("Tests:       1 todo, 5 passed, 6 total")).toEqual({ passed: 5, failed: 0 });
    expect(testsIn("      Tests  40 passed (40)")).toEqual({ passed: 40, failed: 0 });
    expect(testsIn("Tests: 2 skipped, 2 total")).toEqual({ passed: 0, failed: 0 });
    expect(testsIn("Tests: 1 passed, 1 total\nTests: 3 failed, 3 total")).toEqual({
      passed: 1,
      failed: 3,
    });
    // A workspace run prints one summary per project: every summary counts,
    // as the helper sums them in Rust.
    expect(testsIn("      Tests  2 failed | 40 passed (42)\n\n      Tests  3 passed (3)")).toEqual({
      passed: 43,
      failed: 2,
    });
    expect(testsIn("--- PASS: TestA\n--- FAIL: TestB")).toEqual({ passed: 1, failed: 1 });
    expect(testsIn("Ran 2 tests in 0.001s\n\nFAILED (failures=1)\n")).toEqual({
      passed: 1,
      failed: 1,
    });
    expect(testsIn("Ran 3 tests in 0.002s\n\nOK\n")).toEqual({ passed: 3, failed: 0 });
    expect(testsIn("Ran 3 tests in 0.002s\n\nOK (skipped=1, expected failures=1)\n")).toEqual({
      passed: 1,
      failed: 0,
    });
    expect(testsIn("Ran 1 test in 0.1s\n\nFAILED (failures=2)\n")).toBeNull();
    expect(testsIn("Ran 2 tests in 0.1s\n\nOK (failures=1)\n")).toBeNull();
    expect(testsIn("Ran 1 test in 0.1s\n\nFAILED (unknown=1)\n")).toBeNull();
    expect(testsIn("Ran 0 tests in 0.1s\nFAILED (errors=1)\n")).toEqual({ passed: 0, failed: 1 });
    expect(testsIn("Compiling")).toBeNull();
  });

  test("a failed run names its first failing test; a failed command says its error", () => {
    expect(firstFailure("running 3 tests\ntest a::b ... ok\ntest lex::unicode ... FAILED\n")).toBe(
      "lex::unicode",
    );
    expect(firstFailure("---- parser::tests::nested stdout ----\nthread panicked")).toBe(
      "parser::tests::nested",
    );
    expect(firstFailure("FAILED tests/test_api.py::test_login - AssertionError")).toBe(
      "tests/test_api.py::test_login",
    );
    expect(firstFailure("  × lexer > handles unicode 4ms")).toBe("lexer > handles unicode 4ms");
    expect(firstFailure("--- FAIL: TestParse (0.00s)")).toBe("TestParse");
    expect(firstFailure("  ● add › adds one\n\n    expect(received).toBe(expected)")).toBe(
      "add › adds one",
    );
    expect(firstFailure("  ● Test suite failed to run\n")).toBeNull();
    expect(firstFailure("  ● Console\n\n  ● the actual test")).toBe("the actual test");
    expect(firstFailure("ERROR tests/test_api.py - ImportError")).toBe("tests/test_api.py");
    expect(firstFailure("all good")).toBeNull();
    expect(
      errorLine("fatal: not a git repository (or any of the parent directories): .git\n"),
    ).toBe("not a git repository (or any of the parent directories): .git");
    expect(errorLine("warming up\nerror[E0425]: cannot find value `x`\n")).toBe(
      "error[E0425]: cannot find value `x`",
    );
    // Python names its failures too: unittest's section lines and pytest's
    // ERROR line for a collection error.
    expect(firstFailure("FAIL: test_b (test_p.T)")).toBe("test_b");
    expect(firstFailure("ERROR: test_c (test_p.T)")).toBe("test_c");
    expect(firstFailure("ERROR tests/test_api.py::test_login - ImportError")).toBe(
      "tests/test_api.py::test_login",
    );
  });
});

describe("a connection part's view", () => {
  test("its calls as rows, and a write held for the person", () => {
    const done = connectionView(projection("done"), ids("done", "github"), { title: "GitHub" });
    expect(done.service).toBe("github");
    expect(done.calls.map((c) => [c.text, c.state])).toEqual([
      ["Read issue #10000", "done"],
      ["Listed 4 pull requests", "done"],
      ["Read checks on #14543", "done"],
    ]);
    expect(done.calls[0]!.detail).toContain("--allow-forking");
    expect(connectionRows(done)).toBe(3);
    const working = connectionView(projection("working"), ids("working", "github"), {
      title: "GitHub",
    });
    expect(working.calls.at(-1)).toMatchObject({
      text: "Comment on #10000 as ada",
      state: "waiting",
    });
  });

  test("a call arrives as its own step, its row in the note", () => {
    const scene = projection("done");
    const run = scene.executions[0]!;
    const steps = (run.steps ?? []).map((step) =>
      step.part === "github" && step.kind.kind === "read"
        ? {
            ...step,
            kind: {
              kind: "call" as const,
              call: { service: "github", tool: "github_issue", verb: "issue", url: step.kind.url },
            },
          }
        : step,
    );
    const called = { ...scene, executions: [{ ...run, steps }] };
    const view = connectionView(called, ids("done", "github"), { title: "GitHub" });
    expect(view.calls.map((c) => [c.text, c.state])).toEqual([
      ["Read issue #10000", "done"],
      ["Listed 4 pull requests", "done"],
      ["Read checks on #14543", "done"],
    ]);
  });

  test("a tool with no words of its own is named in a person's words", () => {
    expect(toolWords("ticktick__list_projects", false)).toBe("Listed projects");
    expect(toolWords("ticktick__list_projects", true)).toBe("Listing projects");
    expect(toolWords("get_project_with_undone_tasks", false)).toBe(
      "Read project with undone tasks",
    );
    expect(toolWords("notion__search", true)).toBe("Searching");
    expect(toolWords("summarizeThread", false)).toBe("Summarize thread");
  });
});
