import { afterEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { userEvent } from "vitest/browser";
import { preferences } from "$domain/preferences";
import TabsPage from "../components/sections/TabsPage.svelte";
import StartupPages from "../components/StartupPages.svelte";
import HomePageRow from "../components/HomePageRow.svelte";
import NewTabPageRow from "../components/NewTabPageRow.svelte";
import PerformanceExceptions from "../components/PerformanceExceptions.svelte";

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

test.each([
  {
    key: "tabs.startup-pages",
    mount: () => render(StartupPages),
    kept: "https://kept.example/",
    added: "https://new.example/path",
  },
  {
    key: "performance.exceptions",
    mount: () => render(PerformanceExceptions),
    kept: "kept.example",
    added: "new.example",
  },
])(
  "adding to $key preserves a list that was unavailable at startup",
  async ({ key, mount, kept, added }) => {
    let available = false;
    native.get.mockImplementation(async (name: string) => {
      if (name !== key) return null;
      if (!available) throw new Error("unavailable");
      return kept;
    });
    native.set.mockResolvedValue({ accepted: false });
    await preferences.init();
    native.get.mockClear();
    available = true;
    const screen = await mount();
    const field = screen.getByRole("textbox");
    await field.fill(added);
    await screen.getByRole("button", { name: "Add", exact: true }).click();
    expect(native.set).toHaveBeenCalledExactlyOnceWith(key, kept + "\n" + added);
    expect(native.get).toHaveBeenCalledExactlyOnceWith(key);
    await expect.element(field).toHaveValue(added);
  },
);

test.each([
  { key: "tabs.startup-pages", mount: () => render(StartupPages), label: "Startup pages" },
  {
    key: "performance.exceptions",
    mount: () => render(PerformanceExceptions),
    label: "Always keep these sites awake",
  },
  { key: "tabs.home", mount: () => render(HomePageRow), label: "Home page" },
  { key: "tabs.new-page", mount: () => render(NewTabPageRow), label: "New tab URL" },
])("an unread $key offers a retry before editing any URL", async ({ key, mount, label }) => {
  native.get.mockImplementation(async (name: string) => {
    if (name === key) throw new Error("unavailable");
    return null;
  });
  await preferences.init();
  const screen = await mount();
  const field = screen.getByRole("textbox");
  expect(field.query()).toBeNull();
  expect(screen.getByRole("button", { name: "Use current tabs" }).query()).toBeNull();
  const retry = screen.getByRole("button", { name: "Try again · " + label });
  await expect.element(retry).toBeEnabled();
  const list = key === "tabs.startup-pages" || key === "performance.exceptions";
  const saved = key === "performance.exceptions" ? "kept.example" : "https://kept.example/";
  native.get.mockResolvedValueOnce(saved);
  (retry.element() as HTMLButtonElement).focus();
  await userEvent.keyboard("{Enter}");
  await expect.element(field).toHaveFocus();
  if (list) await expect.element(screen.getByText(saved, { exact: true })).toBeVisible();
  else await expect.element(field).toHaveValue(saved);
  expect(native.set).not.toHaveBeenCalled();
});
