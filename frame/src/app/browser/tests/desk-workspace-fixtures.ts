import "$styles/global.css";
import { expect } from "vitest";
import { render } from "vitest-browser-svelte";
import { page, userEvent } from "vitest/browser";
import { tabs } from "$domain/tabs";
import { surface } from "$domain/surface";
import { uiCommands } from "$domain/ui-commands";
import { revision, spaceFixture, tabFixture } from "$shared/testing/fixtures";
import { emitNativeEvent } from "$shared/testing/native-events";
import type { TabView, WorkEnvironmentSnapshot, WorkRuntimeProjection } from "$shared/ipc/bindings";
import Shell from "../Shell.svelte";

export function deskSnapshot(
  title: string,
  browser?: TabView,
  profile = "profile-a",
): WorkEnvironmentSnapshot {
  return {
    version: 1,
    id: "desk",
    profile,
    space: "space-a",
    title,
    lifecycle: "active",
    revision: "1",
    areas: [],
    elements: browser
      ? [{ id: "tab-card", area: null, reference: { kind: "browser", tab: browser.id } }]
      : [],
    view: {
      revision: "1",
      x: 32,
      y: 32,
      zoom_milli: 1000,
      placements: browser ? [{ element: "tab-card", x: 80, y: 100, width: 320, height: 200 }] : [],
    },
  };
}

export function objectiveProjection(profile: string, text: string): WorkRuntimeProjection {
  return {
    version: 1,
    work: {
      id: "objective",
      profile,
      objective: text,
      revision: "1",
      lifecycle: "active",
      objective_author: "user",
      schema_version: 1,
      objective_revision: "1",
      context_revision: "1",
      status: "draft",
      plan: null,
      questions: [],
    },
    executions: [],
    interrupted: [],
    owners: [],
  };
}

export async function initDeskShell() {
  await Promise.all([surface.init(), tabs.init(), uiCommands.init()]);
}

export function projectDesk(
  sequence: number,
  desk: string,
  owner: string,
  space: string,
  openTabs: TabView[] = [],
) {
  const rev = revision(sequence);
  const tab = tabFixture({
    id: "desk-tab",
    url: null,
    home: true,
    desk_id: desk,
    projection_revision: rev,
  });
  emitNativeEvent("itemsChanged", {
    projection_revision: rev,
    profile: { id: owner, name: "Personal", kind: "default" },
    spaces: [spaceFixture(space, "Personal")],
    active_space_id: space,
    selected_desk_id: desk,
    nodes: [],
    tabs: [tab, ...openTabs.map((entry) => ({ ...entry, projection_revision: rev }))],
    active: tab.id,
    split_group: null,
    home: true,
  });
}

export async function mountDesk(snapshot: WorkEnvironmentSnapshot, openTabs: TabView[] = []) {
  await initDeskShell();
  projectDesk(801, snapshot.id, snapshot.profile, snapshot.space, openTabs);
  return render(Shell);
}

type DeskScreen = Awaited<ReturnType<typeof mountDesk>>;

export function agentField(screen: DeskScreen) {
  return screen.getByRole("combobox", { name: "Ask Zephium", exact: true });
}

/** The field's slab in Agent mode: the +, the context chips, the model and the voice. */
export async function agentTools(screen: DeskScreen) {
  const slab = '.dock[data-docked="true"] .bar';
  await expect
    .poll(() => screen.container.querySelector(`${slab} .side .agent-tools`))
    .not.toBeNull();
  return page.elementLocator(screen.container.querySelector<HTMLElement>(slab)!);
}

/** Turns the field to Agent with Tab from an empty field; a field already asking stays so. */
export async function switchToAgent(screen: DeskScreen) {
  const asking = screen.container.querySelector('.field[data-mode="agent"]');
  if (asking) await agentField(screen).click();
  else {
    await screen
      .getByRole("combobox", { name: "Search the web or enter an address", exact: true })
      .click();
    await userEvent.keyboard("{Tab}");
  }
  const field = agentField(screen);
  await expect.element(field).not.toHaveAttribute("readonly");
  await expect.element(field).toBeVisible();
  return field;
}

export function disposeDeskShell() {
  surface.dispose();
  tabs.dispose();
  uiCommands.dispose();
  delete document.documentElement.dataset.theme;
}
