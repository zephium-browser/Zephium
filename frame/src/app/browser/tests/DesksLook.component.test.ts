import { afterEach, expect, test, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import "$styles/global.css";
import type { DeskAgents } from "$domain/desk-agents";
import { emitNativeEvent } from "$shared/testing/native-events";
import { revision, spaceFixture, tabFixture } from "$shared/testing/fixtures";
import { deskScene, type DeskScene } from "$shared/testing/desk-scenes";
import { desks } from "$domain/desks";
import { threads } from "$domain/home";
import { tabs } from "$domain/tabs";
import { deskToast } from "$session/desk-toast.svelte";
import DesksLook from "./DesksLook.svelte";

const agents = vi.hoisted(() => ({ value: null as unknown }));
vi.mock("$domain/desk-agents", () => ({
  deskAgents: {
    get current() {
      return agents.value;
    },
  },
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    tabsBootstrap: async () => {},
    chromeModal: async () => {},
    searchShortcutDefaults: async () => [],
    settingGet: async () => null,
    newtabSearchContext: async () => ({
      window_id: "window",
      profile_id: "profile-a",
      space_id: "space-a",
      session_id: "newtab:tab:1",
      request_id: "",
    }),
    newtabSearch: async () => true,
    newtabCancel: async () => true,
  });
});

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;
const SIX = [
  {
    title: "Lisbon in March",
    requests: ["flights to lisbon march", "alfama apartments", "lisbon tram 28 times"],
    hosts: ["flytap.com", "skyscanner.net", "airbnb.com", "booking.com", "visitlisboa.com"],
    ago: 4 * MINUTE,
  },
  {
    requests: ["standing desk under 400", "flexispot e7 review"],
    hosts: ["flexispot.com", "rtings.com", "reddit.com"],
    ago: 2 * HOUR,
  },
  {
    title: "Kitchen",
    requests: ["induction hob 60cm", "bosch serie 6 hob", "brushed brass kitchen tap"],
    hosts: ["bosch-home.com", "which.co.uk", "johnlewis.com", "ikea.com"],
    ago: 26 * HOUR,
  },
  {
    requests: ["typescript satisfies operator"],
    hosts: ["typescriptlang.org", "stackoverflow.com"],
    ago: 3 * DAY,
  },
  {
    title: "Taxes 2026",
    requests: ["home office deduction", "self assessment deadline"],
    hosts: ["gov.uk", "which.co.uk"],
    ago: 15 * DAY,
  },
  { title: "Garden shed", ago: 38 * DAY },
];

let projection = 900;
let scene: DeskScene;
let stop = () => {};

async function mount(seeds: typeof SIX, look: "overview" | "picker" | "suggest") {
  scene = deskScene(seeds, [], { space: "space-a", threads: true });
  const roster = await scene.call({ kind: "list", after: null, limit: 8 });
  if (roster.kind !== "listed") throw new Error("no desks");
  desks.connect({ call: (intent) => scene.call(intent) as never });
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
    selected_desk_id: roster.selected,
  });
  desks.follow(JSON.stringify(["profile-a", "space-a"]), "space-a");
  await expect.poll(() => desks.ready && desks.listed.length).toBe(seeds.length);
  await page.viewport(1280, 800);
  document.body.style.cssText = "margin:0;block-size:800px";
  render(DesksLook, { scene: look });
  return roster.desks.map((desk) => desk.id);
}

const shot = (name: string) =>
  page.screenshot({ path: `../../../../../target/look/round-d/${name}.png` });
const settle = () => new Promise((resolve) => setTimeout(resolve, 600));

afterEach(() => {
  stop();
  threads.follow(null);
  desks.moving = null;
  desks.follow(null);
  desks.connect(null);
  tabs.dispose();
  deskToast.dismiss();
  agents.value = null;
  document.body.replaceChildren();
  delete document.documentElement.dataset.theme;
});

for (const theme of ["light", "dark"] as const) {
  test(`the overview with six desks, ${theme}`, async () => {
    document.documentElement.dataset.theme = theme;
    const ids = await mount(SIX, "overview");
    agents.value = {
      requests: [],
      elsewhere: [
        { desk: ids[1], working: true, waiting: false },
        { desk: ids[2], working: false, waiting: true },
      ],
    } as unknown as DeskAgents;
    await expect.element(page.getByRole("dialog", { name: "Desks" })).toBeVisible();
    await expect.poll(() => document.querySelectorAll(".grid .card.lead").length).toBe(5);
    await userEvent.keyboard("{ArrowRight}{ArrowRight}");
    await settle();
    await shot(`overview-${theme}`);
  });

  test(`archived desks and restore, ${theme}`, async () => {
    document.documentElement.dataset.theme = theme;
    const ids = await mount(SIX, "overview");
    await desks.archive(ids[4]!);
    await desks.archive(ids[5]!);
    await expect.element(page.getByRole("region", { name: "Archived" })).toBeVisible();
    await expect.poll(() => document.querySelectorAll(".grid .card.lead").length).toBe(4);
    await desks.restore(ids[4]!);
    deskToast.say("Taxes 2026 is back.");
    await desks.archive(ids[4]!);
    deskToast.say("Archived Taxes 2026.", async () => true);
    document.querySelector<HTMLElement>(".archived")?.scrollIntoView({ block: "end" });
    await page.getByRole("button", { name: "Restore Taxes 2026" }).hover();
    await settle();
    await shot(`archived-${theme}`);
  });

  test(`the move picker, ${theme}`, async () => {
    document.documentElement.dataset.theme = theme;
    const ids = await mount(SIX, "picker");
    desks.askMove({
      from: ids[0]!,
      items: [{ kind: "moment", moment: "m" }],
      label: "alfama apartments",
      at: { x: 560, y: 250 },
    });
    await expect.element(page.getByRole("combobox", { name: "Find a desk" })).toHaveFocus();
    await userEvent.keyboard("{ArrowDown}");
    await settle();
    await shot(`move-picker-${theme}`);
  });

  test(`the suggest chip under the field, ${theme}`, async () => {
    document.documentElement.dataset.theme = theme;
    await mount(
      [
        {
          title: "Kitchen",
          requests: ["cheap flights lisbon march", "induction hob 60cm"],
          hosts: [],
          ago: 0,
        },
        ...SIX.filter((one) => one.title !== "Kitchen"),
      ],
      "suggest",
    );
    stop = threads.follow(desks.current!.id);
    await expect.element(page.getByText("Belongs to Lisbon in March?")).toBeVisible();
    await settle();
    await shot(`suggest-chip-${theme}`);
  });
}
