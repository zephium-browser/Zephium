import { afterEach, expect, test, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import "$styles/global.css";
import type { DeskIntentV1 } from "$shared/ipc/bindings";
import { emitNativeEvent } from "$shared/testing/native-events";
import { revision, spaceFixture, tabFixture } from "$shared/testing/fixtures";
import { deskScene, SIX, type DeskScene } from "$shared/testing/desk-scenes";
import { desks } from "$domain/desks";
import { tabs } from "$domain/tabs";
import { deskToast } from "$session/desk-toast.svelte";
import DesksOverview from "../components/DesksOverview.svelte";

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ tabsBootstrap: async () => {}, chromeModal: async () => {} });
});

let projection = 300;
let scene: DeskScene;
const calls: DeskIntentV1[] = [];

async function mount(seeds: Parameters<typeof deskScene>[0] = SIX) {
  scene = deskScene(seeds, [], { space: "space-a", threads: true });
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
  // A desk left empty and unnamed is not saved work: it is not listed.
  const saved = seeds.filter(
    (seed) => seed.title || seed.searches || seed.pages || seed.requests?.length,
  );
  await expect.poll(() => desks.ready && desks.listed.length).toBe(saved.length);
  await page.viewport(1200, 800);
  const onclose = vi.fn();
  const screen = render(DesksOverview, { bounds: new DOMRect(0, 0, 1200, 800), onclose });
  await expect.element(page.getByRole("dialog", { name: "Desks" })).toBeVisible();
  return { screen, onclose };
}

const names = () =>
  [...document.querySelectorAll<HTMLElement>(".grid .tile .name")].map((one) => one.textContent);
const selected = () =>
  document.querySelector<HTMLElement>('.grid [aria-selected="true"] .name')?.textContent;
const field = () => page.getByRole("combobox", { name: "Find a desk" });

afterEach(() => {
  desks.follow(null);
  desks.connect(null);
  tabs.dispose();
  deskToast.dismiss();
  calls.length = 0;
  document.body.replaceChildren();
  document.documentElement.dir = "";
});

test("every desk stands as a card drawn from its own threads, the one in front first", async () => {
  await mount();
  expect(names()).toEqual([
    "Lisbon in March",
    "standing desk under 400",
    "Kitchen",
    "typescript satisfies operator",
    "Taxes 2026",
  ]);
  await expect.element(page.getByText("5 desks")).toBeVisible();
  await expect.element(field()).toHaveFocus();
  await expect.poll(() => document.querySelectorAll(".grid .card.lead").length).toBe(5);
  expect(document.querySelectorAll(".grid .field")).toHaveLength(0);
  expect(calls.filter((intent) => intent.kind === "desk_threads")).toHaveLength(5);
  expect(document.querySelector(".grid .tile")?.textContent).toContain("Open now");
});

test("a desk holding only kept pages draws them; one whose pages no tab shows says how many", async () => {
  await mount([
    { title: "Reading", pages: 2, searches: 0, ago: 0 },
    { title: "Filed away", pages: 3, searches: 0, ago: 60_000 },
    { title: "Empty", ago: 120_000 },
  ]);
  const reading = desks.listed.find((desk) => desk.name === "Reading")!;
  emitNativeEvent("itemsChanged", {
    projection_revision: revision((projection += 1)),
    profile: { id: "profile-a", name: "Personal", kind: "default" },
    spaces: [spaceFixture("space-a", "Personal")],
    active_space_id: "space-a",
    nodes: [],
    tabs: [
      tabFixture({ id: "home", title: "New Tab", url: null, home: true }),
      tabFixture({
        id: "p1",
        title: "Essay",
        url: "https://essays.example/one",
        desk_id: reading.id,
      }),
      tabFixture({ id: "p2", title: "Notes", url: "https://notes.example/", desk_id: reading.id }),
    ],
    active: "home",
    split_group: null,
    home: true,
    selected_desk_id: reading.id,
  });
  const tile = (name: string) =>
    [...document.querySelectorAll<HTMLElement>(".grid .tile")].find(
      (one) => one.querySelector(".name")?.textContent === name,
    )!;
  await expect
    .poll(() => tile("Reading").querySelector(".card.lead .title")?.textContent)
    .toBe("Notes");
  expect(tile("Reading").querySelectorAll(".card.small")).toHaveLength(1);
  expect(tile("Reading").querySelector(".field")).toBeNull();
  await expect.poll(() => tile("Filed away").querySelector(".field")?.textContent).toBe("3 pages");
  expect(tile("Empty").querySelector(".field")?.textContent).toBe("Nothing here yet");
});

test("typing filters, Escape clears before it closes, and words no desk has offer a new one", async () => {
  const { onclose } = await mount();
  await userEvent.keyboard("kitch");
  await expect.poll(names).toEqual(["Kitchen"]);
  expect(selected()).toBe("Kitchen");
  await userEvent.keyboard("{Escape}");
  await expect.poll(names).toHaveLength(5);
  expect(onclose).not.toHaveBeenCalled();

  await userEvent.keyboard("Garden shed");
  await expect.element(page.getByText("No desk matches “Garden shed”.")).toBeVisible();
  await expect.element(page.getByRole("button", { name: "New desk “Garden shed”" })).toBeVisible();
  await userEvent.keyboard("{Enter}");
  await expect.poll(() => onclose.mock.calls.length, { timeout: 2000 }).toBe(1);
  expect(calls.find((intent) => intent.kind === "create")).toMatchObject({ title: "Garden shed" });
});

test("arrows walk the grid by rows and columns, Return opens the desk and closes", async () => {
  const { onclose } = await mount();
  await expect.poll(selected).toBe("Lisbon in March");
  await userEvent.keyboard("{ArrowRight}");
  expect(selected()).toBe("standing desk under 400");
  await userEvent.keyboard("{ArrowDown}");
  const columns = getComputedStyle(document.querySelector(".grid")!)
    .gridTemplateColumns.split(" ")
    .filter(Boolean).length;
  expect(selected()).toBe(names()[Math.min(1 + columns, names().length - 1)]);
  await userEvent.keyboard("{ArrowUp}{ArrowLeft}{ArrowLeft}");
  expect(selected()).toBe("Lisbon in March");
  await userEvent.keyboard("{ArrowRight}{ArrowRight}{Enter}");
  await expect.poll(() => onclose.mock.calls.length, { timeout: 2000 }).toBe(1);
  expect(calls.find((intent) => intent.kind === "open")).toMatchObject({ id: desks.current?.id });
  expect(desks.current?.name).toBe("Kitchen");
});

test("right to left, the left arrow moves on", async () => {
  document.documentElement.dir = "rtl";
  await mount();
  await expect.poll(selected).toBe("Lisbon in March");
  await userEvent.keyboard("{ArrowLeft}");
  expect(selected()).toBe("standing desk under 400");
  await userEvent.keyboard("{ArrowRight}");
  expect(selected()).toBe("Lisbon in March");
  const [first, second] = [...document.querySelectorAll(".grid .tile")].map(
    (tile) => tile.getBoundingClientRect().left,
  );
  expect(second!).toBeLessThan(first!);
});

test("archiving sets a desk aside under Archived with one-action restore; a busy desk stays", async () => {
  await mount();
  scene.refuse("archive", "running");
  const options = page.getByRole("button", { name: "Options for Kitchen" });
  await options.click();
  await page.getByRole("menuitem", { name: "Archive" }).click();
  await expect
    .element(
      page.getByText("Kitchen has work running. It can be archived once that work finishes."),
    )
    .toBeVisible();
  expect(names()).toContain("Kitchen");

  await options.click();
  await page.getByRole("menuitem", { name: "Archive" }).click();
  await expect.poll(() => names().includes("Kitchen")).toBe(false);
  const archived = page.getByRole("region", { name: "Archived" });
  await expect.element(archived.getByText("Kitchen")).toBeVisible();
  expect(deskToast.current?.text).toBe("Archived Kitchen.");

  await page.getByRole("button", { name: "Restore Kitchen" }).click();
  await expect.poll(() => names().includes("Kitchen")).toBe(true);
  await expect.element(archived).not.toBeInTheDocument();
  expect(calls.filter((intent) => intent.kind === "restore")).toHaveLength(1);
});

test("archived desks are found by name and Return brings one back to the front", async () => {
  const { onclose } = await mount();
  await desks.archive(desks.listed.find((desk) => desk.name === "Taxes 2026")!.id);
  await userEvent.keyboard("taxes");
  await expect.poll(names).toEqual([]);
  await expect
    .element(page.getByRole("region", { name: "Archived" }).getByText("Taxes 2026"))
    .toBeVisible();
  await userEvent.keyboard("{Enter}");
  await expect.poll(() => onclose.mock.calls.length, { timeout: 2000 }).toBe(1);
  expect(desks.current?.name).toBe("Taxes 2026");
  expect(desks.archived).toHaveLength(0);
});

test("merging lands a desk on another, archives the first and never deletes it", async () => {
  await mount();
  await page.getByRole("button", { name: "Options for Kitchen" }).click();
  await page.getByRole("menuitem", { name: "Merge into" }).click();
  await page.getByRole("menuitem", { name: "Taxes 2026" }).click();
  await expect.poll(() => names().includes("Kitchen")).toBe(false);
  expect(calls.find((intent) => intent.kind === "merge")).toBeTruthy();
  expect(calls.some((intent) => intent.kind === "delete")).toBe(false);
  expect(desks.archived.map((desk) => desk.name)).toEqual(["Kitchen"]);
  expect(deskToast.current?.text).toBe("Merged into Taxes 2026. The first desk is archived.");
});

test("a merge refused for running work changes nothing and says why", async () => {
  await mount();
  scene.refuse("merge", "running");
  await page.getByRole("button", { name: "Options for Kitchen" }).click();
  await page.getByRole("menuitem", { name: "Merge into" }).click();
  await page.getByRole("menuitem", { name: "Taxes 2026" }).click();
  await expect
    .element(page.getByText("Something there is still working, so it stays where it is."))
    .toBeVisible();
  expect(names()).toContain("Kitchen");
  expect(desks.archived).toHaveLength(0);
});

test("no desks yet says what a desk is and offers the first", async () => {
  await mount([]);
  await expect.element(page.getByRole("heading", { name: "No desks yet" })).toBeVisible();
  await expect.element(page.getByText("0 desks")).toBeVisible();
});

test("a very long name keeps to one line and its tile keeps its size", async () => {
  const long = "A very long desk name about planning the whole kitchen renovation ".repeat(4);
  await mount([{ title: long.trim(), ago: 0 }, ...SIX.slice(1)]);
  const [first, second] = [...document.querySelectorAll<HTMLElement>(".grid .tile")];
  const name = first!.querySelector<HTMLElement>(".name")!;
  expect(name.scrollWidth).toBeGreaterThan(name.clientWidth);
  expect(first!.getBoundingClientRect().width).toBeCloseTo(second!.getBoundingClientRect().width);
  expect(first!.getBoundingClientRect().height).toBeCloseTo(second!.getBoundingClientRect().height);
});

test("F2 renames in place through native", async () => {
  await mount();
  await userEvent.keyboard("{ArrowRight}{ArrowRight}{F2}");
  const rename = page.getByRole("textbox", { name: "Name of this desk" });
  await expect.element(rename).toHaveFocus();
  await userEvent.keyboard("{Control>}a{/Control}{Meta>}a{/Meta}Kitchen plans{Enter}");
  await expect.poll(names).toContain("Kitchen plans");
  expect(calls.some((intent) => intent.kind === "rename")).toBe(true);
});
