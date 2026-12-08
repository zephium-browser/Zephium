import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import type { AgentLinkV1 } from "$shared/ipc/bindings";
import { disposeDeskShell, switchToAgent } from "./desk-workspace-fixtures";
import {
  agentNative,
  building,
  finished,
  profile,
  reviewNeed,
  reviewing,
  space,
} from "./desk-agents-native";
import { emitNativeEvent } from "$shared/testing/native-events";
import {
  cardOf,
  cards,
  expectCards,
  openAgentDesk,
  sendLinks,
  sendSessions,
} from "./desk-agents-scene";

vi.mock("$shared/platform", () => ({ IS_MAC: true, IS_WINDOWS: false }));
vi.mock("$shared/ipc/agent-channel", () => ({ agentChannel: () => ({}) }));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockDeskBindings } = await import("./desk-workspace-mocks");
  const { agentBindings, agentNative } = await import("./desk-agents-native");
  return mockDeskBindings({
    ...agentBindings,
    chromeModal: async () => {},
    workCall: (async (...args: never[]) => agentNative.call!(...args)) as never,
  } as never);
});

const shots = "../../../../../target/look/agents-on-desk";
let open: Awaited<ReturnType<typeof openAgentDesk>> | null = null;

beforeEach(async () => {
  await page.viewport(1280, 803);
  await userEvent.hover(document.body);
});

afterEach(() => {
  open?.screen.unmount();
  open?.uninstall();
  open = null;
  agentNative.reset();
  disposeDeskShell();
  localStorage.removeItem("zephium.field.agent");
  document.documentElement.dataset.theme = "dark";
});

async function look(theme: string) {
  document.documentElement.dataset.theme = theme;
  document.documentElement.dataset.material = "none";
  await page.viewport(1280, 803);
}

const settle = (ms = 900) => new Promise((done) => setTimeout(done, ms));
const nodeOf = (session: string) =>
  document.querySelector<HTMLElement>(`.svelte-flow__node[data-id="desk-agent:${session}"]`);
const at = (session: string) => {
  // A zero y is written as `translate(Xpx)`.
  const match = /translate\(([-\d.]+)px(?:, ?([-\d.]+)px)?\)/u.exec(
    nodeOf(session)?.style.transform ?? "",
  );
  return match ? { x: Number(match[1]), y: Number(match[2] ?? 0) } : null;
};
const centre = (element: Element) => {
  const box = element.getBoundingClientRect();
  return { x: box.left + box.width / 2, y: box.top + box.height / 2 };
};
/** Nothing of the desk's chrome stands over the open view: the field, its dock, the island. */
function chromeOver(sheet: Element) {
  const view = sheet.getBoundingClientRect();
  return [
    ...document.querySelectorAll("[data-desk-chrome], [data-desk-foot], [data-focus-clear]"),
  ].flatMap((chrome) => {
    const box = chrome.getBoundingClientRect();
    const meets =
      box.width > 0 &&
      box.height > 0 &&
      box.left < view.right &&
      box.right > view.left &&
      box.top < view.bottom &&
      box.bottom > view.top;
    return meets ? [chrome.className] : [];
  });
}
async function expectSheetClear() {
  const sheet = () => document.querySelector('[role="dialog"][aria-label="Agent session"]');
  await expect.poll(() => sheet()).not.toBeNull();
  await settle(700);
  expect(chromeOver(sheet()!)).toEqual([]);
}
const face = (session: string) => cardOf(session)!.querySelector<HTMLElement>(".face")!;
const cable = () => document.querySelector<HTMLElement>(".work-canvas [data-cable]");
const cableControl = () => document.querySelector<HTMLElement>(".cable-control");

async function three() {
  agentNative.needs = [reviewNeed];
  agentNative.placed.set("s-build", { x: 120, y: 160 });
  agentNative.placed.set("s-review", { x: 560, y: 160 });
  agentNative.placed.set("s-docs", { x: 340, y: 420 });
  agentNative.sessions = [building, reviewing, finished];
  open = await openAgentDesk();
  await expectCards(3);
}

function pointer(target: EventTarget, type: string, point: { x: number; y: number }) {
  target.dispatchEvent(
    new PointerEvent(type, {
      bubbles: true,
      cancelable: true,
      composed: true,
      clientX: point.x,
      clientY: point.y,
      button: 0,
      buttons: type === "pointerup" ? 0 : 1,
      pointerId: 1,
      pointerType: "mouse",
      isPrimary: true,
    }),
  );
}

/** Draws a line from one card to another the way a person does, in Connect. */
/** The island's Agents, then one coding agent's row. */
async function pickCoder(name: string) {
  await page
    .getByRole("toolbar", { name: "Desk tools" })
    .getByRole("button", { name: "Agents", exact: true })
    .click();
  const row = page
    .getByRole("list", { name: "Agents", exact: true })
    .getByRole("button", { name: new RegExp(`^${name}`, "u") });
  await row.click();
  return row;
}

/** A line is drawn from a card's edge handle to another card. */
async function drawLine(from: string, to: string) {
  const handle = cardOf(from)!.querySelector<HTMLElement>(".handle")!;
  const start = centre(handle);
  const end = centre(face(to));
  pointer(handle, "pointerdown", start);
  for (let step = 1; step <= 5; step++)
    pointer(window, "pointermove", {
      x: start.x + ((end.x - start.x) * step) / 5,
      y: start.y + ((end.y - start.y) * step) / 5,
    });
  await expect.poll(() => cardOf(to)?.classList.contains("target")).toBe(true);
  pointer(window, "pointerup", end);
}

const link = (fields: Partial<AgentLinkV1> = {}): AgentLinkV1 => ({
  id: "l-s-build-s-review",
  desk: "desk",
  from: building.session,
  to: reviewing.session,
  back: false,
  limit: 3,
  round: 0,
  state: "idle",
  ...fields,
});

test("cards read each agent's state from native's tiles", async () => {
  await three();
  expect(cardOf("s-build")!.dataset.state).toBe("working");
  expect(cardOf("s-review")!.dataset.state).toBe("needs_you");
  expect(cardOf("s-docs")!.dataset.state).toBe("done");
  const working = cardOf("s-build")!;
  expect(working.textContent).toContain("Make the parser keep empty lines");
  expect(working.textContent).toContain("12 min");
  expect(working.textContent).toContain("3 files changed · Plan 2 of 5");
  expect(working.querySelector(".face")!.getAttribute("aria-busy")).toBe("true");
  expect(working.querySelectorAll(".step")).toHaveLength(1);
  expect(cardOf("s-review")!.querySelector(".ask")!.textContent).toBe(reviewNeed.summary);
  expect(cardOf("s-docs")!.textContent).toContain("Finished");
  expect(cardOf("s-docs")!.querySelector(".face")!.getAttribute("aria-label")).toBe(
    "Codex: Write the release notes for 1.0.7. Finished",
  );
  const failedRow = {
    ...building,
    state: { kind: "failed" as const, value: { kind: "protocol" as const } },
  };
  sendSessions([failedRow, reviewing, finished]);
  await expect.poll(() => cardOf("s-build")?.dataset.state).toBe("failed");
});

test("an agent that leaves the desk or belongs to another stays off it", async () => {
  await three();
  sendSessions([
    building,
    { ...reviewing, home_desk: "other-desk" },
    { ...finished, home_desk: null },
  ]);
  await expectCards(1);
  expect(cards()[0]!.dataset.agentCard).toBe("s-build");
});

test("placement is restored from native and a newcomer lands in free room and is kept", async () => {
  await three();
  expect(at("s-build")).toEqual({ x: 120, y: 160 });
  expect(at("s-review")).toEqual({ x: 560, y: 160 });
  const fresh = { ...finished, session: "s-new", title: "Fix the flaky test", attention: false };
  sendSessions([building, reviewing, finished, fresh]);
  await expectCards(4);
  await expect.poll(() => agentNative.placed.get("s-new")).toBeTruthy();
  const spot = agentNative.placed.get("s-new")!;
  for (const other of ["s-build", "s-review", "s-docs"]) {
    const them = agentNative.placed.get(other)!;
    const apart =
      spot.x + 296 <= them.x ||
      them.x + 296 <= spot.x ||
      spot.y + 196 <= them.y ||
      them.y + 196 <= spot.y;
    expect(apart).toBe(true);
  }
  await expect.poll(() => at("s-new")).toEqual(spot);
});

test("dragging a card keeps its new place with native", async () => {
  await three();
  const handle = cardOf("s-docs")!;
  const from = centre(handle);
  const to = { x: from.x + 120, y: from.y + 40 };
  const mouse = (target: EventTarget, type: string, point: { x: number; y: number }) =>
    target.dispatchEvent(
      new MouseEvent(type, {
        bubbles: true,
        cancelable: true,
        view: window,
        clientX: point.x,
        clientY: point.y,
        button: 0,
        buttons: type === "mouseup" ? 0 : 1,
      }),
    );
  mouse(handle.querySelector(".face")!, "mousedown", from);
  for (let step = 1; step <= 6; step++)
    mouse(window, "mousemove", {
      x: from.x + ((to.x - from.x) * step) / 6,
      y: from.y + ((to.y - from.y) * step) / 6,
    });
  mouse(window, "mouseup", to);
  await expect.poll(() => agentNative.placed.get("s-docs")?.x).toBeGreaterThan(400);
  expect(document.querySelector('[role="dialog"][aria-label="Agent session"]')).toBeNull();
});

test("a card grows into the working view and folds back into its place", async () => {
  await three();
  await userEvent.click(face("s-build"));
  const sheet = page.getByRole("dialog", { name: "Agent session" });
  await expect.element(sheet).toBeVisible();
  await expectSheetClear();
  await sheet.getByRole("button", { name: "Close", exact: true }).click();
  await expect.element(sheet).not.toBeInTheDocument();
  expect(cardOf("s-build")).not.toBeNull();
});

test("a card leaves the desk from its menu, and the agent keeps working", async () => {
  await three();
  face("s-docs").dispatchEvent(
    new MouseEvent("contextmenu", { bubbles: true, cancelable: true, button: 2 }),
  );
  await page.getByRole("menuitem", { name: "Remove from desk" }).click();
  await expect
    .poll(() => agentNative.calls.find(([kind]) => kind === "leave"))
    .toEqual(["leave", "s-docs"]);
  expect(cardOf("s-docs")).not.toBeNull();
  sendSessions([building, reviewing, { ...finished, home_desk: null }]);
  await expectCards(2);
  expect(agentNative.calls.some(([kind]) => kind === "stop")).toBe(false);
});

test("the card's options button offers the same, and a refusal says so", async () => {
  await three();
  agentNative.refuse = "busy";
  await userEvent.hover(cardOf("s-docs")!);
  await page.getByRole("button", { name: "Options for Write the release notes for 1.0.7" }).click();
  await page.getByRole("menuitem", { name: "Remove from desk" }).click();
  await expect
    .element(page.getByText("This agent couldn’t leave the desk. Try again in a moment."))
    .toBeVisible();
  expect(cardOf("s-docs")).not.toBeNull();
});

test("the island's Agents starts a coding agent on this desk", async () => {
  agentNative.sessions = [];
  open = await openAgentDesk();
  await pickCoder("Claude Code");
  const sheet = page.getByRole("dialog", { name: "New coding session" });
  await expect.element(sheet).toBeVisible();
  await sheet.getByRole("button", { name: "Start session" }).click();
  await expect
    .poll(() => agentNative.calls.find(([kind]) => kind === "start")?.[1])
    .toEqual(expect.objectContaining({ desk: "desk", space, provider: "claude" }));
  sendSessions([
    { ...building, session: "s-new", state: { kind: "starting", value: "launching" } },
  ]);
  await expectCards(1);
  await expect.poll(() => agentNative.placed.get("s-new")).toBeTruthy();
});

test("a start from the desk is one card native placed, opening on a calm wait", async () => {
  agentNative.sessions = [];
  open = await openAgentDesk();
  const native = agentNative.call!;
  const work: unknown[] = [];
  agentNative.call = ((...args: never[]) => {
    work.push(args[1]);
    return native(...args);
  }) as never;
  const gone = "This session is no longer available here.";
  let sawGone = false;
  const watch = new MutationObserver(() => {
    if (document.body.textContent?.includes(gone)) sawGone = true;
  });
  watch.observe(document.body, { childList: true, subtree: true, characterData: true });
  await pickCoder("Codex");
  const sheet = page.getByRole("dialog", { name: "New coding session" });
  await expect.element(sheet).toBeVisible();
  await sheet.getByRole("button", { name: "Start session" }).click();
  const view = page.getByRole("dialog", { name: "Agent session" });
  await expect.element(view).toBeVisible();
  await expect.element(view.getByRole("status").getByText("Loading…")).toBeVisible();
  const start = agentNative.calls.find(([kind]) => kind === "start")?.[1] as {
    at?: { x: number; y: number } | null;
  };
  expect(start.at).toEqual({ x: expect.any(Number), y: expect.any(Number) });
  emitNativeEvent("homeChanged", { profile, space });
  sendSessions([
    {
      ...finished,
      session: "s-new",
      title: "Codex",
      request: "",
      attention: false,
      state: { kind: "starting", value: "launching" },
    },
  ]);
  await expectCards(1);
  await expect.element(view.getByRole("heading", { name: "Codex" })).toBeVisible();
  await settle(1500);
  watch.disconnect();
  expect(sawGone).toBe(false);
  expect(agentNative.placed.get("s-new")).toEqual(start.at);
  expect(agentNative.calls.filter(([kind]) => kind === "canvas-place")).toEqual([]);
  expect(work).not.toContainEqual(
    expect.objectContaining({ request: expect.objectContaining({ kind: "command" }) }),
  );
  expect(document.body.textContent).not.toContain("This didn't go through");
  expect(document.body.textContent).not.toContain("Discard unsaved arrangement");
});

test("the island's Agents names each coding agent, whether it is here, and attaches a running one", async () => {
  agentNative.sessions = [];
  open = await openAgentDesk();
  const tools = page.getByRole("toolbar", { name: "Desk tools" });
  expect(tools.getByRole("button", { name: "Connect", exact: true }).query()).toBeNull();
  await tools.getByRole("button", { name: "Agents", exact: true }).click();
  const list = page.getByRole("list", { name: "Agents", exact: true });
  for (const name of ["Codex", "Claude Code"])
    await expect
      .element(list.getByRole("button", { name: new RegExp(`^${name}`, "u") }))
      .toHaveTextContent("Start a new session");
  await expect
    .element(list.getByRole("button", { name: "Attach a running session", exact: true }))
    .toBeVisible();
  await tools.getByRole("button", { name: "Add", exact: true }).click();
  await expect.element(page.getByRole("menu")).toBeVisible();
  expect(page.getByRole("button", { name: /already running/u }).query()).toBeNull();
});

test("each coding agent opens its own start sheet, and the field stays on Search", async () => {
  agentNative.sessions = [];
  open = await openAgentDesk();
  const searchMode = open.screen.getByRole("radio", { name: "Search", exact: true });
  await expect.element(searchMode).toBeChecked();
  for (const name of ["Codex", "Claude Code"]) {
    await pickCoder(name);
    const sheet = page.getByRole("dialog", { name: "New coding session" });
    await expect.element(sheet).toBeVisible();
    await expect
      .element(sheet.getByRole("button", { name: new RegExp(`^${name}`, "u") }))
      .toHaveAttribute("aria-pressed", "true");
    await expect.element(searchMode).toBeChecked();
    await userEvent.keyboard("{Escape}");
    await expect.element(sheet).not.toBeInTheDocument();
  }
  expect(agentNative.calls.find(([kind]) => kind === "start")).toBeUndefined();
});

test("an agent not on this computer stands back in Agents and says how to add it", async () => {
  agentNative.sessions = [];
  agentNative.codexOnly = true;
  open = await openAgentDesk();
  const row = await pickCoder("Claude Code");
  await expect.element(row).toHaveTextContent("Not on this computer yet");
  await expect.element(row).toHaveAttribute("aria-expanded", "true");
  await expect.element(page.getByText("npm install -g @anthropic-ai/claude-code")).toBeVisible();
  expect(page.getByRole("dialog", { name: "New coding session" }).query()).toBeNull();
  expect(agentNative.calls.find(([kind]) => kind === "start")).toBeUndefined();
});

test("the field's Agent mode is Zephium's agent, even after a coding agent was picked before", async () => {
  localStorage.setItem("zephium.field.agent", "codex");
  agentNative.sessions = [];
  open = await openAgentDesk();
  const field = await switchToAgent(open.screen);
  await field.fill("Make the parser keep empty lines");
  await userEvent.keyboard("{Enter}");
  await settle(400);
  expect(page.getByRole("dialog", { name: "New coding session" }).query()).toBeNull();
  expect(agentNative.calls.find(([kind]) => kind === "start")).toBeUndefined();
});

test("a line drawn from one card's edge to another hands its work on", async () => {
  await three();
  await drawLine("s-build", "s-review");
  await expect
    .poll(() => agentNative.calls.find(([kind]) => kind === "link"))
    .toEqual(["link", "desk", "s-build", "s-review"]);
  await expect.poll(() => cable()?.dataset.cable).toBe("l-s-build-s-review");
  expect(document.querySelector('[role="dialog"][aria-label="Agent session"]')).toBeNull();
});

test("a line's menu turns the back loop on and shows the round", async () => {
  agentNative.links = [link()];
  await three();
  await expect.poll(() => cable()).not.toBeNull();
  await userEvent.click(cableControl()!);
  await page.getByRole("button", { name: "Repeat until it passes" }).click();
  await expect
    .poll(() => agentNative.calls.find(([kind]) => kind === "back"))
    .toEqual(["back", "l-s-build-s-review", true, null]);
  await expect.poll(() => cable()?.hasAttribute("data-back")).toBe(true);
  sendLinks([link({ back: true, round: 2, state: "reviewing" })]);
  await expect.poll(() => cableControl()?.textContent?.trim()).toBe("2 of 3");
  await expect
    .element(page.getByRole("button", { name: "Repeat until it passes" }))
    .toHaveAttribute("aria-pressed", "true");
  expect(cableControl()!.getAttribute("aria-label")).toBe(
    "Line from Make the parser keep empty lines to Review the parser change. Round 2 of 3. Reviewing",
  );
  await expect.poll(() => cardOf("s-build")?.textContent).toContain("Round 2 of 3");
});

test("a line can be removed from its menu or with Delete once selected", async () => {
  agentNative.links = [link()];
  await three();
  await expect.poll(() => cable()).not.toBeNull();
  await userEvent.click(cableControl()!);
  await page.getByRole("button", { name: "Remove line" }).click();
  await expect
    .poll(() => agentNative.calls.find(([kind]) => kind === "unlink"))
    .toEqual(["unlink", "l-s-build-s-review"]);
  await expect.poll(() => cable()).toBeNull();

  sendLinks([link()]);
  await expect.poll(() => cable()).not.toBeNull();
  const reach = cable()!.querySelector(".reach")!;
  reach.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true, composed: true }));
  await expect.poll(() => cable()!.classList.contains("lit")).toBe(true);
  await userEvent.keyboard("{Delete}");
  await expect.poll(() => agentNative.calls.filter(([kind]) => kind === "unlink")).toHaveLength(2);
});

test("a refused change to a line says why beside it", async () => {
  agentNative.links = [link()];
  await three();
  await expect.poll(() => cable()).not.toBeNull();
  agentNative.refuse = "busy";
  await userEvent.click(cableControl()!);
  await page.getByRole("button", { name: "Repeat until it passes" }).click();
  await expect
    .element(page.getByText("That didn’t go through. Try again in a moment."))
    .toBeVisible();
  expect(cable()!.hasAttribute("data-back")).toBe(false);
});

test("a refused line says why where it was drawn", async () => {
  await three();
  agentNative.refuse = "full";
  await drawLine("s-build", "s-review");
  await expect.element(page.getByText("This desk holds as many lines as it can.")).toBeVisible();
  expect(cable()).toBeNull();
  agentNative.refuse = null;
  sendLinks([link()]);
  await expect.poll(() => cable()).not.toBeNull();
  await drawLine("s-review", "s-build");
  await expect
    .element(page.getByText("These two are already joined.", { exact: false }))
    .toBeVisible();
});

test("the keyboard walks to an agent, opens it, and joins two from its menu", async () => {
  await three();
  face("s-build").focus();
  await expect.poll(() => document.activeElement).toBe(face("s-build"));
  await userEvent.keyboard("{Enter}");
  const sheet = page.getByRole("dialog", { name: "Agent session" });
  await expect.element(sheet).toBeVisible();
  await sheet.getByRole("button", { name: "Close", exact: true }).click();
  await expect.element(sheet).not.toBeInTheDocument();
  await expect.poll(() => document.activeElement).toBe(face("s-build"));
  await userEvent.keyboard("{Shift>}{F10}{/Shift}");
  await page.getByRole("menuitem", { name: "Connect to another agent" }).click();
  await expect.element(page.getByText("Now pick the agent", { exact: false })).toBeVisible();
  face("s-review").focus();
  await userEvent.keyboard("{Enter}");
  await expect
    .poll(() => agentNative.calls.find(([kind]) => kind === "link"))
    .toEqual(["link", "desk", "s-build", "s-review"]);
});

for (const theme of ["light", "dark"]) {
  test(`look: three agents, ${theme}`, async () => {
    await look(theme);
    await three();
    await settle();
    await page.screenshot({ path: `${shots}/three-${theme}.png` });
  }, 60_000);

  test(`look: an agent to add, ${theme}`, async () => {
    await look(theme);
    agentNative.codexOnly = true;
    await three();
    await pickCoder("Claude Code");
    await settle();
    await page.screenshot({ path: `${shots}/missing-${theme}.png` });
  }, 60_000);

  test(`look: a pair with its back loop mid-round, ${theme}`, async () => {
    await look(theme);
    agentNative.links = [link({ back: true, round: 2, state: "returning" })];
    await three();
    await expect.poll(() => cable()).not.toBeNull();
    await settle();
    await page.screenshot({ path: `${shots}/pair-${theme}.png` });
  }, 60_000);

  test(`look: the working view open, ${theme}`, async () => {
    await look(theme);
    await three();
    await userEvent.click(face("s-build"));
    await expect.element(page.getByRole("dialog", { name: "Agent session" })).toBeVisible();
    await expectSheetClear();
    await settle(700);
    await page.screenshot({ path: `${shots}/open-${theme}.png` });
  }, 60_000);

  test(`look: Connect, ${theme}`, async () => {
    await look(theme);
    await three();
    const handle = cardOf("s-build")!.querySelector<HTMLElement>(".handle")!;
    const start = centre(handle);
    const end = centre(face("s-review"));
    pointer(handle, "pointerdown", start);
    pointer(window, "pointermove", { x: (start.x + end.x) / 2, y: start.y + 30 });
    pointer(window, "pointermove", end);
    await expect.poll(() => cardOf("s-review")?.classList.contains("target")).toBe(true);
    await settle(400);
    await page.screenshot({ path: `${shots}/connect-${theme}.png` });
    pointer(window, "pointercancel", end);
  }, 60_000);
}
