import { afterEach, expect, test, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import { flushSync } from "svelte";
import "$styles/global.css";
import type { ItemsState, SidebarNodeView } from "$shared/ipc/bindings";
import { emitNativeEvent } from "$shared/testing/native-events";
import { revision, spaceFixture, tabFixture } from "$shared/testing/fixtures";
import { tabs } from "$domain/tabs";
import { uiCommands } from "$domain/ui-commands";
import SidebarBody from "../components/SidebarBody.svelte";
import { sidebarTree } from "../lib/sidebar-model";
import * as requests from "../lib/space-requests.svelte";

const native = vi.hoisted(() => ({
  open: vi.fn(),
  close: vi.fn(),
  switchTo: vi.fn(),
  step: vi.fn(),
  create: vi.fn(),
  update: vi.fn(),
  remove: vi.fn(),
  reorder: vi.fn(),
  setEssential: vi.fn(),
  leaveSplit: vi.fn(),
  dragOver: vi.fn(),
}));

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  const ok = async () => ({ accepted: true, operation_id: null });
  return mockBindings({
    tabsBootstrap: async () => {},
    tabsOpen: native.open.mockImplementation(ok),
    tabsClose: native.close.mockImplementation(ok),
    spacesSwitch: native.switchTo.mockImplementation(ok),
    spacesStep: native.step.mockImplementation(ok),
    spacesCreate: native.create.mockImplementation(ok),
    spacesUpdate: native.update.mockImplementation(ok),
    spacesDelete: native.remove.mockImplementation(ok),
    spacesReorder: native.reorder.mockImplementation(ok),
    tabsSetEssential: native.setEssential.mockImplementation(ok),
    tabsLeaveSplit: native.leaveSplit.mockImplementation(ok),
    tabDragOver: native.dragOver.mockImplementation(async () => undefined),
    keymapEntries: async () => [],
  });
});

const HOME = spaceFixture("home", "Home", {
  icon: { kind: "symbol", index: 2 },
  color: 1,
  tabs: 2,
});
const STUDIO = spaceFixture("studio", "Studio", {
  icon: { kind: "emoji", text: "🎨" },
  color: 4,
  theme: { kind: "preset", id: "nord" },
  tabs: 3,
});

let projection = 100;
function project(state: Partial<ItemsState>) {
  const open = [tabFixture({ id: "a", title: "Alpha" }), tabFixture({ id: "b", title: "Beta" })];
  const node = (id: string): SidebarNodeView => ({
    id,
    parent_id: null,
    section: "today",
    kind: { type: "tab", tab_id: id },
  });
  emitNativeEvent("itemsChanged", {
    projection_revision: revision((projection += 1)),
    profile: { id: "p", name: "Personal", kind: "default" },
    spaces: [HOME, STUDIO],
    active_space_id: "home",
    nodes: open.map((tab) => node(tab.id)),
    tabs: open,
    active: "a",
    split_group: null,
    ...state,
  });
}

async function mount(empty = false) {
  await page.viewport(420, 760);
  await tabs.init();
  await uiCommands.init();
  project(empty ? { nodes: [], tabs: [], active: null } : {});
  const tree = sidebarTree(tabs.sidebarNodes(), tabs.tabs());
  return render(SidebarBody, {
    pinned: tree.pinned,
    today: tree.today,
    splitting: false,
    onSelect: () => {},
  });
}

afterEach(() => {
  tabs.dispose();
  uiCommands.dispose();
  vi.clearAllMocks();
});

test("the row names the space and its plus opens a tab, with no pager beside them", async () => {
  const screen = await mount();
  const chip = screen.getByRole("button", { name: "Spaces — Home" });
  await expect.element(chip).toBeVisible();
  // Hover can preload the closed switcher before the plus is pressed.
  await chip.hover();
  await expect.poll(() => screen.container.querySelector(".switcher")).not.toBeNull();
  await screen.getByRole("button", { name: "New tab", exact: true }).click();
  expect(native.open).toHaveBeenCalledOnce();
  expect(screen.container.querySelector(".space-dots, .space-dot")).toBeNull();
  await expect.element(chip).toHaveAttribute("aria-expanded", "false");
  expect(screen.container.querySelectorAll(".space-bar button:not([inert] *)")).toHaveLength(2);
});

test("middle-click opens a tab only on the empty list background", async () => {
  const screen = await mount();
  screen.container.style.cssText = "display:flex;flex-direction:column;block-size:480px";
  const background = screen.container.querySelector<HTMLElement>(".tab-scroller")!;
  const position = { x: 24, y: background.clientHeight - 20 };

  await userEvent.click(background, { position });
  expect(native.open).not.toHaveBeenCalled();
  await userEvent.click(background, { button: "middle", position });
  expect(native.open).toHaveBeenCalledOnce();

  const row = screen.getByRole("button", { name: "Alpha", exact: true });
  await userEvent.click(row, { button: "middle" });
  expect(native.close).toHaveBeenCalledExactlyOnceWith("a");
  expect(native.open).toHaveBeenCalledOnce();

  // A press on a row may end on the scroller; that is not a background click.
  row.element().dispatchEvent(new MouseEvent("mousedown", { button: 1, bubbles: true }));
  background.dispatchEvent(new MouseEvent("mouseup", { button: 1, bubbles: true }));
  background.dispatchEvent(new MouseEvent("auxclick", { button: 1, bubbles: true }));
  expect(native.open).toHaveBeenCalledOnce();

  const press = new MouseEvent("mousedown", { button: 1, bubbles: true, cancelable: true });
  background.dispatchEvent(press);
  expect(press.defaultPrevented).toBe(true);
});

test("releasing over a row does not open a tab even when auxclick targets the background", async () => {
  const screen = await mount();
  const background = screen.container.querySelector<HTMLElement>(".tab-scroller")!;
  const row = screen.getByRole("button", { name: "Alpha", exact: true }).element();

  background.dispatchEvent(new MouseEvent("mousedown", { button: 1, bubbles: true }));
  row.dispatchEvent(new MouseEvent("mouseup", { button: 1, bubbles: true }));
  background.dispatchEvent(new MouseEvent("auxclick", { button: 1, bubbles: true }));
  expect(native.open).not.toHaveBeenCalled();
  expect(native.close).not.toHaveBeenCalled();
});

test("middle-clicking the padding beneath the last tab opens a tab", async () => {
  const screen = await mount();
  screen.container.style.cssText = "display:flex;flex-direction:column;block-size:480px";
  const list = screen.container.querySelector<HTMLElement>(".tab-list:not([hidden])")!;

  await userEvent.click(list, {
    button: "middle",
    position: { x: 24, y: list.clientHeight - 1 },
  });
  expect(native.open).toHaveBeenCalledOnce();
});

test("a space press released outside its row cannot become a drag", async () => {
  const screen = await mount();
  await screen.getByRole("button", { name: "Spaces — Home" }).click();
  const first = screen.getByRole("menuitemradio").first();
  await expect.element(first).toBeVisible();
  const row = first.element() as HTMLButtonElement;
  const capture = vi.spyOn(row, "setPointerCapture").mockImplementation(() => {});
  const y = row.getBoundingClientRect().top + 4;
  const pointer = { bubbles: true, pointerId: 1, pointerType: "mouse", button: 0 };
  row.dispatchEvent(new PointerEvent("pointerdown", { ...pointer, buttons: 1, clientY: y }));
  window.dispatchEvent(new PointerEvent("pointerup", { ...pointer, clientY: y + 200 }));
  row.dispatchEvent(new PointerEvent("pointermove", { ...pointer, clientY: y + 200 }));
  row.dispatchEvent(new PointerEvent("pointerup", { ...pointer, clientY: y + 200 }));
  expect(capture).not.toHaveBeenCalled();
  expect(native.reorder).not.toHaveBeenCalled();

  row.dispatchEvent(new PointerEvent("pointerdown", { ...pointer, buttons: 1, clientY: y }));
  row.dispatchEvent(new PointerEvent("pointermove", { ...pointer, buttons: 1, clientY: y + 200 }));
  const studio = screen.getByRole("menuitemradio", { name: "Studio" }).element();
  studio.dispatchEvent(new PointerEvent("click", { ...pointer, pointerId: 2, detail: 1 }));
  expect(native.switchTo).not.toHaveBeenCalled();
  row.dispatchEvent(new PointerEvent("pointerup", { ...pointer, pointerId: 2, clientY: y + 200 }));
  expect(native.reorder).not.toHaveBeenCalled();
  row.dispatchEvent(new PointerEvent("pointerup", { ...pointer, clientY: y + 200 }));
  expect(native.reorder).toHaveBeenCalledExactlyOnceWith("home", null);
  studio.dispatchEvent(new PointerEvent("click", { ...pointer, detail: 1 }));
  expect(native.switchTo).not.toHaveBeenCalled();
});

test("Enter switches spaces after a drag loses pointer capture", async () => {
  const screen = await mount();
  await screen.getByRole("button", { name: "Spaces — Home" }).click();
  const studio = screen.getByRole("menuitemradio", { name: "Studio" });
  await expect.element(studio).toBeVisible();
  const row = studio.element() as HTMLButtonElement;
  vi.spyOn(row, "setPointerCapture").mockImplementation(() => {});
  const y = row.getBoundingClientRect().top + 4;
  const pointer = { bubbles: true, pointerId: 1, pointerType: "mouse", button: 0 };
  row.dispatchEvent(new PointerEvent("pointerdown", { ...pointer, buttons: 1, clientY: y }));
  row.dispatchEvent(new PointerEvent("pointermove", { ...pointer, buttons: 1, clientY: y + 200 }));
  row.dispatchEvent(new PointerEvent("lostpointercapture", pointer));
  expect(native.reorder).not.toHaveBeenCalled();

  row.focus();
  await userEvent.keyboard("{Enter}");
  expect(native.switchTo).toHaveBeenCalledExactlyOnceWith("studio");
});

test("the switcher lists every space, checks the one shown and moves to another", async () => {
  const screen = await mount();
  await screen.getByRole("button", { name: "Spaces — Home" }).click();
  const rows = screen.getByRole("menuitemradio");
  await expect.element(rows.first()).toHaveAttribute("aria-checked", "true");
  await expect.element(rows.nth(1)).toHaveTextContent("Studio");
  await rows.nth(1).click();
  expect(native.switchTo).toHaveBeenCalledWith("studio");
});

test("a row is a name, with the icons of its first tabs and a count of the rest, and nothing for an empty space", async () => {
  const screen = await mount();
  project({
    spaces: [
      HOME,
      spaceFixture("busy", "Busy", {
        tabs: 5,
        previews: [null, { origin: "https://a.example", revision: "a" }, null],
      }),
      spaceFixture("blank", "Blank"),
    ],
  });
  await screen.getByRole("button", { name: "Spaces — Home" }).click();
  await expect.element(screen.getByRole("menuitemradio", { name: "Busy" })).toBeVisible();
  const rows = [...screen.container.querySelectorAll<HTMLElement>("[data-space-row]")];
  expect(rows).toHaveLength(3);
  expect(rows[1]!.querySelectorAll(".switch-fav")).toHaveLength(3);
  expect(rows[1]!.querySelector(".switch-more")?.textContent).toBe("+2");
  expect(rows[2]!.querySelector(".switch-stack")).toBeNull();
  // A space no one dressed gets no mark and no tile of its own.
  expect(rows[2]!.querySelector(".space-glyph")).toBeNull();
  expect(screen.container.querySelector(".switch-tile")).toBeNull();
});

test("holding Control names the keys on every row", async () => {
  const screen = await mount();
  await screen.getByRole("button", { name: "Spaces — Home" }).click();
  await expect.element(screen.getByRole("menuitemradio").first()).toBeVisible();
  const list = screen.container.querySelector<HTMLElement>(".switcher")!;
  expect(list.dataset.keys).toBeUndefined();
  window.dispatchEvent(new KeyboardEvent("keydown", { key: "Control", ctrlKey: true }));
  await expect.poll(() => list.dataset.keys).toBeDefined();
  window.dispatchEvent(new KeyboardEvent("keyup", { key: "Control", ctrlKey: false }));
  await expect.poll(() => list.dataset.keys).toBeUndefined();
});

test("a right-click on a row opens its name to be typed over", async () => {
  const screen = await mount();
  await screen.getByRole("button", { name: "Spaces — Home" }).click();
  await userEvent.click(screen.getByRole("menuitemradio", { name: "Studio" }), {
    button: "right",
  });
  const name = screen.getByRole("textbox", { name: "Name" });
  await expect.element(name).toHaveValue("Studio");
  await expect.element(name).toHaveFocus();
});

test("a space changes as it is edited, and Done keeps it", async () => {
  const screen = await mount();
  await screen.getByRole("button", { name: "Spaces — Home" }).click();
  await screen.getByRole("button", { name: "Edit Studio" }).click();
  const look = {
    icon: { kind: "emoji", text: "🎨" },
    color: 4,
    theme: { kind: "preset", id: "nord" },
  };
  await screen.getByRole("textbox", { name: "Name" }).fill("Atelier");
  await expect.poll(() => native.update.mock.calls.at(-1)).toEqual(["studio", "Atelier", look]);
  await screen.getByRole("radio", { name: "Symbol 4" }).click();
  expect(native.update).toHaveBeenLastCalledWith("studio", "Atelier", {
    ...look,
    icon: { kind: "symbol", index: 3 },
  });
  await screen.getByRole("radio", { name: "No icon" }).click();
  await screen.getByRole("radio", { name: "Color 7" }).click();
  await screen.getByRole("radio", { name: "None", exact: true }).click();
  await expect
    .poll(() => native.update.mock.calls.at(-1))
    .toEqual(["studio", "Atelier", { icon: null, color: 6, theme: null }]);
  await screen.getByRole("button", { name: "Done" }).click();
  await expect
    .element(screen.getByRole("button", { name: "Spaces — Home" }))
    .toHaveAttribute("aria-expanded", "false");
});

test("Escape puts the space back as it was", async () => {
  const screen = await mount();
  await screen.getByRole("button", { name: "Spaces — Home" }).click();
  await screen.getByRole("button", { name: "Edit Studio" }).click();
  await screen.getByRole("radio", { name: "Color 7" }).click();
  await screen.getByRole("radio", { name: "No icon" }).click();
  await userEvent.keyboard("{Escape}");
  await expect
    .poll(() => native.update.mock.calls.at(-1))
    .toEqual([
      "studio",
      "Studio",
      { icon: { kind: "emoji", text: "🎨" }, color: 4, theme: { kind: "preset", id: "nord" } },
    ]);
  // Opened from the list, so Escape steps back to it.
  await expect.element(screen.getByRole("menuitemradio").first()).toBeVisible();
});

test("stepping back from the editor returns focus to its row", async () => {
  const screen = await mount();
  await screen.getByRole("button", { name: "Spaces — Home" }).click();
  await userEvent.click(screen.getByRole("menuitemradio", { name: "Studio" }), {
    button: "right",
  });
  await expect.element(screen.getByRole("textbox", { name: "Name" })).toHaveFocus();
  await userEvent.keyboard("{Escape}");
  // The editor gave up the focus it took: the row that opened it takes it back.
  await expect.element(screen.getByRole("menuitemradio", { name: "Studio" })).toHaveFocus();
});

test("an IME Escape leaves the space editor open", async () => {
  const screen = await mount();
  await screen.getByRole("button", { name: "Spaces — Home" }).click();
  await userEvent.click(screen.getByRole("menuitemradio", { name: "Studio" }), {
    button: "right",
  });
  const name = screen.getByRole("textbox", { name: "Name" });
  await expect.element(name).toHaveFocus();

  const escape = new KeyboardEvent("keydown", {
    key: "Escape",
    keyCode: 229,
    bubbles: true,
    cancelable: true,
  });
  name.element().dispatchEvent(escape);
  expect(escape.defaultPrevented).toBe(false);
  await expect.element(name).toHaveFocus();
  expect(native.update).not.toHaveBeenCalled();

  await userEvent.keyboard("{Escape}");
  await expect.element(screen.getByRole("menuitemradio", { name: "Studio" })).toBeVisible();
});

test("a space deleted under its editor closes the flow and gives focus back", async () => {
  const screen = await mount();
  await screen.getByRole("button", { name: "Spaces — Home" }).click();
  await screen.getByRole("button", { name: "Edit Studio" }).click();
  await expect.element(screen.getByRole("textbox", { name: "Name" })).toHaveValue("Studio");
  // Another surface deleted the space being edited: the editor has no space
  // left to save to, so the flow leaves and the chip takes the focus back.
  project({ spaces: [HOME], active_space_id: "home" });
  const chip = screen.getByRole("button", { name: "Spaces — Home" });
  await expect.element(chip).toHaveFocus();
  await expect.element(chip).toHaveAttribute("aria-expanded", "false");
});

test("deleting asks first and says how many tabs will close", async () => {
  const screen = await mount();
  await screen.getByRole("button", { name: "Spaces — Home" }).click();
  await screen.getByRole("button", { name: "Edit Studio" }).click();
  await screen.getByRole("button", { name: "Delete…" }).click();
  await expect.element(screen.getByText("Its 3 tabs will close.")).toBeVisible();
  expect(native.remove).not.toHaveBeenCalled();
  await screen.getByRole("button", { name: "Delete Space" }).click();
  expect(native.remove).toHaveBeenCalledWith("studio");
});

test("New Space makes one at once, with no icon, and opens it to be named", async () => {
  const screen = await mount();
  await screen.getByRole("button", { name: "Spaces — Home" }).click();
  await screen.getByRole("menuitem", { name: "New Space" }).click();
  expect(native.create).toHaveBeenCalledWith("", { icon: null, color: 0, theme: null });
  project({
    spaces: [HOME, STUDIO, spaceFixture("made", "Space 3", { tabs: 1 })],
    active_space_id: "made",
  });
  const name = screen.getByRole("textbox", { name: "Name" });
  await expect.element(name).toHaveValue("Space 3");
  await expect.element(name).toHaveFocus();
  await userEvent.keyboard("Reading{Enter}");
  await expect.poll(() => native.update.mock.calls.at(-1)?.[1]).toBe("Reading");

  emitNativeEvent("uiCommand", "space.edit");
  await expect.element(screen.getByRole("textbox", { name: "Name" })).toHaveValue("Space 3");
});

test("a make that fails after the switcher was put away leaves no error behind", async () => {
  let answer!: (value: { accepted: boolean; operation_id: string | null }) => void;
  native.create.mockImplementationOnce(() => new Promise((resolve) => (answer = resolve)));
  const screen = await mount();
  await screen.getByRole("button", { name: "Spaces — Home" }).click();
  await screen.getByRole("menuitem", { name: "New Space" }).click();
  // Put the switcher away while native is still making the space.
  await userEvent.keyboard("{Escape}");
  answer({ accepted: false, operation_id: null });
  // Let the refused answer settle into the flow before opening it again.
  await new Promise((resolve) => setTimeout(resolve, 0));
  await screen.getByRole("button", { name: "Spaces — Home" }).click();
  await expect.element(screen.getByRole("menuitemradio", { name: "Home" })).toBeVisible();
  expect(screen.container.querySelector(".switch-error")).toBeNull();
});

test("a space with nothing listed draws no empty state; the row's plus still opens a tab", async () => {
  const screen = await mount(true);
  await expect.element(screen.getByRole("button", { name: "Spaces — Home" })).toBeVisible();
  expect(screen.container.textContent).not.toContain("Nothing open");
  await screen.getByRole("button", { name: "New tab", exact: true }).click();
  expect(native.open).toHaveBeenCalledOnce();
});

const frame = () => new Promise((resolve) => requestAnimationFrame(() => resolve(undefined)));
const sheetOf = (screen: { container: HTMLElement }) =>
  screen.container.querySelector<HTMLElement>(".space-sheet")!;
const swipe = (target: HTMLElement, deltaX: number, count = 6, deltaY = 0, natural = true) => {
  for (let index = 0; index < count; index += 1) {
    const wheel = new WheelEvent("wheel", { deltaX, deltaY, bubbles: true });
    Object.defineProperty(wheel, "webkitDirectionInvertedFromDevice", { value: natural });
    target.dispatchEvent(wheel);
  }
};

test("scrolling an overflow pin strip does not switch spaces", async () => {
  const screen = await mount();
  const stage = screen.container.querySelector<HTMLElement>(".space-stage")!;
  const strip = document.createElement("div");
  strip.dataset.pinsOverflow = "";
  strip.style.cssText =
    "position:fixed;inset:10px auto auto 10px;width:80px;height:32px;z-index:100";
  const pin = document.createElement("button");
  pin.textContent = "Pin";
  strip.append(pin);
  stage.append(strip);
  try {
    await userEvent.hover(pin);
    swipe(pin, 100);
    emitNativeEvent("swipeScroll", { phase: "began", dx: -10, dy: 0, time: 0 });
    emitNativeEvent("swipeScroll", { phase: "changed", dx: -100, dy: 0, time: 16 });
    emitNativeEvent("swipeScroll", { phase: "lifted", dx: 0, dy: 0, time: 32 });
    await frame();
    expect(native.step).not.toHaveBeenCalled();
    strip.remove();
    await frame();
    emitNativeEvent("swipeScroll", { phase: "began", dx: -100, dy: 0, time: 48 });
    await expect.poll(() => native.step.mock.calls.length).toBe(1);
  } finally {
    strip.remove();
  }
});

test("a sideways swipe moves the spaces as one sheet and settles on the next one", async () => {
  const screen = await mount();
  const list = screen.container.querySelector<HTMLElement>(".tab-scroller")!;
  const sheet = sheetOf(screen);
  // Fingers to the right on the first space: nothing to go to, so the sheet
  // resists and comes back.
  swipe(list, -6, 4);
  await frame();
  expect(native.step).not.toHaveBeenCalled();
  expect(sheet.style.transform).toMatch(/^translate3d\(\d/);
  await expect.poll(() => sheet.style.transform, { timeout: 2000 }).toBe("");
  await expect.poll(() => screen.container.querySelector(".peek")).toBeNull();

  // Mostly vertical: not ours.
  swipe(list, 3, 6, 20);
  await frame();
  expect(sheet.style.transform).toBe("");
  await new Promise((resolve) => setTimeout(resolve, 200));

  // Fingers to the left: the next space is already there, arriving from the edge.
  swipe(list, 30);
  expect(native.step).toHaveBeenCalledExactlyOnceWith(1);
  await frame();
  await frame();
  expect(sheet.style.transform).toMatch(/^translate3d\(-/);
  const next = screen.container.querySelector<HTMLElement>('.peek[data-sheet="next"]');
  expect(next).not.toBeNull();
  // The one being left steps back; the one arriving is brighter than it.
  expect(Number.parseFloat(list.style.opacity)).toBeLessThan(1);

  // Native has moved: the sheet carries on from where it is and rests.
  project({ spaces: [HOME, STUDIO], active_space_id: "studio" });
  await expect.poll(() => sheet.style.transform, { timeout: 2000 }).toBe("");
  expect(list.style.opacity).toBe("");
  await expect.poll(() => screen.container.querySelector(".peek")).toBeNull();
});

test.each(["vertical", "sideways"])(
  "a %s wheel gesture can start before the last idle timer runs",
  async (direction) => {
    const screen = await mount();
    const list = screen.container.querySelector<HTMLElement>(".tab-scroller")!;
    const sheet = sheetOf(screen);
    const start = performance.now();
    const clock = vi.spyOn(performance, "now").mockReturnValue(start);
    try {
      swipe(list, 24, 1);
      await frame();
      expect(sheet.style.transform).toContain("-24px");
      // The next input ran before the queued timer on a busy frame.
      clock.mockReturnValue(start + 160);
      if (direction === "vertical") swipe(list, 0, 1, 80);
      else {
        swipe(list, 12, 1);
        await frame();
        expect(sheet.style.transform).toContain("-36px");
      }
    } finally {
      clock.mockRestore();
    }
    await expect.poll(() => sheet.style.transform, { timeout: 2000 }).toBe("");
    await expect.poll(() => screen.container.querySelector(".peek")).toBeNull();
    expect(native.step).not.toHaveBeenCalled();
  },
);

test.each([
  [85, 1],
  [95, 0],
])("two 50px wheel moves %ims apart cause %i steps", async (gap, steps) => {
  const screen = await mount();
  const list = screen.container.querySelector<HTMLElement>(".tab-scroller")!;
  const start = performance.now();
  const clock = vi.spyOn(performance, "now").mockReturnValue(start);
  try {
    swipe(list, 50, 1);
    clock.mockReturnValue(start + gap);
    swipe(list, 50, 1);
    expect(native.step).toHaveBeenCalledTimes(steps);
  } finally {
    clock.mockRestore();
  }
});

test("a new touch without sideways travel releases a sheet whose lift was lost", async () => {
  const screen = await mount();
  const sheet = sheetOf(screen);
  emitNativeEvent("swipeScroll", { phase: "began", dx: -24, dy: 0, time: 0 });
  await frame();
  expect(sheet.style.transform).toContain("-24px");
  emitNativeEvent("swipeScroll", { phase: "began", dx: 0, dy: 0, time: 60 });
  emitNativeEvent("swipeScroll", { phase: "lifted", dx: 0, dy: 0, time: 80 });
  await expect.poll(() => sheet.style.transform, { timeout: 2000 }).toBe("");
  await expect.poll(() => screen.container.querySelector(".peek")).toBeNull();
  expect(native.step).not.toHaveBeenCalled();
  emitNativeEvent("swipeScroll", { phase: "began", dx: -100, dy: 0, time: 700 });
  expect(native.step).toHaveBeenCalledExactlyOnceWith(1);
});

test("a fresh sideways touch picks up the offset of a gesture without a lift", async () => {
  const screen = await mount();
  emitNativeEvent("swipeScroll", { phase: "began", dx: -24, dy: 0, time: 0 });
  await frame();
  emitNativeEvent("swipeScroll", { phase: "began", dx: -12, dy: 0, time: 60 });
  await frame();
  expect(sheetOf(screen).style.transform).toContain("-36px");
  emitNativeEvent("swipeScroll", { phase: "lifted", dx: 0, dy: 0, time: 80 });
  await expect.poll(() => sheetOf(screen).style.transform, { timeout: 2000 }).toBe("");
  expect(native.step).not.toHaveBeenCalled();
});

test.each(["tracking", "waiting"])(
  "reducing motion while %s releases the peek without a second step",
  async (phase) => {
    const screen = await mount();
    const list = screen.container.querySelector<HTMLElement>(".tab-scroller")!;
    const sheet = sheetOf(screen);
    const root = document.documentElement;
    const previous = root.dataset.reduceMotion;
    try {
      swipe(list, 24, 1);
      await frame();
      expect(sheet.style.transform).toContain("-24px");
      if (phase === "tracking") root.dataset.reduceMotion = "true";
      swipe(list, 100, 1);
      await frame();
      if (phase === "waiting") {
        expect(sheet.style.transform).not.toBe("");
        root.dataset.reduceMotion = "true";
      } else {
        expect(sheet.style.transform).toBe("");
        expect(screen.container.querySelector(".peek")).toBeNull();
      }
      swipe(list, 100, 1);
      expect(native.step).toHaveBeenCalledExactlyOnceWith(1);
      project({ active_space_id: "studio" });
      await frame();
      expect(sheet.style.transform).toBe("");
      expect(sheet.style.willChange).toBe("");
      expect(screen.container.querySelector(".peek")).toBeNull();
    } finally {
      if (previous === undefined) delete root.dataset.reduceMotion;
      else root.dataset.reduceMotion = previous;
    }
  },
);

test("a neighbour the window has shown is drawn as it was, its own tab lit", async () => {
  const screen = await mount();
  const list = screen.container.querySelector<HTMLElement>(".tab-scroller")!;
  const studioTabs = [
    tabFixture({ id: "s1", title: "Moodboard" }),
    tabFixture({ id: "s2", title: "Palette" }),
  ];
  const node = (id: string): SidebarNodeView => ({
    id,
    parent_id: null,
    section: "today",
    kind: { type: "tab", tab_id: id },
  });
  project({
    active_space_id: "studio",
    nodes: studioTabs.map((tab) => node(tab.id)),
    tabs: studioTabs,
    active: "s2",
  });
  await frame();
  project({});
  await frame();
  swipe(list, 30);
  await frame();
  await frame();
  const next = screen.container.querySelector<HTMLElement>('.peek[data-sheet="next"]')!;
  expect(next.textContent).toContain("Moodboard");
  expect(next.querySelector('[data-selected="true"]')?.textContent).toContain("Palette");
  // A drawn copy is never a tab to native: it carries none of its markers.
  expect(next.querySelector("[data-zephium-tab-id]")).toBeNull();
  expect(next.inert).toBe(true);
});

test("a neighbour holding no tab peeks as empty until the window opens a tab in it", async () => {
  const screen = await mount();
  const list = screen.container.querySelector<HTMLElement>(".tab-scroller")!;
  project({ spaces: [HOME, spaceFixture("quiet", "Quiet", { tabs: 0 })] });
  await frame();
  swipe(list, 30);
  await frame();
  await frame();
  const next = screen.container.querySelector<HTMLElement>('.peek[data-sheet="next"]')!;
  expect(next.textContent).toContain("Nothing open in Quiet");
  expect(next.querySelector("button")).toBeNull();
});

test("a swipe the native side refuses brings the sheet back", async () => {
  native.step.mockImplementationOnce(async () => ({ accepted: false, operation_id: null }));
  const screen = await mount();
  const list = screen.container.querySelector<HTMLElement>(".tab-scroller")!;
  swipe(list, 30);
  await frame();
  await expect.poll(() => sheetOf(screen).style.transform, { timeout: 2000 }).toBe("");
});

test("an early wheel flick waits for quiet before another switch", async () => {
  const screen = await mount();
  const list = screen.container.querySelector<HTMLElement>(".tab-scroller")!;
  const spaces = [HOME, STUDIO, spaceFixture("reading", "Reading")];
  project({ spaces });
  await frame();

  let time = performance.now();
  const clock = vi.spyOn(performance, "now").mockImplementation(() => time);
  const wheel = (delta: number) => {
    time += 16;
    swipe(list, delta, 1);
  };
  try {
    [9, 12, 14].forEach(wheel);
    expect(native.step).toHaveBeenCalledExactlyOnceWith(1);

    // The stream outlasts the quiet interval while the first switch is pending.
    for (let index = 0; index < 8; index += 1) wheel(14);
    project({ spaces, active_space_id: "studio" });
    await frame();
    [14, 14, 14, 40, 40].forEach(wheel);
    expect(native.step).toHaveBeenCalledExactlyOnceWith(1);

    time += 100;
    [9, 12, 14].forEach(wheel);
    expect(native.step.mock.calls).toEqual([[1], [1]]);
  } finally {
    clock.mockRestore();
  }
});

test("reduced motion admits only one swipe until the space arrives", async () => {
  const screen = await mount();
  const root = document.documentElement;
  const previous = root.dataset.reduceMotion;
  const start = performance.now();
  const clock = vi.spyOn(performance, "now").mockReturnValue(start);
  root.dataset.reduceMotion = "true";
  try {
    const list = screen.container.querySelector<HTMLElement>(".tab-scroller")!;
    swipe(list, 100, 1);
    // Even a fresh gesture after a quiet interval must wait for the pending switch.
    clock.mockReturnValue(start + 150);
    swipe(list, 100, 1);
    expect(native.step).toHaveBeenCalledExactlyOnceWith(1);
    expect(sheetOf(screen).style.transform).toBe("");

    project({ active_space_id: "studio" });
    await frame();
    // Arrival releases the request, but the wheel's momentum still belongs to it.
    clock.mockReturnValue(start + 166);
    swipe(list, -100, 1);
    expect(native.step).toHaveBeenCalledExactlyOnceWith(1);

    clock.mockReturnValue(start + 300);
    swipe(list, -100, 1);
    expect(native.step.mock.calls).toEqual([[1], [-1]]);
    expect(sheetOf(screen).style.transform).toBe("");
  } finally {
    clock.mockRestore();
    if (previous === undefined) delete root.dataset.reduceMotion;
    else root.dataset.reduceMotion = previous;
  }
});

test("a space something else switched to slides in without a sheet", async () => {
  const screen = await mount();
  project({ active_space_id: "studio" });
  await frame();
  expect(sheetOf(screen).style.transform).toMatch(/^translate3d\(/);
  expect(screen.container.querySelector(".peek")).toBeNull();
  await expect.poll(() => sheetOf(screen).style.transform, { timeout: 2000 }).toBe("");
});

test("the fingers decide the direction whichever way the wheel is set to run", async () => {
  const screen = await mount();
  const list = screen.container.querySelector<HTMLElement>(".tab-scroller")!;
  swipe(list, -30, 6, 0, false);
  expect(native.step).toHaveBeenCalledExactlyOnceWith(1);
});

test("unmounting the column releases the space request that expanded it", async () => {
  const screen = await mount();
  const release = vi.fn();
  requests.ask("list", release);
  await expect
    .poll(() => screen.container.querySelector(".space-panel")?.getAttribute("data-open"))
    .toBe("true");
  expect(release).not.toHaveBeenCalled();
  await screen.unmount();
  expect(release).toHaveBeenCalledOnce();
});

test("a private window has one space and no switcher", async () => {
  const screen = await mount();
  project({ profile: { id: "x", name: "Private", kind: "incognito" }, spaces: [HOME] });
  await expect.element(screen.getByRole("button", { name: "New tab" })).toBeVisible();
  expect(screen.container.querySelector(".space-bar")).toBeNull();
});

async function mountPrivate() {
  await page.viewport(420, 760);
  await tabs.init();
  await uiCommands.init();
  const open = ["a", "b", "c"].map((id) => tabFixture({ id, title: `Tab ${id}` }));
  const node = (id: string, section: "pinned" | "today"): SidebarNodeView => ({
    id,
    parent_id: null,
    section,
    kind: { type: "tab", tab_id: id },
  });
  project({
    profile: { id: "x", name: "Private", kind: "incognito" },
    spaces: [],
    active_space_id: null,
    nodes: [node("a", "pinned"), node("b", "today"), node("c", "today")],
    tabs: open,
    active: "b",
  });
  flushSync();
  const tree = sidebarTree(tabs.sidebarNodes(), tabs.tabs());
  return render(SidebarBody, {
    pinned: tree.pinned,
    today: tree.today,
    splitting: false,
    onSelect: () => {},
  });
}

test("without spaces New tab follows the last row, with pinned tabs still above the rule", async () => {
  const screen = await mountPrivate();
  screen.container.style.cssText = "display:flex;flex-direction:column;block-size:600px";
  const scroller = screen.container.querySelector<HTMLElement>(".tab-scroller")!;
  const button = screen.getByRole("button", { name: "New tab", exact: true }).element();
  expect(scroller.contains(button)).toBe(true);
  expect(button.closest(".new-tab-slot")?.parentElement).toBe(scroller);
  expect(screen.container.querySelector(".space-bar")).toBeNull();

  const sections = [...scroller.children]
    .filter(
      (child) => child.classList.contains("tab-list") || child.classList.contains("tab-divider"),
    )
    .map((child) =>
      child.classList.contains("tab-divider") ? "divider" : child.getAttribute("aria-label"),
    );
  expect(sections).toEqual(["Pinned tabs", "divider", "Open tabs"]);
  const rows = [...scroller.querySelectorAll<HTMLElement>("[data-zephium-tab-id]")];
  expect(rows.map((row) => row.dataset.zephiumTabId)).toEqual(["a", "b", "c"]);
  expect(button.getBoundingClientRect().top).toBeGreaterThanOrEqual(
    rows.at(-1)!.getBoundingClientRect().bottom,
  );

  await screen.getByRole("button", { name: "New tab", exact: true }).click();
  expect(native.open).toHaveBeenCalledOnce();
});

test("dropping a tab in the room below the last row appends it in a private window", async () => {
  const screen = await mountPrivate();
  screen.container.style.cssText = "display:flex;flex-direction:column;block-size:600px";
  const scroller = screen.container.querySelector<HTMLElement>(".tab-scroller")!;
  const handle = screen.container.querySelector<HTMLElement>(
    '.browse-tab[data-zephium-tab-id="b"] .tab-open',
  )!;
  const from = handle.getBoundingClientRect();
  const init = { bubbles: true, pointerId: 1, button: 0, isPrimary: true };
  const start = { x: from.left + 20, y: from.top + from.height / 2 };
  handle.dispatchEvent(
    new PointerEvent("pointerdown", { ...init, clientX: start.x, clientY: start.y }),
  );
  handle.dispatchEvent(
    new PointerEvent("pointermove", { ...init, clientX: start.x, clientY: start.y + 8 }),
  );
  const room = scroller.getBoundingClientRect();
  const to = { x: room.left + 40, y: room.bottom - 8 };
  handle.dispatchEvent(new PointerEvent("pointermove", { ...init, clientX: to.x, clientY: to.y }));
  await frame();
  handle.dispatchEvent(new PointerEvent("pointerup", { ...init, clientX: to.x, clientY: to.y }));
  await expect.poll(() => native.setEssential.mock.calls.length).toBe(1);
  expect(native.setEssential).toHaveBeenCalledExactlyOnceWith("b", false, null);
  expect(screen.container.querySelectorAll(".tab-divider")).toHaveLength(1);
});
