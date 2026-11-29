import { beforeEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { userEvent } from "vitest/browser";
import "$styles/global.css";
import type { ResourceCall_Deserialize } from "$shared/ipc/bindings";
import { resourceTestServer } from "$shared/testing/resources/server";
import { IS_MAC } from "$shared/platform";
import { loadMakeTasksSheet } from "..";

const profile = "01J9ZQ3V6Q4M8Y2K7T5R1N0B3P";
const native = vi.hoisted(() => ({
  resource: null as null | ((profile: string, call: ResourceCall_Deserialize) => Promise<unknown>),
  calls: [] as ResourceCall_Deserialize[],
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    areaCall: async () => ({
      kind: "areas",
      items: [
        {
          space: {
            id: "home",
            name: "Home",
            icon: null,
            color: 0,
            theme: null,
            tabs: 0,
            previews: [],
          },
          settings: {
            space: "home",
            revision: "1",
            rules: {
              text: "",
              start_on_ready: false,
              agent_mode: "ask",
              review_finished: false,
              allow: [],
            },
            connections: { repos: [], folders: [] },
            default_agent: null,
          },
          counts: { needs_you: 0, today: 0, open: 0 },
        },
      ],
    }),
    resourceCall: (owner, call) => {
      native.calls.push(call);
      return native.resource!(owner, call) as never;
    },
  });
});

const { default: MakeTasksSheet } = await loadMakeTasksSheet();
const source = { kind: "agent" as const, task: "01J9ZQ3V6Q4M8Y2K7T5R1N0B3Q", session: "session" };
let server: ReturnType<typeof resourceTestServer>;
const made = () =>
  native.calls.flatMap((call) =>
    call.kind === "mutate" && call.command.intent.kind === "create_tasks"
      ? [call.command.intent]
      : [],
  );

beforeEach(() => {
  native.calls = [];
  server = resourceTestServer(profile);
  native.resource = (owner, call) => server.call(owner, call);
});

test("items arrive checked and editable, and only the kept ones are made at once", async () => {
  const ondone = vi.fn();
  const screen = await render(MakeTasksSheet, {
    props: {
      profile,
      titles: ["Write the intro", "Record b-roll", "Write the intro", "  "],
      source,
      related: [source.task],
      onclose: () => {},
      ondone,
    },
  });
  const first = screen.getByRole("textbox", { name: "Task 1" });
  await expect.element(first).toHaveFocus();
  await expect.element(screen.getByRole("textbox", { name: "Task 3" })).not.toBeInTheDocument();
  await expect.element(screen.getByRole("button", { name: "Make 2 tasks" })).toBeVisible();

  await userEvent.keyboard(" first");
  await screen.getByRole("checkbox", { name: "Include “Record b-roll”" }).click();
  await expect.element(screen.getByRole("button", { name: "Make 1 task" })).toBeVisible();
  await first.click();
  await userEvent.keyboard(IS_MAC ? "{Meta>}{Enter}{/Meta}" : "{Control>}{Enter}{/Control}");
  await vi.waitFor(() => expect(ondone).toHaveBeenCalledWith(1));
  const [intent] = made();
  expect(intent?.drafts.map((draft) => draft.title)).toEqual(["Write the intro first"]);
  expect(intent?.drafts[0]?.related).toEqual([source.task]);
  expect(intent?.source).toEqual(source);
});

test("a refusal keeps the sheet open with the reason; Esc closes it", async () => {
  native.resource = async () => ({ profile, response: { kind: "error", error: "tasks_off" } });
  const onclose = vi.fn();
  const ondone = vi.fn();
  const screen = await render(MakeTasksSheet, {
    props: { profile, titles: ["One"], source, onclose, ondone },
  });
  await screen.getByRole("button", { name: "Make 1 task" }).click();
  await expect.element(screen.getByText("Tasks are turned off")).toBeVisible();
  expect(ondone).not.toHaveBeenCalled();
  await userEvent.keyboard("{Escape}");
  expect(onclose).toHaveBeenCalledOnce();
});

test("nothing to make says so and offers nothing to press", async () => {
  const screen = await render(MakeTasksSheet, {
    props: { profile, titles: [], source, onclose: () => {} },
  });
  await expect.element(screen.getByText("No list items to turn into tasks")).toBeVisible();
  await expect.element(screen.getByRole("button", { name: /Make/u })).toBeDisabled();
});
