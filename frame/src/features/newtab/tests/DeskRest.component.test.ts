import "$styles/global.css";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { cleanup, render } from "vitest-browser-svelte";
import { page, userEvent } from "vitest/browser";
import DeskRest from "../components/DeskRest.svelte";

const state = vi.hoisted(() => ({
  rows: [] as { id: string; title: string; status: string }[],
  sessions: [] as { profile: string; disposed: boolean }[],
  open: vi.fn(),
  released: vi.fn(),
}));

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({});
});
vi.mock("$domain/tabs", () => ({
  tabs: { profile: () => ({ id: "profile-a", kind: "regular" }) },
}));
vi.mock("$domain/tasks", () => ({
  TaskViewSession: class {
    rows = state.rows;
    entry: { profile: string; disposed: boolean };
    constructor(profile: string) {
      this.entry = { profile, disposed: false };
      state.sessions.push(this.entry);
    }
    start() {}
    dispose() {
      this.entry.disposed = true;
    }
  },
}));
vi.mock("$session/tools.svelte", () => ({ open: state.open }));
vi.mock("$shared/sky", async (original) => ({
  ...(await original<Record<string, unknown>>()),
  releaseSky: state.released,
}));

const props = { width: 1200, height: 800, notch: { height: 52 } };
const row = (id: string, title: string, status = "ready") => ({ id, title, status });

beforeEach(async () => {
  await page.viewport(1280, 800);
  state.rows = [];
  state.sessions = [];
  state.open.mockReset();
  state.released.mockReset();
});

afterEach(cleanup);

test("an empty desk shows the name centred over the time and the date, as the new tab does", async () => {
  const screen = await render(DeskRest, props);
  const mark = screen.container.querySelector<SVGElement>("svg.mark")!;
  expect(mark.getAttribute("aria-label")).toBe("Zephium");
  const name = mark.getBoundingClientRect();
  const rest = screen.container.querySelector<HTMLElement>(".rest")!.getBoundingClientRect();
  expect(Math.abs(name.left - rest.left + name.width / 2 - props.width / 2)).toBeLessThan(1);
  expect(name.width).toBeGreaterThanOrEqual(260);
  const time = screen.container.querySelector("time")!;
  expect(time.textContent).toMatch(/\d/u);
  expect(time.getBoundingClientRect().top).toBeGreaterThan(name.bottom);
  expect(screen.container.querySelector(".date")?.textContent).toMatch(/\w/u);
  expect(screen.container.querySelector(".tasks")).toBeNull();
  expect(screen.container.querySelector("canvas.sky-print")).not.toBeNull();
});

test("today's open tasks stand under the time, three by name, and open Tasks", async () => {
  state.rows = [
    row("1", "Book the flights"),
    row("2", "Call the bank"),
    row("3", "Done already", "done"),
    row("4", "Send the deck"),
    row("5", "Water the plants"),
    row("6", "Renew the passport"),
  ];
  const screen = await render(DeskRest, props);
  const line = screen.getByLabelText("Today's tasks", { exact: true });
  for (const title of ["Book the flights", "Call the bank", "Send the deck"])
    await expect.element(line.getByRole("button", { name: title })).toBeVisible();
  expect(line.element().textContent).not.toContain("Done already");
  await expect.element(line.getByRole("button", { name: "2 more" })).toBeVisible();
  await userEvent.click(line.getByRole("button", { name: "Call the bank" }));
  expect(state.open).toHaveBeenCalledWith("tasks", expect.anything());
});

test("a private window reads no tasks, and leaving the desk lets the sky and the tasks go", async () => {
  state.rows = [row("1", "Book the flights")];
  const quiet = await render(DeskRest, { ...props, incognito: true });
  expect(quiet.container.querySelector(".tasks")).toBeNull();
  expect(state.sessions).toHaveLength(0);
  quiet.unmount();
  expect(state.released).toHaveBeenCalledTimes(1);

  const screen = await render(DeskRest, props);
  await expect.poll(() => state.sessions.length).toBe(1);
  screen.unmount();
  expect(state.sessions[0]!.disposed).toBe(true);
  expect(state.released).toHaveBeenCalledTimes(2);
});
