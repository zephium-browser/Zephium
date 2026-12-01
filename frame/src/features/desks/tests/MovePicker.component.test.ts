import { afterEach, expect, test, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import "$styles/global.css";
import type { DeskIntentV1 } from "$shared/ipc/bindings";
import { emitNativeEvent } from "$shared/testing/native-events";
import { revision, spaceFixture, tabFixture } from "$shared/testing/fixtures";
import { deskScene, type DeskScene } from "$shared/testing/desk-scenes";
import { desks } from "$domain/desks";
import { tabs } from "$domain/tabs";
import { deskToast } from "$session/desk-toast.svelte";
import DeskToast from "../components/DeskToast.svelte";
import MovePicker from "../components/MovePicker.svelte";

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ tabsBootstrap: async () => {} });
});

let projection = 400;
let scene: DeskScene;
const calls: DeskIntentV1[] = [];
const SEEDS = [
  { title: "Lisbon in March", requests: ["flights to lisbon march"], ago: 0 },
  { title: "Kitchen", requests: ["induction hob 60cm"], ago: 60_000 },
  { title: "Taxes 2026", requests: ["home office deduction"], ago: 120_000 },
];

async function mount() {
  scene = deskScene(SEEDS, [], { space: "space-a", threads: true });
  const roster = await scene.call({ kind: "list", after: null, limit: 1 });
  desks.connect({
    call: async (intent) => {
      calls.push(intent);
      return scene.call(intent) as never;
    },
  });
  await tabs.init();
  emitNativeEvent("itemsChanged", {
    projection_revision: revision((projection += 1)),
    profile: { id: "profile-a", name: "Personal", kind: "default" },
    spaces: [spaceFixture("space-a", "Personal")],
    active_space_id: "space-a",
    nodes: [],
    tabs: [tabFixture({ id: "home", title: "New Tab", url: null, home: true })],
    active: "home",
    split_group: null,
    home: true,
    selected_desk_id: roster.kind === "listed" ? roster.selected : null,
  });
  desks.follow(JSON.stringify(["profile-a", "space-a"]), "space-a");
  await expect.poll(() => desks.ready && desks.listed.length).toBe(3);
  await page.viewport(900, 600);
  render(MovePicker);
  render(DeskToast, { floating: true });
  const from = desks.current!.id;
  desks.askMove({
    from,
    items: [{ kind: "thread", thread: "thread-0-0" }],
    label: "flights to lisbon march",
    at: { x: 200, y: 120 },
  });
  await expect
    .element(page.getByRole("dialog", { name: "Move flights to lisbon march to a desk" }))
    .toBeVisible();
  return from;
}

const options = () =>
  [...document.querySelectorAll('[role="option"]')].map((one) => one.textContent?.trim());
const moves = () => calls.filter((intent) => intent.kind === "move");

afterEach(() => {
  desks.moving = null;
  desks.follow(null);
  desks.connect(null);
  tabs.dispose();
  deskToast.dismiss();
  calls.length = 0;
  document.body.replaceChildren();
});

test("offers every other desk and a new one, filters as typed and moves on Return", async () => {
  const from = await mount();
  expect(options()).toEqual(["Kitchen", "Taxes 2026", "Move to new desk"]);
  await expect.element(page.getByRole("combobox", { name: "Find a desk" })).toHaveFocus();
  await userEvent.keyboard("tax");
  await expect.poll(options).toEqual(["Taxes 2026", "New desk “tax”"]);
  await userEvent.keyboard("{Enter}");
  await expect.poll(() => desks.moving).toBeNull();
  const taxes = desks.listed.find((desk) => desk.name === "Taxes 2026")!.id;
  expect(moves()).toEqual([
    expect.objectContaining({
      from,
      to: { kind: "desk", id: taxes },
      items: [{ kind: "thread", thread: "thread-0-0" }],
    }),
  ]);
  await expect.element(page.getByRole("status")).toHaveTextContent("Moved to Taxes 2026.");

  await page.getByRole("button", { name: "Undo" }).click();
  await expect.poll(moves).toHaveLength(2);
  expect(moves()[1]).toMatchObject({ from: taxes, to: { kind: "desk", id: from } });
  await expect.element(page.getByRole("status")).not.toBeInTheDocument();
});

test("words no desk has move the thread to a new desk of that name", async () => {
  await mount();
  await userEvent.keyboard("Trip planning{ArrowDown}{Enter}");
  await expect.poll(() => desks.moving).toBeNull();
  expect(moves()[0]).toMatchObject({ to: { kind: "new", title: "Trip planning" } });
  await expect.poll(() => desks.listed.some((desk) => desk.name === "Trip planning")).toBe(true);
});

test("a refused move keeps the picker open and says why; nothing moved", async () => {
  await mount();
  scene.refuse("move", "running");
  await userEvent.keyboard("{Enter}");
  await expect
    .element(page.getByText("Something there is still working, so it stays where it is."))
    .toBeVisible();
  expect(desks.moving).not.toBeNull();
  expect(deskToast.current).toBeNull();

  scene.refuse("move", "capacity");
  await userEvent.keyboard("{Enter}");
  await expect.element(page.getByText("That desk is full, so nothing moved.")).toBeVisible();
});

test("Escape closes it without asking native", async () => {
  await mount();
  await userEvent.keyboard("{Escape}");
  await expect.poll(() => desks.moving).toBeNull();
  expect(moves()).toHaveLength(0);
});

test("a click elsewhere closes it without asking native", async () => {
  await mount();
  await userEvent.click(document.body, { position: { x: 800, y: 560 } });
  await expect.poll(() => desks.moving).toBeNull();
  expect(moves()).toHaveLength(0);
});

test("it stays inside the window near an edge", async () => {
  await mount();
  desks.askMove({ ...desks.moving!, at: { x: 880, y: 590 } });
  await expect
    .poll(() => {
      const box = document.querySelector(".move")!.getBoundingClientRect();
      return box.right <= 900 && box.bottom <= 600 && box.left >= 0 && box.top >= 0;
    })
    .toBe(true);
});
