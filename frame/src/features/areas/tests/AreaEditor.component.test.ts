import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import "$styles/global.css";
import type {
  AreaCallV1,
  AreaRules,
  AreaV1_Serialize as Area,
  ItemsState,
  SpaceView,
} from "$shared/ipc/bindings";
import { emitNativeEvent } from "$shared/testing/native-events";
import { revision, spaceFixture } from "$shared/testing/fixtures";
import { tabs } from "$domain/tabs";
import AreaEditor from "../components/AreaEditor.svelte";
import AreaSwitcher from "../components/AreaSwitcher.svelte";

const flags = vi.hoisted(() => ({ tasks: true, ai: true }));
const native = vi.hoisted(() => ({
  area: vi.fn(),
  remove: vi.fn(),
  update: vi.fn(),
  resource: vi.fn(),
}));

vi.mock("$domain/preferences", async (original) => {
  const real = await original<typeof import("$domain/preferences")>();
  return {
    ...real,
    preferences: {
      ...real.preferences,
      enabled: (feature: string) => (feature === "tasks" ? flags.tasks : true),
      aiEnabled: () => flags.ai,
    },
  };
});
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  const ok = async () => ({ accepted: true, operation_id: null });
  return mockBindings({
    tabsBootstrap: async () => {},
    spacesUpdate: native.update.mockImplementation(ok),
    spacesDelete: native.remove.mockImplementation(ok),
    spacesSwitch: ok,
    spacesReorder: ok,
    areaCall: ((profile: string, call: AreaCallV1) => native.area(profile, call)) as never,
    resourceCall: ((profile: string, call: unknown) => native.resource(profile, call)) as never,
  });
});

const PROFILE = "01J9ZQ3V6Q4M8Y2K7T5R1N0B3P";
const HOME = spaceFixture("home", "Home", { icon: { kind: "symbol", index: 2 }, color: 1 });
const STUDIO = spaceFixture("studio", "Studio", { tabs: 3 });
const LAB = spaceFixture("lab", "Lab");
const RULES: AreaRules = {
  text: "",
  start_on_ready: true,
  agent_mode: "edits",
  review_finished: false,
  allow: [],
};

let stored: Map<string, Area>;
let calls: AreaCallV1[];
function areaOf(space: SpaceView, rev = "1", counts = { needs_you: 0, today: 0, open: 0 }): Area {
  return {
    space,
    settings: {
      space: space.id,
      revision: rev,
      rules: RULES,
      connections: { repos: [], folders: [] },
      default_agent: null,
    },
    counts,
  };
}
let refuse: ((call: AreaCallV1) => unknown) | null = null;

beforeEach(() => {
  flags.tasks = true;
  flags.ai = true;
  refuse = null;
  calls = [];
  stored = new Map([
    ["home", areaOf(HOME, "1", { needs_you: 2, today: 0, open: 5 })],
    ["studio", areaOf(STUDIO, "4", { needs_you: 0, today: 0, open: 3 })],
    ["lab", areaOf(LAB)],
  ]);
  native.area.mockImplementation(async (_profile: string, call: AreaCallV1) => {
    calls.push(call);
    const refused = refuse?.(call);
    if (refused) return refused;
    if (call.kind === "list") return { kind: "areas", items: [...stored.values()] };
    if (call.kind === "get") return { kind: "area", area: stored.get(call.space) };
    if (call.kind === "update") {
      const now = stored.get(call.space)!;
      if (now.settings.revision !== call.expected_revision)
        return { kind: "error", error: "conflict" };
      const settings = { ...now.settings, revision: String(Number(now.settings.revision) + 1) };
      for (const field of call.set) {
        if ("rules" in field && field.rules) settings.rules = field.rules;
        if ("connections" in field && field.connections) settings.connections = field.connections;
      }
      const next = { ...now, settings };
      stored.set(call.space, next);
      return { kind: "applied", area: next };
    }
    return { kind: "error", error: "cancelled" };
  });
  native.resource.mockImplementation(async () => ({
    response: {
      kind: "task_overview",
      projects: [],
      counts: { inbox: 0, today: 0, overdue: 0, needs_you: 0, running: 0, upcoming: 0 },
    },
  }));
});

afterEach(() => {
  tabs.dispose();
  vi.clearAllMocks();
});

let projection = 10;
async function project(spaces: SpaceView[] = [HOME, STUDIO, LAB]) {
  await tabs.init();
  emitNativeEvent("itemsChanged", {
    projection_revision: revision((projection += 1)),
    profile: { id: PROFILE, name: "Personal", kind: "default" },
    spaces,
    active_space_id: "home",
    nodes: [],
    tabs: [],
    active: null,
    split_group: null,
    home: false,
  } satisfies ItemsState);
}

async function editor(space = STUDIO, props: { fresh?: boolean; deletable?: boolean } = {}) {
  await page.viewport(320, 720);
  await project();
  const onclose = vi.fn();
  const screen = await render(AreaEditor, {
    space,
    fresh: props.fresh ?? false,
    deletable: props.deletable ?? true,
    onclose,
  });
  return { screen, onclose };
}

const updates = () => calls.filter((call) => call.kind === "update");

test("the switcher walks with the arrows, finds by letter and says what waits", async () => {
  await page.viewport(320, 600);
  await project();
  const onchoose = vi.fn();
  const screen = await render(AreaSwitcher, {
    spaces: [HOME, STUDIO, LAB],
    active: "home",
    onchoose,
    onedit: () => {},
    onnew: () => {},
  });
  const home = screen.getByRole("menuitemradio", { name: /Home/u });
  await expect.element(home).toHaveFocus();
  await expect.element(home).toHaveTextContent("5");
  await expect.element(home).toHaveAccessibleName(/Needs you/u);
  await expect.element(home).toHaveAccessibleName(/5 open tasks/u);
  expect(screen.container.querySelectorAll(".switch-needs")).toHaveLength(1);

  await userEvent.keyboard("{ArrowDown}");
  await expect.element(screen.getByRole("menuitemradio", { name: /Studio/u })).toHaveFocus();
  await userEvent.keyboard("l");
  await expect.element(screen.getByRole("menuitemradio", { name: /Lab/u })).toHaveFocus();
  await userEvent.keyboard("{End}");
  await expect.element(screen.getByRole("menuitem", { name: "Edit spaces…" })).toHaveFocus();
  await userEvent.keyboard("{Home}{ArrowDown}{Enter}");
  expect(onchoose).toHaveBeenCalledExactlyOnceWith("studio");
});

test("with the task layer off the switcher shows no counts and reads no areas", async () => {
  flags.tasks = false;
  await project();
  const screen = await render(AreaSwitcher, {
    spaces: [HOME, STUDIO],
    active: "home",
    onchoose: () => {},
    onedit: () => {},
    onnew: () => {},
  });
  await expect.element(screen.getByRole("menuitemradio", { name: /Home/u })).toBeVisible();
  await new Promise((resolve) => setTimeout(resolve, 50));
  expect(screen.container.querySelector(".switch-needs, .switch-open")).toBeNull();
});

test("the editor steps into connections, rules and projects; with the system off it is the look", async () => {
  const { screen } = await editor();
  await expect
    .element(screen.getByRole("button", { name: /Connections/u }))
    .toHaveTextContent("Nothing connected");
  await expect
    .element(screen.getByRole("button", { name: /Rules/u }))
    .toHaveTextContent("Can edit files");
  screen.unmount();

  flags.tasks = false;
  const off = await editor();
  await expect.element(off.screen.getByRole("textbox", { name: "Name" })).toBeVisible();
  expect(off.screen.container.querySelector(".sections")).toBeNull();
});

test("rule switches write the structured fields on the revision shown", async () => {
  const { screen } = await editor();
  await screen.getByRole("button", { name: /Rules/u }).click();
  const open = screen.getByRole("switch", { name: "Open pages without asking" });
  await open.click();
  await expect.poll(() => updates().length).toBe(1);
  expect(updates()[0]).toEqual({
    kind: "update",
    space: "studio",
    expected_revision: "4",
    set: [{ rules: { ...RULES, allow: ["open_pages"] } }],
  });
  await expect.element(open).toHaveAttribute("aria-checked", "true");
  await screen.getByRole("switch", { name: "Agents start ready work on their own" }).click();
  await expect.poll(() => updates().length).toBe(2);
  expect(updates()[1]).toMatchObject({
    expected_revision: "5",
    set: [{ rules: { ...RULES, start_on_ready: false, allow: ["open_pages"] } }],
  });
  await screen.getByRole("radio", { name: "Ask first" }).click();
  await expect
    .poll(() => updates().at(-1))
    .toMatchObject({
      set: [{ rules: { agent_mode: "ask" } }],
    });
  await expect.element(screen.getByText("Always asks before merging")).toBeVisible();

  await userEvent.keyboard("{Escape}");
  await expect.element(screen.getByRole("button", { name: /Rules/u })).toHaveFocus();
});

test("with AI off only the plain words remain", async () => {
  flags.ai = false;
  const { screen } = await editor();
  await screen.getByRole("button", { name: /Rules/u }).click();
  await expect.element(screen.getByRole("textbox", { name: "In your words" })).toBeVisible();
  expect(screen.container.querySelector('[role="switch"]')).toBeNull();
  expect(screen.container.textContent).not.toContain("Always asks");
});

test("words changed elsewhere show what is there, and mine can be put back", async () => {
  const { screen } = await editor();
  await screen.getByRole("button", { name: /Rules/u }).click();
  // Someone else writes first: the revision shown is behind.
  stored.set("studio", {
    ...stored.get("studio")!,
    settings: {
      ...stored.get("studio")!.settings,
      revision: "9",
      rules: { ...RULES, text: "Theirs" },
    },
  });
  const words = screen.getByRole("textbox", { name: "In your words" });
  await words.fill("Mine");
  await expect.element(screen.getByText(/Changed elsewhere/u)).toBeVisible();
  await expect.element(words).toHaveValue("Theirs");
  await screen.getByRole("button", { name: "Use mine" }).click();
  await expect.poll(() => stored.get("studio")!.settings.rules.text).toBe("Mine");
  expect(updates().at(-1)).toMatchObject({ expected_revision: "9" });
});

test("a repository is added on the area as Rust holds it; a bad one is explained", async () => {
  const { screen } = await editor();
  await screen.getByRole("button", { name: /Connections/u }).click();
  const field = screen.getByRole("textbox", { name: "Add a repository" });
  await field.fill("https://gitlab.com/a/b");
  await userEvent.keyboard("{Enter}");
  await expect
    .element(screen.getByText("Write it as owner/name, or paste its GitHub link."))
    .toBeVisible();
  expect(updates()).toHaveLength(0);
  await field.fill("github.com/crynta/zephium");
  await userEvent.keyboard("{Enter}");
  await expect.element(screen.getByText("zephium")).toBeVisible();
  const repos = stored.get("studio")!.settings.connections.repos;
  expect(repos).toEqual([
    { id: expect.stringMatching(/^[0-9A-Z]{26}$/u), owner: "crynta", repo: "zephium" },
  ]);
  await field.fill("Crynta/Zephium");
  await userEvent.keyboard("{Enter}");
  await expect.element(screen.getByText("Crynta/Zephium is already connected.")).toBeVisible();
});

test("a new area can skip what it lives on, or connect it in one write", async () => {
  const skip = await editor(LAB, { fresh: true });
  await skip.screen.getByRole("button", { name: "Continue" }).click();
  await expect
    .element(skip.screen.getByRole("heading", { name: "What does it live on?" }))
    .toBeVisible();
  await skip.screen.getByRole("button", { name: "Skip" }).click();
  expect(skip.onclose).toHaveBeenCalledExactlyOnceWith(true);
  expect(updates()).toHaveLength(0);
  skip.screen.unmount();

  const made = await editor(LAB, { fresh: true });
  await userEvent.keyboard("{Enter}");
  await made.screen.getByRole("textbox", { name: "Add a repository" }).fill("o/r");
  await made.screen.getByRole("textbox", { name: "Rules" }).fill("Never merge without me");
  await made.screen.getByRole("button", { name: "Done" }).click();
  await expect.poll(() => made.onclose.mock.calls).toEqual([[true]]);
  expect(updates()).toHaveLength(1);
  expect(stored.get("lab")!.settings.rules.text).toBe("Never merge without me");
  expect(stored.get("lab")!.settings.connections.repos[0]).toMatchObject({ owner: "o", repo: "r" });
});

test("when the second write fails the area stays made and the step says why", async () => {
  refuse = (call) => (call.kind === "update" ? { kind: "error", error: "unavailable" } : null);
  const { screen, onclose } = await editor(LAB, { fresh: true });
  await screen.getByRole("button", { name: "Continue" }).click();
  await screen.getByRole("textbox", { name: "Rules" }).fill("Ask before posting");
  await screen.getByRole("button", { name: "Done" }).click();
  await expect.element(screen.getByText(/The space is made, but this wasn’t saved/u)).toBeVisible();
  expect(onclose).not.toHaveBeenCalled();
  await expect
    .element(screen.getByRole("textbox", { name: "Rules" }))
    .toHaveValue("Ask before posting");
});

test("deleting asks where the work goes and names the result", async () => {
  const { screen } = await editor();
  await screen.getByRole("button", { name: "Delete…" }).click();
  await expect.element(screen.getByText("It holds 3 open tasks and 3 pages.")).toBeVisible();
  const confirm = screen.getByRole("button", { name: "Choose where they go" });
  await expect.element(confirm).toBeDisabled();
  await screen.getByText("Move to Lab").click();
  await screen.getByRole("button", { name: "Move to Lab and Delete" }).click();
  expect(native.remove).toHaveBeenCalledExactlyOnceWith("studio", { move_to: "lab" });
  expect(native.remove).toHaveBeenCalledTimes(1);
});

test("the trash is a choice the person makes, and a refusal moves nothing", async () => {
  native.remove.mockImplementationOnce(async () => ({ accepted: false, operation_id: null }));
  const { screen } = await editor();
  await screen.getByRole("button", { name: "Delete…" }).click();
  await screen.getByText("Move to the Trash").click();
  await screen.getByRole("button", { name: "Delete with Its Tasks" }).click();
  expect(native.remove).toHaveBeenCalledWith("studio", "trash");
  await expect
    .element(screen.getByText("Couldn’t delete Studio. Nothing was moved."))
    .toBeVisible();
});

test("the last area cannot be deleted and says why", async () => {
  const { screen } = await editor(HOME, { deletable: false });
  const remove = screen.getByRole("button", { name: "Delete…" });
  await expect.element(remove).toHaveAttribute("aria-disabled", "true");
  await expect.element(remove).toHaveAccessibleDescription(/A space is always there/u);
  (remove.element() as HTMLButtonElement).click();
  await new Promise((resolve) => setTimeout(resolve, 50));
  expect(screen.container.querySelector(".choices")).toBeNull();
});

test("an area's projects change state and go to the Trash through their own revision", async () => {
  const project = {
    id: "01J9ZQ3V6Q4M8Y2K7T5R1N0B3R",
    revision: "7",
    trashed: false,
    created_at: "2026-11-01T00:00:00Z",
    updated_at: "2026-11-01T00:00:00Z",
    area: "studio",
    title: "Video 42",
    goal: "",
    state: "active",
    start: null,
    target: null,
    sort_key: null,
  };
  const sent: unknown[] = [];
  native.resource.mockImplementation(
    async (_profile: string, call: { kind: string; command?: unknown }) => {
      if (call.kind === "mutate") {
        const command = call.command as { request_id: string; intent: unknown };
        sent.push(command.intent);
        return {
          profile: PROFILE,
          response: { kind: "project_applied", request_id: command.request_id, project },
        };
      }
      return {
        profile: PROFILE,
        response: {
          kind: "task_overview",
          projects: [{ project, open: 3, done: 1, needs_you: 0, running: 0 }],
          counts: { inbox: 0, today: 0, overdue: 0, needs_you: 0, running: 0, upcoming: 0 },
        },
      };
    },
  );
  const { screen } = await editor();
  await expect
    .element(screen.getByRole("button", { name: /Projects/u }))
    .toHaveTextContent("1 project");
  await screen.getByRole("button", { name: /Projects/u }).click();
  const row = screen.getByRole("button", { name: /^Video 42/u });
  await expect.element(row).toHaveTextContent("Active · 1 of 4 done");
  await row.click();
  await expect.element(row).toHaveAttribute("aria-expanded", "true");
  await screen.getByRole("radio", { name: "Paused" }).click();
  await expect
    .poll(() => sent)
    .toEqual([
      {
        kind: "update_project",
        id: project.id,
        expected_revision: "7",
        set: [{ field: "state", value: "paused" }],
      },
    ]);
  await screen.getByRole("button", { name: "Move Video 42 to the Trash" }).click();
  await expect
    .poll(() => sent.at(-1))
    .toEqual({ kind: "trash_project", id: project.id, expected_revision: "7" });
});
