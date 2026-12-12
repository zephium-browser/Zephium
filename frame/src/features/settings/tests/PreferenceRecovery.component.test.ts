import { afterEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { userEvent } from "vitest/browser";
import { preferences } from "$domain/preferences";
import TabsPage from "../components/sections/TabsPage.svelte";

const native = vi.hoisted(() => ({ get: vi.fn(), set: vi.fn() }));

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ settingGet: native.get, settingSet: native.set });
});

afterEach(() => {
  preferences.dispose();
  vi.resetAllMocks();
});

test("opening a settings section retries only its unread values before showing controls", async () => {
  let available = false;
  const values = new Map([
    ["tabs.automatic-pip", "false"],
    ["tabs.new-position", "after-current"],
    ["ui.density", "compact"],
  ]);
  native.get.mockImplementation(async (key: string) => {
    if (!available && values.has(key)) throw new Error("unavailable");
    return values.get(key) ?? null;
  });
  await preferences.init();
  native.get.mockClear();
  available = true;
  const screen = await render(TabsPage);
  const pip = screen.getByRole("switch", { name: "Automatic picture-in-picture" });
  await expect.element(pip).not.toBeChecked();
  await expect
    .element(screen.getByRole("button", { name: "New tab position" }))
    .toHaveTextContent("After current tab");
  expect(native.get.mock.calls.map(([key]) => key).sort()).toEqual([
    "tabs.automatic-pip",
    "tabs.new-position",
  ]);
  expect(native.set).not.toHaveBeenCalled();
});

test("a second failed read offers a retry instead of a switch with a guessed value", async () => {
  native.get.mockImplementation(async (key: string) => {
    if (key === "tabs.automatic-pip") throw new Error("unavailable");
    return null;
  });
  await preferences.init();
  const screen = await render(TabsPage);
  const pip = screen.getByRole("switch", { name: "Automatic picture-in-picture" });
  expect(pip.elements()).toHaveLength(0);
  const retry = screen.getByRole("button", { name: /Try again.*Automatic picture-in-picture/ });
  await expect.element(retry).toBeEnabled();
  native.get.mockResolvedValueOnce("false");
  (retry.element() as HTMLButtonElement).focus();
  await userEvent.keyboard("{Enter}");
  await expect.element(pip).not.toBeChecked();
  await expect.element(pip).toHaveFocus();
  expect(native.set).not.toHaveBeenCalled();
});

test("a late retry leaves focus on the next field", async () => {
  native.get.mockImplementation(async (key: string) => {
    if (key === "tabs.new-position") throw new Error("unavailable");
    return null;
  });
  await preferences.init();
  const screen = await render(TabsPage);
  const retry = screen.getByRole("button", { name: /Try again.*New tab position/ });
  await expect.element(retry).toBeEnabled();
  let resolve!: (value: string) => void;
  native.get.mockImplementationOnce(
    () =>
      new Promise<string>((done) => {
        resolve = done;
      }),
  );
  (retry.element() as HTMLButtonElement).focus();
  await userEvent.keyboard("{Enter}");
  await expect.element(retry).toBeDisabled();
  const next = screen.getByRole("switch", { name: "Automatic picture-in-picture" });
  (next.element() as HTMLButtonElement).focus();
  resolve("after-current");
  await expect
    .element(screen.getByRole("button", { name: "New tab position" }))
    .toHaveTextContent("After current tab");
  await expect.element(next).toHaveFocus();
  expect(native.set).not.toHaveBeenCalled();
});
