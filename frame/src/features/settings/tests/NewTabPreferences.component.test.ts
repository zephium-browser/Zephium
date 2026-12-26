import "$styles/global.css";
import { afterEach, expect, test, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import { preferences } from "$domain/preferences";
import NewTabPage from "../components/sections/NewTabPage.svelte";

const native = vi.hoisted(() => ({ get: vi.fn(), set: vi.fn(), import: vi.fn() }));

vi.mock("$domain/tabs", () => ({ tabs: { profile: () => ({ id: "profile" }) } }));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    settingGet: native.get,
    settingSet: native.set,
    mediaImport: native.import,
  });
});

afterEach(() => {
  preferences.dispose();
  vi.resetAllMocks();
});

async function unavailable(saved: Record<string, string>) {
  const missing = new Set(Object.keys(saved));
  native.get.mockImplementation(async (key: string) => {
    if (missing.has(key)) throw new Error("offline");
    return saved[key] ?? null;
  });
  native.set.mockImplementation(async (key: string, value: string) => {
    saved[key] = value;
    return { accepted: true, operation_id: null };
  });
  native.import.mockResolvedValue({ status: "ok", data: { kind: "cancelled" } });
  await preferences.init();
  native.get.mockClear();
  return missing;
}

test("opening New Tab recovers the saved widgets and the clock format without writing", async () => {
  const saved = {
    "ui.newtab-trackers": "false",
    "ui.newtab-focus": "false",
    "ui.newtab-wordmark": "false",
    "ui.newtab-tasks": "false",
    "ui.newtab-greeting": "true",
    "ui.newtab-clock-format": "24h",
  };
  const missing = await unavailable(saved);
  missing.clear();
  const screen = await render(NewTabPage);
  await expect.element(screen.getByRole("switch", { name: "Show greeting" })).toBeChecked();
  for (const name of [
    "Ads & trackers blocked",
    "Focused",
    "Wordmark",
    "Show what's due on Tasks",
  ]) {
    await expect.element(screen.getByRole("switch", { name })).not.toBeChecked();
  }
  await expect
    .element(screen.getByRole("button", { name: "Clock format" }))
    .toHaveTextContent("24-hour");
  expect(native.get.mock.calls.map(([key]) => key).sort()).toEqual(Object.keys(saved).sort());
  expect(native.set).not.toHaveBeenCalled();
});

test("the clock format stays disabled until the saved clock setting is known", async () => {
  const missing = await unavailable({ "ui.newtab-clock": "false" });
  const screen = await render(NewTabPage);
  const format = screen.getByRole("button", { name: "Clock format" });
  expect(format.element()).toBeDisabled();
  const retry = screen.getByRole("button", { name: "Try again · Show the time" });
  await expect.element(retry).toBeEnabled();
  missing.clear();
  (retry.element() as HTMLButtonElement).focus();
  await userEvent.keyboard("{Enter}");
  const clock = screen.getByRole("switch", { name: "Show the time" });
  await expect.element(clock).toHaveFocus();
  expect(clock.element()).not.toBeChecked();
  expect(format.element()).toBeDisabled();
  expect(native.set).not.toHaveBeenCalled();
});

test("a refused format change keeps the clock on the recovered choice", async () => {
  const missing = await unavailable({ "ui.newtab-clock-format": "24h" });
  missing.clear();
  native.set.mockResolvedValueOnce({ accepted: false });
  const screen = await render(NewTabPage);
  const format = screen.getByRole("button", { name: "Clock format" });
  await expect.element(format).toHaveTextContent("24-hour");
  await format.click();
  await page.getByRole("option", { name: "12-hour" }).click();
  await expect.poll(() => preferences.saveFailed()).toBe(true);
  expect(native.set).toHaveBeenCalledExactlyOnceWith("ui.newtab-clock-format", "12h");
  expect(format.element()).toHaveTextContent("24-hour");
});

test("choosing a saved image after a failed read does not open the file picker", async () => {
  const missing = await unavailable({ "ui.newtab-image": "a".repeat(64) });
  missing.clear();
  const screen = await render(NewTabPage);
  await screen.getByRole("button", { name: "Background", exact: true }).click();
  await page.getByRole("option", { name: "Your own image" }).click();
  expect(native.import).not.toHaveBeenCalled();
  await expect
    .element(screen.getByRole("button", { name: "Background", exact: true }))
    .toHaveTextContent("Your own image");
  expect(native.set).toHaveBeenCalledExactlyOnceWith("ui.newtab-background", "image");
});

test("an unavailable image never prevents returning to the sky", async () => {
  const missing = await unavailable({
    "ui.newtab-background": "image",
    "ui.newtab-image": "a".repeat(64),
  });
  missing.delete("ui.newtab-background");
  const screen = await render(NewTabPage);
  const background = screen.getByRole("button", { name: "Background", exact: true });
  await expect.element(background).toHaveTextContent("Your own image");
  await background.click();
  await page.getByRole("option", { name: "Zephium sky" }).click();
  await expect.element(background).toHaveTextContent("Zephium sky");
  expect(native.set).toHaveBeenCalledExactlyOnceWith("ui.newtab-background", "sky");
  await background.click();
  await expect
    .element(page.getByRole("option", { name: "Your own image" }))
    .toHaveAttribute("aria-disabled", "true");
  await userEvent.keyboard("{Escape}");
  expect(native.import).not.toHaveBeenCalled();
});

test("keyboard recovery returns to Background when the sky no longer needs the image row", async () => {
  const missing = await unavailable({ "ui.newtab-image": "a".repeat(64) });
  const screen = await render(NewTabPage);
  const background = screen.getByRole("button", { name: "Background", exact: true });
  const retry = screen.getByRole("button", { name: "Try again · Your own image" });
  await expect.element(retry).toBeEnabled();
  expect(background.element()).toHaveTextContent("Zephium sky");
  missing.clear();
  (retry.element() as HTMLButtonElement).focus();
  await userEvent.keyboard("{Enter}");
  await expect.element(retry).not.toBeInTheDocument();
  await expect.element(background, { timeout: 2000 }).toHaveFocus();
  expect(native.set).not.toHaveBeenCalled();
  expect(native.import).not.toHaveBeenCalled();
});

test("image recovery does not move focus back after the user leaves the row", async () => {
  await unavailable({ "ui.newtab-image": "a".repeat(64) });
  const screen = await render(NewTabPage);
  const retry = screen.getByRole("button", { name: "Try again · Your own image" });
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
  const next = screen.getByRole("switch", { name: "Wordmark" });
  (next.element() as HTMLButtonElement).focus();
  resolve("a".repeat(64));
  await expect.element(retry).not.toBeInTheDocument();
  await expect.element(next).toHaveFocus();
  expect(native.set).not.toHaveBeenCalled();
  expect(native.import).not.toHaveBeenCalled();
});

test("an unread image can be retried without replacing the existing wallpaper", async () => {
  const missing = await unavailable({
    "ui.newtab-background": "image",
    "ui.newtab-image": "a".repeat(64),
    "ui.newtab-dim": "true",
  });
  missing.delete("ui.newtab-background");
  missing.delete("ui.newtab-dim");
  const screen = await render(NewTabPage);
  await expect.element(screen.getByRole("switch", { name: "Dim" })).toBeChecked();
  const choose = screen.getByRole("button", { name: /Choose image/ });
  expect(choose.query()).toBeNull();
  const retry = screen.getByRole("button", { name: "Try again · Your own image" });
  await expect.element(retry).toBeEnabled();
  missing.clear();
  (retry.element() as HTMLButtonElement).focus();
  await userEvent.keyboard("{Enter}");
  await expect.element(choose).toBeEnabled();
  await expect.element(choose).toHaveFocus();
  expect(native.set).not.toHaveBeenCalled();
  expect(native.import).not.toHaveBeenCalled();
});
