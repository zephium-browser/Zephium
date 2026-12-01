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
import DeskList from "../components/DeskList.svelte";

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ tabsBootstrap: async () => {}, tabsOpen: async () => ({}) as never });
});

let projection = 100;
let scene: DeskScene;
const calls: DeskIntentV1[] = [];

async function mount(seeds?: Parameters<typeof deskScene>[0]) {
  scene = deskScene(seeds, [], { space: "space-a" });
  const roster = await scene.call({ kind: "list", after: null, limit: 1 });
  const selected = roster.kind === "listed" ? roster.selected : null;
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
    selected_desk_id: selected,
  });
  desks.follow(JSON.stringify(["profile-a", "space-a"]), "space-a");
  const onSelect = vi.fn();
  const onclose = vi.fn();
  const column = document.createElement("div");
  column.style.cssText = "inline-size:260px";
  document.body.append(column);
  const screen = render(DeskList, { target: column, props: { onSelect, onclose } });
  // Until the list is read the desk in front goes by its Space's name.
  await expect
    .poll(() => !rows().includes("Personal") && rows().length)
    .toBe(Math.min(seeds?.length ?? 6, 7));
  return { screen, onSelect, onclose };
}

const rows = () =>
  [...document.querySelectorAll<HTMLElement>(".rows > li > button")].map(
    (row) => row.getAttribute("aria-label") ?? row.textContent?.trim(),
  );

afterEach(() => {
  desks.follow(null);
  desks.connect(null);
  tabs.dispose();
  calls.length = 0;
  document.body.replaceChildren();
});

test("the current desk leads, every desk shows while few, and a desk opens in place", async () => {
  const { onSelect } = await mount();
  await expect
    .element(page.getByRole("button", { name: "standing desk under 400", exact: true }))
    .toBeVisible();
  expect(rows()).toEqual([
    "Lisbon in March",
    "standing desk under 400",
    "Kitchen",
    "typescript satisfies operator",
    "Taxes 2026",
    "Desk",
  ]);

  await page.getByRole("button", { name: "Lisbon in March", exact: true }).click();
  expect(onSelect.mock.calls.map(([id]) => id)).toEqual(["home"]);
  await page.getByRole("button", { name: "Kitchen", exact: true }).click();
  await expect.poll(() => calls.filter((intent) => intent.kind === "open")).toHaveLength(1);
});

test("past seven desks the rest wait behind Show all", async () => {
  await mount(
    Array.from({ length: 9 }, (_, at) => ({ title: `Desk ${at + 1}`, ago: at * 60_000 })),
  );
  expect(rows()).toHaveLength(7);
  expect(rows().at(-1)).toBe("Show all desks");
  await page.getByRole("button", { name: "Show all desks", exact: true }).click();
  await expect.poll(() => rows().at(-1)).toBe("Show fewer desks");
  expect(rows()).toHaveLength(10);
});

test("a desk's options rename it and give it a look", async () => {
  await mount();
  const kitchen = page.getByRole("button", { name: "Kitchen", exact: true });
  await kitchen.hover();
  await page.getByRole("button", { name: "Options for Kitchen" }).click();
  await expect
    .element(page.getByRole("menuitem", { name: /Archive/ }))
    .toHaveAttribute("aria-disabled", "false");
  await page.getByRole("menuitem", { name: /Glyph and color/ }).click();
  const picker = page.getByRole("group", { name: "Glyph and color of Kitchen" });
  await expect.element(picker).toBeVisible();
  await expect.element(page.getByRole("menu")).not.toBeInTheDocument();
  await expect.poll(() => picker.element().contains(document.activeElement)).toBe(true);
  const glyph = () =>
    kitchen.element().querySelector<HTMLElement>(".space-glyph")?.dataset.spaceHue ?? "";
  const before = glyph();
  const next = before === "3" ? "Color 5" : "Color 4";
  await page.getByRole("radio", { name: next }).click();
  await expect.poll(glyph).toBe(next === "Color 5" ? "4" : "3");
  await userEvent.keyboard("{Escape}");
  await expect.element(picker).not.toBeInTheDocument();
  await expect.element(kitchen).toHaveFocus();

  await kitchen.dblClick();
  await expect.element(page.getByRole("textbox", { name: "Name of this desk" })).toHaveFocus();
});

test("Archive sets a desk aside once native agrees, and a busy desk stays", async () => {
  await mount();
  scene.refuse("archive", "running");
  await page.getByRole("button", { name: "Kitchen", exact: true }).hover();
  await page.getByRole("button", { name: "Options for Kitchen" }).click();
  await page.getByRole("menuitem", { name: /Archive/ }).click();
  await expect.poll(() => calls.filter((intent) => intent.kind === "archive")).toHaveLength(1);
  expect(rows()).toContain("Kitchen");

  await page.getByRole("button", { name: "Kitchen", exact: true }).hover();
  await page.getByRole("button", { name: "Options for Kitchen" }).click();
  await page.getByRole("menuitem", { name: /Archive/ }).click();
  await expect.poll(() => rows().includes("Kitchen")).toBe(false);
  expect(calls.filter((intent) => intent.kind === "archive")).toHaveLength(2);
  expect(desks.archived.map((desk) => desk.name)).toEqual(["Kitchen"]);
});

test("the Desks heading asks for the overview", async () => {
  await mount();
  const { overviewAsked } = await import("$session/desks-overview.svelte");
  const before = overviewAsked();
  await page.getByRole("button", { name: "Desks", exact: true }).click();
  expect(overviewAsked()).toBe(before + 1);
});

test("a rename shows the new name only once native has it, and a refusal keeps the old", async () => {
  await mount();
  const kitchen = page.getByRole("button", { name: "Kitchen", exact: true });
  kitchen.element().focus();
  await userEvent.keyboard("{F2}");
  const field = page.getByRole("textbox", { name: "Name of this desk" });
  await expect.element(field).toHaveFocus();
  await userEvent.keyboard("Kitchen plans{Enter}");
  await expect
    .element(page.getByRole("button", { name: "Kitchen plans", exact: true }))
    .toBeVisible();
  expect(calls.some((intent) => intent.kind === "rename")).toBe(true);

  scene.refuse("rename", "conflict");
  page.getByRole("button", { name: "Kitchen plans", exact: true }).element().focus();
  await userEvent.keyboard("{F2}");
  await userEvent.keyboard("Elsewhere{Enter}");
  await expect.element(page.getByRole("status")).toBeVisible();
  await expect
    .element(page.getByRole("button", { name: "Kitchen plans", exact: true }))
    .toBeVisible();
  expect(page.getByRole("button", { name: "Elsewhere", exact: true }).elements()).toHaveLength(0);
});

test("deleting asks first, Escape keeps the desk, and the plus makes a new one", async () => {
  await mount();
  page.getByRole("button", { name: "Kitchen", exact: true }).element().focus();
  await userEvent.keyboard("{Delete}");
  const question = page.getByRole("group", { name: "Delete “Kitchen”?" });
  await expect.element(question.getByRole("button", { name: "Keep", exact: true })).toHaveFocus();
  await userEvent.keyboard("{Escape}");
  await expect.element(question).not.toBeInTheDocument();
  await expect.element(page.getByRole("button", { name: "Kitchen", exact: true })).toHaveFocus();

  await userEvent.keyboard("{Delete}");
  await question.getByRole("button", { name: "Delete desk", exact: true }).click();
  await expect
    .element(page.getByRole("button", { name: "Kitchen", exact: true }))
    .not.toBeInTheDocument();
  expect(calls.filter((intent) => intent.kind === "delete")).toHaveLength(1);

  await page.getByRole("button", { name: "New desk", exact: true }).click();
  await expect
    .poll(() => calls.filter((intent) => intent.kind === "create"))
    .toEqual([{ kind: "create", title: "" }]);
});

test("a list that cannot be read says so and reads again on Retry", async () => {
  await mount([{ title: "Lisbon in March", ago: 0 }]);
  expect(rows()).toEqual(["Lisbon in March"]);
  scene.refuse("list", "unavailable");
  await desks.refresh();
  await expect.element(page.getByText("Desks unavailable")).toBeVisible();
  const before = calls.filter((intent) => intent.kind === "list").length;
  await page.getByRole("button", { name: "Retry", exact: true }).click();
  await expect.element(page.getByText("Desks unavailable")).not.toBeInTheDocument();
  expect(calls.filter((intent) => intent.kind === "list").length).toBeGreaterThan(before);
});
