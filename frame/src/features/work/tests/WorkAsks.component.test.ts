import { expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { WorkSession } from "$domain/work";
import { WorkHumanSession } from "$domain/work-human";
import AskCard from "../components/asks/AskCard.svelte";
import RunAsks from "../components/asks/RunAsks.svelte";
import Remembered from "../components/asks/Remembered.svelte";
import { partAsks, runActions } from "../components/asks/actions";
import { asksOf } from "../components/asks/asks";
import { projection } from "./environment-fixtures";
import * as f from "./ask-fixtures";

const native = vi.hoisted(() => ({
  operation: vi.fn(),
  human: vi.fn(),
  memories: vi.fn(),
  forget: vi.fn(),
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    workOperation: native.operation,
    workHumanContinue: native.human,
    workMemories: native.memories,
    workChangeMemory: native.forget,
  });
});

function sessionWith(...steps: Parameters<typeof f.runWith>[0]) {
  const session = new WorkSession("profile");
  session.selected = "objective";
  const execution = f.runWith(steps);
  session.projection = {
    ...structuredClone(projection),
    executions: [execution],
    owners: [{ execution: execution.id, owner: "owner" }],
  };
  return { session, execution };
}

test("Confirm approves, allows for the run, or declines through ApproveStep on its own step", async () => {
  for (const [button, shape] of [
    ["Send", { approve: true }],
    ["Not now", { approve: false }],
  ] as const) {
    const { session, execution } = sessionWith(f.slackSend);
    const execute = vi.spyOn(session, "execute").mockResolvedValue(true);
    const [ask] = asksOf(execution);
    const screen = await render(AskCard, { ask: ask!, actions: runActions(session, execution.id) });
    await screen.getByRole("button", { name: button, exact: true }).click();
    expect(execute).toHaveBeenCalledExactlyOnceWith({
      kind: "approve_step",
      execution: execution.id,
      step: "confirm-slack",
      ...shape,
    });
    await screen.unmount();
    session.dispose();
  }
  const { session, execution } = sessionWith(f.notionEdit);
  const execute = vi.spyOn(session, "execute").mockResolvedValue(true);
  const screen = await render(AskCard, {
    ask: asksOf(execution)[0]!,
    actions: runActions(session, execution.id),
  });
  await screen.getByRole("button", { name: "Allow for this run", exact: true }).click();
  expect(execute).toHaveBeenCalledExactlyOnceWith({
    kind: "approve_step",
    execution: execution.id,
    step: "confirm-notion",
    approve: true,
    for_run: true,
  });
  await screen.unmount();
  session.dispose();
});

test("Choose folder opens the panel at the folder and answers with the folder chosen", async () => {
  const { session, execution } = sessionWith(f.documentsAsk);
  const answer = vi.spyOn(session, "answerStep").mockResolvedValue(true);
  const chooseFolder = vi
    .fn<(start: string | null) => Promise<string | null>>()
    .mockResolvedValueOnce(null)
    .mockResolvedValueOnce("/Users/crynta/Documents/Notes");
  const screen = await render(AskCard, {
    ask: asksOf(execution)[0]!,
    actions: { ...runActions(session, execution.id), chooseFolder },
  });
  await expect.element(screen.getByText("To save binary-search.md there.")).toBeVisible();
  const choose = screen.getByRole("button", { name: "Choose folder…", exact: true });
  await choose.click();
  expect(chooseFolder).toHaveBeenLastCalledWith("/Users/crynta/Documents");
  expect(answer).not.toHaveBeenCalled();
  await choose.click();
  await vi.waitFor(() =>
    expect(answer).toHaveBeenCalledExactlyOnceWith(
      execution.id,
      "ask-documents",
      "/Users/crynta/Documents/Notes",
    ),
  );
  await screen.unmount();
  session.dispose();
});

test("a decision is sent once and a refused one says so without leaving the card", async () => {
  const { session, execution } = sessionWith(f.airbnbBook);
  let settle: (sent: boolean) => void = () => {};
  const execute = vi
    .spyOn(session, "execute")
    .mockImplementation(() => new Promise((done) => (settle = done)));
  const screen = await render(AskCard, {
    ask: asksOf(execution)[0]!,
    actions: runActions(session, execution.id),
  });
  const book = screen.getByRole("button", { name: "Request to book", exact: true });
  await book.click();
  await expect.element(screen.getByRole("button", { name: "Not now", exact: true })).toBeDisabled();
  settle(false);
  await expect.element(screen.getByRole("alert")).toHaveTextContent("That didn't go through");
  expect(execute).toHaveBeenCalledTimes(1);
  await expect.element(book).toBeEnabled();
  await screen.unmount();
  session.dispose();
});

test("a Confirm keeps Rust's words as text: its quote exactly, every fact, and no quote without one", async () => {
  const held = f.airbnbBook.kind.kind === "confirm" ? f.airbnbBook.kind.confirm : null;
  if (!held) throw new Error("Expected a confirm step");
  const step = (confirm: Partial<typeof held>) => ({
    ...f.airbnbBook,
    kind: { kind: "confirm" as const, confirm: { ...held, ...confirm } },
  });
  const text = "<img src=x>\nA line to keep exactly.\n  Followed by an indented line.";
  const facts = Array.from({ length: 6 }, (_, at) => ({
    label: `Fact ${at + 1}`,
    value: `<b>Value ${at + 1}</b>`,
  }));
  for (const [confirm, quoted] of [
    [{ headline: "<b>Request to book</b>?", text, facts }, text],
    [{ text: "" }, null],
    [{ text: null }, null],
  ] as const) {
    const { session, execution } = sessionWith(step(confirm));
    const screen = await render(AskCard, {
      ask: asksOf(execution)[0]!,
      actions: runActions(session, execution.id),
    });
    const quote = screen.container.querySelector("blockquote");
    await expect
      .element(screen.getByRole("button", { name: "Not now", exact: true }))
      .toBeVisible();
    if (quoted === null) expect(quote).toBeNull();
    else {
      expect(quote?.textContent).toBe(quoted);
      expect(getComputedStyle(quote!).whiteSpace).toBe("pre-wrap");
      expect(screen.container.querySelectorAll("dt")).toHaveLength(6);
      await expect.element(screen.getByText("<b>Value 6</b>", { exact: true })).toBeVisible();
      expect(screen.container.querySelector("img, b")).toBeNull();
    }
    await screen.unmount();
    session.dispose();
  }
});

test("a decided Confirm stays as one line of history", async () => {
  const { session, execution } = sessionWith(f.decided(f.slackSend, "approved", "succeeded"));
  const screen = await render(AskCard, {
    ask: asksOf(execution)[0]!,
    actions: runActions(session, execution.id),
  });
  await expect.element(screen.getByRole("status")).toHaveTextContent("SentSend to #design");
  expect(screen.container.querySelector("button")).toBeNull();
  await screen.unmount();
  session.dispose();
});

test("entry, context and connection questions answer with Rust's own option words", async () => {
  for (const [step, button, answer] of [
    [f.slackEntry, "Always for Slack", "Always for Slack"],
    [f.slackEntry, "Allow", "Allow"],
    [f.historyAsk, "Not now", "Not now"],
    [f.githubAsk, "Use the website instead", "Use the website instead"],
    [f.budgetAsk, "$3,000 – $5,000", "$3,000 – $5,000"],
  ] as const) {
    const { session, execution } = sessionWith(f.slackTask, step);
    const execute = vi.spyOn(session, "execute").mockResolvedValue(true);
    const ask = asksOf(execution).find((entry) => entry.step === step.id)!;
    const screen = await render(AskCard, { ask, actions: runActions(session, execution.id) });
    await screen.getByRole("button", { name: button, exact: true }).click();
    expect(execute).toHaveBeenCalledExactlyOnceWith({
      kind: "answer_step",
      execution: execution.id,
      step: step.id,
      answer,
    });
    await screen.unmount();
    session.dispose();
  }
});

test("a sign-in wall opens the held page and offers native rechecking without confirmation", async () => {
  const { session, execution } = sessionWith(f.notionTask);
  const human = new WorkHumanSession("profile");
  native.human.mockResolvedValue({
    version: 1,
    profile: "profile",
    work: "objective",
    accepted: true,
    pages: [],
    error: null,
  });
  const open = vi.fn();
  const [ask] = asksOf(execution, [], [f.notionWall]);
  const screen = await render(AskCard, {
    ask: ask!,
    actions: runActions(session, execution.id, { session: human, work: "objective" }, open),
  });
  await expect
    .element(screen.getByRole("heading", { name: "Sign in to Notion to continue" }))
    .toBeVisible();
  await screen.getByRole("button", { name: "Sign in", exact: true }).click();
  expect(open).toHaveBeenCalledExactlyOnceWith("read-notion");
  expect(screen.container.querySelectorAll("button")).toHaveLength(2);
  expect(native.human).not.toHaveBeenCalled();
  await screen.unmount();
  session.dispose();
});

test("the island holds a live run's open asks, newest first, and the rows get theirs by part", async () => {
  const { session, execution } = sessionWith(
    f.slackTask,
    f.answered(f.slackEntry, "Allow"),
    f.slackSend,
    f.airbnbBook,
  );
  const execute = vi.spyOn(session, "execute").mockResolvedValue(true);
  const screen = await render(RunAsks, { session });
  const cards = screen.container.querySelectorAll<HTMLElement>("[data-ask]");
  expect([...cards].map((card) => card.dataset.step)).toEqual(["confirm-airbnb", "confirm-slack"]);
  await screen.getByRole("button", { name: "Send", exact: true }).click();
  expect(execute).toHaveBeenCalledExactlyOnceWith({
    kind: "approve_step",
    execution: execution.id,
    step: "confirm-slack",
    approve: true,
  });
  expect(partAsks(session).map((ask) => [ask.part, ask.view])).toEqual([
    ["airbnb.co.uk", "AskCard"],
    ["slack.com", "AskCard"],
  ]);
  await screen.unmount();
  session.dispose();
});

test("a remembered fact shows beside its run and Undo forgets it", async () => {
  const fact = {
    id: "01M3F2YJTVB6S1M73MERQER7NA",
    text: "Prefers aisle seats on long flights",
    kind: "preference",
    work: "01M3CV1H7HRABAGVH1T8HXH2DD",
    execution: "01M3CV1H7HRABAGVH1T8HXH2DE",
    created_ms: "1790000000000",
  };
  const other = { ...fact, id: "01M3F2YJTVB6S1M73MERQER7NB", text: "Older", execution: undefined };
  native.memories.mockImplementation(async (profile: string) => ({
    version: 1,
    profile,
    memories: [fact, other],
    refused: null,
    error: null,
  }));
  native.forget.mockImplementation(async (profile: string) => ({
    version: 1,
    profile,
    memories: [other],
    refused: null,
    error: null,
  }));
  const screen = await render(Remembered, {
    profile: "profile",
    work: fact.work,
    execution: fact.execution,
  });
  await expect.element(screen.getByText("Prefers aisle seats on long flights")).toBeVisible();
  expect(screen.container.textContent).not.toContain("Older");
  expect(native.memories).toHaveBeenCalledWith("profile", { query: null, work: fact.work });
  await screen.getByRole("button", { name: "Undo" }).click();
  expect(native.forget).toHaveBeenCalledExactlyOnceWith(
    "profile",
    { query: null, work: fact.work },
    { kind: "forget", id: fact.id },
  );
  await expect.element(screen.getByRole("button", { name: "Undo" })).not.toBeInTheDocument();
  await screen.unmount();
});

test("Check again waits for the native answer and never continues the page", async () => {
  for (const kind of ["sign_in", "check"] as const) {
    const { session, execution } = sessionWith(f.notionTask);
    const page = {
      ...f.notionWall,
      phase: "presented" as const,
      reason: kind === "check" ? ("challenge" as const) : ("sign_in" as const),
    };
    const original = asksOf(execution, [], [f.notionWall])[0]!;
    if (original.kind !== "sign_in") throw new Error("fixture must be a sign-in ask");
    const ask = { ...original, kind, page };
    let settle: (outcome: "waiting") => void = () => {};
    const checkPage = vi.fn(
      () =>
        new Promise<"waiting">((done) => {
          settle = done;
        }),
    );
    const screen = await render(AskCard, {
      ask,
      actions: { ...runActions(session, execution.id), checkPage },
    });
    const button = screen.getByRole("button", { name: "Check again", exact: true });
    await button.click();
    await expect.element(button).toBeDisabled();
    await expect.element(button).toHaveAttribute("aria-busy", "true");
    expect(checkPage).toHaveBeenCalledExactlyOnceWith(page);
    settle("waiting");
    await expect
      .element(screen.getByRole("status"))
      .toHaveTextContent(kind === "check" ? "Still waiting on the check" : "Still signed out");
    await expect.element(button).toBeEnabled();
    await screen.unmount();
    session.dispose();
  }
});

test("Check again opens an unpresented page and reports transport failure honestly", async () => {
  const { session, execution } = sessionWith(f.notionTask);
  const ask = asksOf(execution, [], [f.notionWall])[0]!;
  if (ask.kind !== "sign_in") throw new Error("fixture must be a sign-in ask");
  const openPage = vi.fn();
  const checkPage = vi.fn().mockRejectedValue(new Error("fixture transport"));
  const screen = await render(AskCard, {
    ask,
    actions: { ...runActions(session, execution.id), openPage, checkPage },
  });
  await screen.getByRole("button", { name: "Check again", exact: true }).click();
  expect(openPage).toHaveBeenCalledExactlyOnceWith(ask.step);
  expect(checkPage).not.toHaveBeenCalled();
  await expect
    .element(screen.getByRole("status"))
    .toHaveTextContent("Open the page, then check again.");
  await screen.unmount();
  const presented = await render(AskCard, {
    ask: { ...ask, kind: "sign_in", page: { ...f.notionWall, phase: "presented" } },
    actions: { ...runActions(session, execution.id), checkPage },
  });
  await presented.getByRole("button", { name: "Check again", exact: true }).click();
  await expect
    .element(presented.getByRole("status"))
    .toHaveTextContent("Couldn’t check the page. Try again.");
  await presented.unmount();
  session.dispose();
});

test("an unscoped folder picker has no default path and cancellation settles its ask", async () => {
  const step = structuredClone(f.documentsAsk);
  step.local = {};
  const { session, execution } = sessionWith(step);
  const answer = vi.spyOn(session, "answerStep").mockResolvedValue(true);
  const chooseFolder = vi
    .fn<(start: string | null) => Promise<string | null>>()
    .mockResolvedValue(null);
  const screen = await render(AskCard, {
    ask: asksOf(execution)[0]!,
    actions: { ...runActions(session, execution.id), chooseFolder },
  });
  await expect.element(screen.getByText("Choose a folder", { exact: true })).toBeVisible();
  await screen.getByRole("button", { name: "Choose folder…", exact: true }).click();
  expect(chooseFolder).toHaveBeenCalledExactlyOnceWith(null);
  await vi.waitFor(() =>
    expect(answer).toHaveBeenCalledExactlyOnceWith(execution.id, step.id, "Not now"),
  );
  await screen.unmount();
  session.dispose();
});

test("a refused unscoped picker does not forge a decline or grant", async () => {
  const step = structuredClone(f.documentsAsk);
  step.local = {};
  const { session, execution } = sessionWith(step);
  const answer = vi.spyOn(session, "answerStep").mockResolvedValue(true);
  const chooseFolder = vi
    .fn<(start: string | null) => Promise<string | null>>()
    .mockRejectedValue(new Error("Refused"));
  const screen = await render(AskCard, {
    ask: asksOf(execution)[0]!,
    actions: { ...runActions(session, execution.id), chooseFolder },
  });
  expect(chooseFolder).not.toHaveBeenCalled();
  await screen.getByRole("button", { name: "Choose folder…", exact: true }).click();
  await vi.waitFor(() => expect(chooseFolder).toHaveBeenCalledOnce());
  expect(answer).not.toHaveBeenCalled();
  await screen.getByRole("button", { name: "Not now", exact: true }).click();
  await vi.waitFor(() =>
    expect(answer).toHaveBeenCalledExactlyOnceWith(execution.id, step.id, "Not now"),
  );
  await screen.unmount();
  session.dispose();
});
