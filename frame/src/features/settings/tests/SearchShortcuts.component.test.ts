import { afterEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { userEvent } from "vitest/browser";
import { preferences } from "$domain/preferences";
import SearchShortcuts from "../components/SearchShortcuts.svelte";

const native = vi.hoisted(() => ({
  stored: "",
  reject: false,
  pending: null as Promise<void> | null,
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    settingGet: async (key: string) => (key === "search.shortcuts" ? native.stored : null),
    settingSet: async (_key: string, value: string) => {
      if (native.pending) await native.pending;
      if (native.reject) return { accepted: false, operation_id: null };
      native.stored = value;
      return { accepted: true, operation_id: null };
    },
    searchShortcutDefaults: async () => [
      {
        id: "youtube",
        name: "YouTube",
        keywords: ["yt"],
        domain: "youtube.com",
        enabled: true,
        search_url: "https://youtube.com/?q={query}",
        home_url: "https://youtube.com/",
        suggestions: null,
      },
    ],
  });
});
vi.mock("$domain/operations", () => ({
  settle: async (admission: Promise<{ accepted: boolean }>) => {
    return { outcome: (await admission).accepted ? "deferred" : "rejected" };
  },
}));
afterEach(() => {
  preferences.dispose();
  native.stored = "";
  native.pending = null;
  native.reject = false;
});

async function addExample(screen: Awaited<ReturnType<typeof render>>, keyword: string) {
  await userEvent.click(screen.getByRole("button", { name: "Add shortcut" }));
  await userEvent.fill(screen.getByRole("textbox", { name: "Name", exact: true }), "Example");
  await userEvent.fill(screen.getByRole("textbox", { name: "Keyword", exact: true }), keyword);
  await userEvent.fill(
    screen.getByRole("textbox", { name: "Search URL with {query}" }),
    "https://example.com/?q={query}",
  );
  await userEvent.click(screen.getByRole("button", { name: "Add", exact: true }));
}

test("search can target the controls when the shortcut list is empty", async () => {
  native.stored = "[]";
  await preferences.init();
  const screen = await render(SearchShortcuts);
  const controls = screen.getByRole("group", { name: "Search shortcuts" });
  await expect.element(controls).toHaveAttribute("data-setting", "search.shortcuts");
  await expect.element(controls.getByRole("button", { name: "Add shortcut" })).toBeVisible();
});

test("toggles, edits, adds, removes and resets persisted shortcuts", async () => {
  await preferences.init();
  const screen = await render(SearchShortcuts);
  await userEvent.click(screen.getByRole("switch", { name: "Enable YouTube" }));
  await expect.poll(() => preferences.searchShortcuts()[0]?.enabled).toBe(false);
  // Switched off here, it stays in view.
  await expect.element(screen.getByRole("switch", { name: "Enable YouTube" })).toBeVisible();
  const keyword = screen.getByRole("textbox", { name: "Keyword, YouTube" });
  await userEvent.fill(keyword, "video");
  await userEvent.keyboard("{Enter}");
  await expect.poll(() => preferences.searchShortcuts()[0]?.keywords).toEqual(["video"]);
  await addExample(screen, "ex");
  await expect.poll(() => preferences.searchShortcuts().length).toBe(2);
  await userEvent.click(screen.getByRole("button", { name: "Remove shortcut, Example" }));
  await expect.poll(() => preferences.searchShortcuts().length).toBe(1);
  await userEvent.click(screen.getByRole("button", { name: "Reset shortcuts to defaults" }));
  await expect.poll(() => native.stored).toBe("");
  expect(preferences.searchShortcuts()[0]).toMatchObject({ enabled: true, keywords: ["yt"] });
});

test("finishing an earlier add cannot close a new shortcut form", async () => {
  await preferences.init();
  const screen = await render(SearchShortcuts);
  let finish!: () => void;
  native.pending = new Promise<void>((resolve) => {
    finish = resolve;
  });
  const name = screen.getByRole("textbox", { name: "Name", exact: true });
  try {
    await addExample(screen, "ex");
    await expect.element(name).toBeDisabled();
    await userEvent.click(screen.getByRole("button", { name: "Cancel" }));
    await userEvent.click(screen.getByRole("button", { name: "Add shortcut" }));
    await expect.element(name).toHaveValue("");
  } finally {
    finish();
  }
  await expect.poll(() => preferences.searchShortcuts().length).toBe(2);
  await expect.element(name).toBeEnabled();
});

test("a rejected addition keeps the fields available for a retry", async () => {
  await preferences.init();
  const screen = await render(SearchShortcuts);
  native.reject = true;
  await addExample(screen, "ex");
  await expect.poll(preferences.saveFailed).toBe(true);
  const name = screen.getByRole("textbox", { name: "Name", exact: true });
  await expect.element(name).toHaveValue("Example");
  native.reject = false;
  await userEvent.click(screen.getByRole("button", { name: "Add", exact: true }));
  await expect.poll(() => preferences.searchShortcuts().length).toBe(2);
  await expect.element(name).not.toBeInTheDocument();
});

test("duplicate keywords are refused without saving", async () => {
  await preferences.init();
  const screen = await render(SearchShortcuts);
  await addExample(screen, "YT");
  await expect.element(screen.getByRole("alert")).toBeVisible();
  expect(native.stored).toBe("");
});

test.each([
  { key: "Enter", isComposing: true },
  { key: "Escape", isComposing: true },
  { key: "Enter", isComposing: false, keyCode: 229 },
])("IME key $key leaves keyword composition alone ($isComposing)", async (event) => {
  await preferences.init();
  const screen = await render(SearchShortcuts);
  const keyword = screen.getByRole("textbox", { name: "Keyword, YouTube" });
  await userEvent.fill(keyword, "video");
  keyword.element().dispatchEvent(new KeyboardEvent("keydown", { ...event, bubbles: true }));
  await expect.element(keyword).toHaveFocus();
  await expect.element(keyword).toHaveValue("video");
  expect(native.stored).toBe("");

  await userEvent.keyboard("{Enter}");
  await expect.poll(() => preferences.searchShortcuts()[0]?.keywords).toEqual(["video"]);
});

test("a rejected keyword edit restores the saved keyword without a validation error", async () => {
  await preferences.init();
  const screen = await render(SearchShortcuts);
  const keyword = screen.getByRole("textbox", { name: "Keyword, YouTube" });
  native.reject = true;
  await userEvent.fill(keyword, "video");
  await userEvent.keyboard("{Enter}");
  await expect.poll(preferences.saveFailed).toBe(true);
  await expect.element(keyword).toHaveValue("yt");
  await expect.element(screen.getByRole("alert")).not.toBeInTheDocument();

  native.reject = false;
  await userEvent.fill(keyword, "video");
  await userEvent.keyboard("{Enter}");
  await expect.poll(() => preferences.searchShortcuts()[0]?.keywords).toEqual(["video"]);
});
