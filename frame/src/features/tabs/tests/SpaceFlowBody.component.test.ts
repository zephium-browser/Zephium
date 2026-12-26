import "$styles/global.css";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { tick } from "svelte";
import { spaceFixture } from "$shared/testing/fixtures";
import { loadEditor, loadSwitcher } from "../components/space-views";
import SpaceFlowBody from "../components/SpaceFlowBody.svelte";
import { SpaceFlow } from "../lib/space-flow.svelte";
import { effectRoot } from "./effect-root.svelte";

vi.mock("../components/space-views", async (original) => {
  const views = await original<typeof import("../components/space-views")>();
  return {
    loadEditor: vi.fn(views.loadEditor),
    loadSwitcher: vi.fn(views.loadSwitcher),
  };
});

const home = spaceFixture("home", "Home");
const studio = spaceFixture("studio", "Studio");
const native = vi.hoisted(() => ({ create: vi.fn() }));
vi.mock("$domain/tabs", () => ({
  tabs: {
    profile: () => ({ id: "p" }),
    activeSpace: () => home,
    spaces: () => [home, studio],
    createSpace: native.create,
  },
}));

let flow: SpaceFlow;
let stop: () => void;
beforeEach(() => {
  stop = effectRoot(() => {
    flow = new SpaceFlow();
    flow.show();
  });
});
afterEach(() => {
  stop();
  vi.clearAllMocks();
});

async function holdingControlWhileOpening() {
  let finish!: () => void;
  vi.mocked(loadSwitcher).mockImplementationOnce(async () => {
    await new Promise<void>((resolve) => (finish = resolve));
    return import("../components/SpaceSwitcher.svelte");
  });
  const screen = await render(SpaceFlowBody, { flow });
  await expect.element(screen.getByRole("status")).toHaveTextContent("Opening view…");
  window.dispatchEvent(new KeyboardEvent("keydown", { key: "Control", ctrlKey: true }));
  return { finish, menu: screen.getByRole("menu") };
}

test("releasing Control while the switcher loads keeps the keys hidden", async () => {
  const { finish, menu } = await holdingControlWhileOpening();
  window.dispatchEvent(new KeyboardEvent("keyup", { key: "Control" }));
  finish();
  await expect.element(menu).toBeVisible();
  expect(menu.element().hasAttribute("data-keys")).toBe(false);
});

test("holding Control while the switcher loads reveals the keys as soon as it opens", async () => {
  const { finish, menu } = await holdingControlWhileOpening();
  finish();
  await expect.element(menu).toBeVisible();
  expect(menu.element().hasAttribute("data-keys")).toBe(true);
  window.dispatchEvent(new Event("blur"));
  await expect.poll(() => menu.element().hasAttribute("data-keys")).toBe(false);
  window.dispatchEvent(new KeyboardEvent("keydown", { key: "Control", ctrlKey: true }));
  await expect.poll(() => menu.element().hasAttribute("data-keys")).toBe(true);
  flow.dismiss();
  await tick();
  flow.show();
  await tick();
  expect(menu.element().hasAttribute("data-keys")).toBe(false);
});

test("a failed switcher can load again without reopening the panel", async () => {
  vi.mocked(loadSwitcher).mockRejectedValueOnce(new Error("switcher unavailable"));
  const screen = await render(SpaceFlowBody, { flow });
  await expect.element(screen.getByRole("alert")).toBeVisible();
  expect(flow.open).toBe(true);
  await screen.getByRole("button", { name: "Try again" }).click();
  await expect.element(screen.getByRole("menuitemradio", { name: "Studio" })).toBeVisible();
  expect(native.create).not.toHaveBeenCalled();
});

test("a late editor failure cannot replace the list after Escape", async () => {
  let fail!: (error: Error) => void;
  vi.mocked(loadEditor).mockImplementationOnce(
    () => new Promise((_resolve, reject) => (fail = reject)),
  );
  flow.edit("studio", true);
  const screen = await render(SpaceFlowBody, { flow });
  await expect.element(screen.getByRole("status")).toHaveTextContent("Opening view…");
  flow.escape();
  const row = screen.getByRole("menuitemradio", { name: "Studio" });
  await expect.element(row).toHaveFocus();
  fail(new Error("late editor failure"));
  await expect.element(screen.getByRole("alert")).not.toBeInTheDocument();
  await expect.element(row).toHaveFocus();
});

test("a failed editor keeps the selected name and restores focus on retry", async () => {
  vi.mocked(loadEditor).mockRejectedValueOnce(new Error("editor unavailable"));
  flow.edit("studio", true);
  const screen = await render(SpaceFlowBody, { flow });
  await expect.element(screen.getByRole("alert")).toBeVisible();
  expect(flow.editing?.id).toBe("studio");
  await screen.getByRole("button", { name: "Try again" }).click();
  const field = screen.getByRole("textbox", { name: "Name" });
  await expect.element(field).toHaveValue("Studio");
  await expect.element(field).toHaveFocus();
  expect(native.create).not.toHaveBeenCalled();
});
