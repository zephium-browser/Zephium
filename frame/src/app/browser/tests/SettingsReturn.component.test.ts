import "$styles/global.css";
import { afterEach, beforeAll, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import type { ItemsState, SidebarNodeView, TabView } from "$shared/ipc/bindings";
import { emitNativeEvent } from "$shared/testing/native-events";
import { revision, spaceFixture, tabFixture } from "$shared/testing/fixtures";
import { deskScene } from "$shared/testing/desk-scenes";
import { desks } from "$domain/desks";
import { surface } from "$domain/surface";
import { tabs } from "$domain/tabs";
import { uiCommands } from "$domain/ui-commands";
import Shell from "../Shell.svelte";

vi.mock("$shared/platform", () => ({ IS_MAC: true, IS_WINDOWS: false }));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  const { snapshot } = await import("$shared/testing/home-wire");
  const ok = async () => ({ accepted: true, operation_id: null }) as never;
  return mockBindings({
    homeSnapshot: async () => snapshot([]) as never,
    pagePermissionCardHost: async () => {},
    tabsBootstrap: async () => {},
    tabsActivate: ok,
    sidebarSetHidden: async () => {},
    sidebarPeek: async () => {},
    sidebarSetWidth: async () => {},
    settingGet: async () => null,
    keymapEntries: async () => [],
  });
});

beforeAll(async () => {
  await uiCommands.init();
});
afterEach(() => {
  desks.follow(null);
  desks.connect(null);
  surface.dispose();
  tabs.dispose();
  document.body.replaceChildren();
});

/** What native checks, in the same dispatch, before it puts a page back after Settings. */
function returnAccepted(items: ItemsState): boolean {
  const shell = document.querySelector<HTMLElement>("[data-zephium-active-tab]");
  if (shell?.dataset.zephiumSurface !== "browse") return false;
  if (shell.dataset.zephiumActiveTab !== (items.active ?? "")) return false;
  const active = items.tabs.find((tab) => tab.id === items.active);
  if (!active) return true;
  const rows = [...document.querySelectorAll<HTMLElement>("[data-zephium-tab-id]")].filter(
    (row) => row.dataset.zephiumTabId === active.id,
  );
  if (rows.length !== 1) return false;
  const row = rows[0]!;
  if (row.dataset.zephiumTabUrl !== (active.url ?? "")) return false;
  if (row.dataset.zephiumProjectionRevision !== active.projection_revision) return false;
  if (row.querySelector("[data-zephium-tab-label]")?.textContent !== active.title) return false;
  const address = document.querySelector("[data-zephium-address]");
  if (!(address instanceof HTMLInputElement)) return false;
  const host = active.url ? new URL(active.url).host : "";
  if (address.value !== host) {
    address.value = host;
    address.dispatchEvent(new Event("input", { bubbles: true }));
  }
  if (address.value !== host) return false;
  const newTab = !active.url && !active.loading && (active.content ?? "web") === "web";
  return !!document.querySelector("[data-zephium-new-tab]") === newTab;
}

let projection = 100;

for (const loaded of [false, true])
  for (const active of ["a1", "home"] as const)
    test(`back from Settings, the ${active === "home" ? "desk" : "desk's page"} is put back at once${loaded ? "" : " while the desks still load"}`, async () => {
      const scene = deskScene([{ title: "Lisbon in March", ago: 0 }], [], { space: "space-a" });
      const roster = await scene.call({ kind: "list", after: null, limit: 8 });
      if (roster.kind !== "listed") throw new Error("no desks");
      const [lisbon] = roster.desks.map((desk) => desk.id);
      const all: TabView[] = [
        tabFixture({ id: "home", title: "New Tab", url: null, home: true, desk_id: lisbon }),
        tabFixture({
          id: "a1",
          title: "Flights to Lisbon",
          url: "https://www.flytap.com/",
          desk_id: lisbon,
        }),
        tabFixture({ id: "l1", title: "Hacker News", url: "https://news.ycombinator.com/" }),
      ];
      const nodes: SidebarNodeView[] = all.map((tab) => ({
        id: tab.id,
        parent_id: null,
        section: "today",
        kind: { type: "tab", tab_id: tab.id },
      }));
      const items = (): ItemsState =>
        ({
          projection_revision: revision((projection += 1)),
          profile: { id: "profile-a", name: "Personal", kind: "default" },
          spaces: [spaceFixture("space-a", "Personal")],
          active_space_id: "space-a",
          nodes,
          tabs: all,
          active,
          split_group: null,
          home: true,
          selected_desk_id: lisbon,
        }) as ItemsState;
      desks.connect({ call: (intent) => scene.call(intent) as never });
      await surface.init();
      await tabs.init();
      emitNativeEvent("itemsChanged", items());
      desks.follow(JSON.stringify(["profile-a", "space-a"]), "space-a");
      render(Shell);
      await expect
        .poll(() => document.querySelector(`[data-zephium-tab-id="${active}"]`))
        .not.toBeNull();
      if (loaded)
        await expect.poll(() => document.querySelector(".desks[aria-busy]")).not.toBeNull();

      emitNativeEvent("uiCommand", "browser.settings");
      await expect
        .poll(
          () =>
            document.querySelector<HTMLElement>("[data-zephium-surface]")?.dataset.zephiumSurface,
        )
        .toBe("settings");
      const back = items();
      emitNativeEvent("browserReturn", back);
      expect(returnAccepted(back)).toBe(true);
    });
