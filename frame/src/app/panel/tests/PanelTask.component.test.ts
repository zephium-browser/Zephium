import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { cleanup, render } from "vitest-browser-svelte";
import { userEvent } from "vitest/browser";
import { emitNativeEvent } from "$shared/testing/native-events";
import { resourceTestServer } from "$shared/testing/resources/server";
import type {
  CaptureParseV1,
  PanelIntent,
  PanelState,
  ResourceCall_Deserialize,
} from "$shared/ipc/bindings";
import { IS_MAC } from "$shared/platform";
import PanelApp from "../PanelApp.svelte";

const profile = "01J9ZQ3V6Q4M8Y2K7T5R1N0B3P";
const native = vi.hoisted(() => ({
  ready: vi.fn<() => Promise<PanelState>>(),
  intent: vi.fn(async (_intent: PanelIntent) => true),
  parse: vi.fn<(profile: string, input: CaptureParseV1) => Promise<unknown>>(),
  resource: null as null | ((profile: string, call: ResourceCall_Deserialize) => Promise<unknown>),
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    settingGet: async () => null,
    searchShortcutDefaults: async () => [],
    uiInfo: async () => ({ material: "none" as const }),
    panelReady: native.ready,
    panelLayout: async () => {},
    panelIntent: native.intent,
    launcherSearch: async () => true,
    captureParse: (owner, input) => native.parse(owner, input) as never,
    resourceCall: (owner, call) => native.resource!(owner, call) as never,
  });
});

let revision = 1;
const state = (patch: Partial<PanelState> = {}): PanelState => ({
  mode: "search",
  capture_prefill: null,
  capture_refusal: null,
  switcher: null,
  window_id: "window",
  revision: String(revision++).padStart(16, "0"),
  session_id: "0000000000000001",
  visible: true,
  profile_id: profile,
  profile_name: "Personal",
  space_id: "space",
  error: false,
  corner_radius: 20,
  seed: null,
  seed_tab: null,
  mini: false,
  ...patch,
});
function tomorrow() {
  const day = new Date();
  day.setDate(day.getDate() + 1);
  const pad = (value: number) => String(value).padStart(2, "0");
  return `${day.getFullYear()}-${pad(day.getMonth() + 1)}-${pad(day.getDate())}`;
}
/** Reads "tomorrow" as a date and "#youtube" as an area, wherever they are. */
function reading(text: string) {
  const spans = [];
  const day = text.indexOf("tomorrow");
  if (day >= 0) spans.push({ start_utf16: day, end_utf16: day + 8, kind: "date" });
  const home = text.indexOf("#youtube");
  if (home >= 0) spans.push({ start_utf16: home, end_utf16: home + 8, kind: "area" });
  return {
    status: "ok",
    data: {
      title: text,
      notes: "",
      area: home >= 0 ? "space" : null,
      project: null,
      owner: "you",
      agent: null,
      priority: "none",
      date: day >= 0 ? tomorrow() : null,
      time: null,
      repeat: null,
      spans,
      ambiguities: [],
    },
  };
}

let server: ReturnType<typeof resourceTestServer>;
beforeEach(() => {
  revision = 1;
  vi.clearAllMocks();
  server = resourceTestServer(profile);
  native.resource = (owner, call) => server.call(owner, call);
  native.parse.mockImplementation(async (_owner, input) => reading(input.text.split("\n")[0]!));
});
afterEach(async () => {
  await cleanup();
});

async function open(first: PanelState) {
  native.ready.mockResolvedValue(first);
  const screen = await render(PanelApp);
  await expect.poll(() => native.ready.mock.calls.length, { timeout: 15_000 }).toBe(1);
  return screen;
}

test("a second press keeps the words, Rust reads them in place, and Enter adds and leaves", async () => {
  const screen = await open(state());
  const search = screen.getByRole("combobox");
  await search.fill("Reply to the sponsor tomorrow #youtube");
  emitNativeEvent("panelState", state({ mode: "task" }));

  const line = screen.getByRole("combobox", { name: "New task" });
  await expect.element(line).toHaveValue("Reply to the sponsor tomorrow #youtube");
  await expect.element(line).toHaveFocus();
  await expect
    .poll(() => screen.container.querySelector('.token[data-kind="date"]')?.textContent)
    .toBe("tomorrow");
  expect(screen.container.querySelector('.token[data-kind="area"]')?.textContent).toBe("#youtube");
  await expect.element(screen.getByText("youtube", { exact: true })).toBeVisible();
  await expect.element(screen.getByText("Tomorrow", { exact: true })).toBeVisible();
  expect(native.parse.mock.calls.at(-1)?.[1].context).toEqual({
    area: null,
    project: null,
    page: null,
    selection: null,
  });

  await userEvent.keyboard("{Enter}");
  await expect.element(screen.getByText("Added to youtube · Tomorrow")).toBeVisible();
  await expect.element(line).toHaveValue("");
  await vi.waitFor(() => expect(native.intent).toHaveBeenCalledWith({ type: "dismiss" }));
});

test("the mode switch sits under the line, takes Tab and the arrows, and asks native", async () => {
  const screen = await open(state());
  await screen.getByRole("combobox").fill("Call Ana");
  await userEvent.keyboard("{Tab}");
  const task = screen.getByRole("radio", { name: "Task" });
  await expect.element(screen.getByRole("radio", { name: "Search" })).toHaveFocus();
  await userEvent.keyboard("{ArrowRight}");
  expect(native.intent).toHaveBeenCalledWith({
    type: "set_mode",
    session_id: "0000000000000001",
    mode: "task",
  });
  // Nothing changes until native says so.
  await expect.element(task).toHaveAttribute("aria-checked", "false");
  emitNativeEvent("panelState", state({ mode: "task" }));
  await expect.element(task).toHaveAttribute("aria-checked", "true");
  await expect.element(screen.getByRole("combobox", { name: "New task" })).toHaveValue("Call Ana");

  emitNativeEvent("panelState", state({ mode: "search" }));
  await expect.element(screen.getByRole("combobox")).toHaveValue("Call Ana");
});

test("a page sent from Make a Task shows as its site, and a refused page can be left out", async () => {
  native.resource = async () => ({ profile, response: { kind: "error", error: "private" } });
  const screen = await open(
    state({
      mode: "task",
      session_id: "0000000000000002",
      capture_prefill: {
        title: "Read the launch notes",
        context: {
          area: null,
          project: null,
          page: { url: "https://www.example.com/notes?id=7", title: "Launch notes" },
          selection: "Ship it on Monday.",
        },
      },
    }),
  );
  const line = screen.getByRole("combobox", { name: "New task" });
  await expect.element(line).toHaveValue("Read the launch notes");
  await expect.element(screen.getByText("From example.com")).toBeVisible();
  await expect.element(screen.getByText("Launch notes", { exact: true })).toBeVisible();
  expect(screen.container.textContent).not.toContain("https://");
  expect(native.parse.mock.calls.at(-1)?.[1].context.selection).toBe("Ship it on Monday.");

  await userEvent.keyboard("{Enter}");
  await expect.element(screen.getByText("That page can’t be linked any more")).toBeVisible();
  await expect.element(line).toHaveValue("Read the launch notes");
  native.resource = (owner, call) => server.call(owner, call);
  await screen.getByRole("button", { name: "Add without the page" }).click();
  await expect.element(screen.getByText(/^Added to Inbox/u)).toBeVisible();
  expect(native.intent).not.toHaveBeenCalledWith(expect.objectContaining({ type: "set_mode" }));
});

test("Task from a private window says where tasks go instead of failing blind", async () => {
  const screen = await open(state());
  emitNativeEvent("panelState", state({ error: true, capture_refusal: "no_persistent_profile" }));
  await expect.element(screen.getByText(/Tasks go to a regular profile/u)).toBeVisible();
});

test("Esc puts the launcher away; Shift Enter writes notes that go with the task", async () => {
  const screen = await open(state({ mode: "task" }));
  const line = screen.getByRole("combobox", { name: "New task" });
  await line.fill("Pack");
  await userEvent.keyboard("{Shift>}{Enter}{/Shift}");
  const notes = screen.getByRole("textbox", { name: "Notes" });
  await expect.element(notes).toHaveFocus();
  await userEvent.keyboard("passport");
  await vi.waitFor(() => expect(native.parse.mock.calls.at(-1)?.[1].text).toBe("Pack\npassport"));
  await userEvent.keyboard(IS_MAC ? "{Meta>}{Enter}{/Meta}" : "{Control>}{Enter}{/Control}");
  await expect.element(screen.getByText(/^Added to Inbox/u)).toBeVisible();
  // Kept open for another.
  await new Promise((resolve) => setTimeout(resolve, 900));
  expect(native.intent).not.toHaveBeenCalledWith({ type: "dismiss" });
  await line.click();
  await userEvent.keyboard("{Escape}");
  expect(native.intent).toHaveBeenCalledWith({ type: "dismiss" });
});
