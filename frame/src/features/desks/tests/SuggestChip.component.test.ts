import { afterEach, expect, test, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import "$styles/global.css";
import type { DeskIntentV1 } from "$shared/ipc/bindings";
import { emitNativeEvent } from "$shared/testing/native-events";
import { revision, spaceFixture, tabFixture } from "$shared/testing/fixtures";
import { deskScene, type DeskScene } from "$shared/testing/desk-scenes";
import { desks } from "$domain/desks";
import { threads } from "$domain/home";
import { tabs } from "$domain/tabs";
import { deskToast } from "$session/desk-toast.svelte";
import SuggestChip from "../components/SuggestChip.svelte";

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ tabsBootstrap: async () => {} });
});

let projection = 500;
let scene: DeskScene;
const calls: DeskIntentV1[] = [];
let stop = () => {};

async function mount(front: string[], other: string[] = ["flights lisbon march"]) {
  scene = deskScene(
    [
      { title: "Kitchen", requests: front, ago: 0 },
      { title: "Trip to Lisbon", requests: other, ago: 3_600_000 },
      { title: "Taxes 2026", requests: ["home office deduction"], ago: 7_200_000 },
    ],
    [],
    { space: "space-a", threads: true },
  );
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
  stop = threads.follow(desks.current!.id);
  await expect.poll(() => threads.native(desks.current!.id)).not.toBeNull();
  render(SuggestChip);
}

afterEach(() => {
  stop();
  threads.follow(null);
  desks.follow(null);
  desks.connect(null);
  tabs.dispose();
  deskToast.dismiss();
  calls.length = 0;
  document.body.replaceChildren();
});

const moves = () => calls.filter((intent) => intent.kind === "move");

test("a fresh search that follows another desk asks once, and moves only when told", async () => {
  await mount(["cheap flights lisbon march", "induction hob 60cm"]);
  await expect.element(page.getByText("Belongs to Trip to Lisbon?")).toBeVisible();
  expect(moves()).toHaveLength(0);
  await page.getByRole("button", { name: "Move" }).click();
  await expect.poll(moves).toHaveLength(1);
  const trip = desks.listed.find((desk) => desk.name === "Trip to Lisbon")!.id;
  expect(moves()[0]).toMatchObject({
    to: { kind: "desk", id: trip },
    items: [{ kind: "moment", moment: expect.stringMatching(/^moment-\d+-0-0$/u) }],
  });
  await expect.element(page.getByText("Belongs to Trip to Lisbon?")).not.toBeInTheDocument();
  expect(deskToast.current?.text).toBe("Moved to Trip to Lisbon.");
});

test("Not now puts it away without asking native", async () => {
  await mount(["cheap flights lisbon march", "induction hob 60cm"]);
  await page.getByRole("button", { name: "Not now" }).click();
  await expect.element(page.getByText("Belongs to Trip to Lisbon?")).not.toBeInTheDocument();
  expect(moves()).toHaveLength(0);
});

test("a search that follows this desk, or two desks at once, asks nothing", async () => {
  await mount(["cheap flights lisbon march", "lisbon march flights"]);
  await new Promise((resolve) => setTimeout(resolve, 300));
  expect(document.querySelector(".suggest")).toBeNull();
});

test("a refused move says why in place and moves nothing", async () => {
  await mount(["cheap flights lisbon march", "induction hob 60cm"]);
  scene.refuse("move", "running");
  await page.getByRole("button", { name: "Move" }).click();
  await expect
    .element(page.getByText("Something there is still working, so it stays where it is."))
    .toBeVisible();
  expect(deskToast.current).toBeNull();
});
