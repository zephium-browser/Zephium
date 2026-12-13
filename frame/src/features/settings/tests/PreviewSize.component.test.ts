import "$styles/global.css";
import { beforeEach, expect, test, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import { preferences } from "$domain/preferences";
import type { PreferenceFixture } from "$shared/testing/preferences.svelte";
import TabsPage from "../components/sections/TabsPage.svelte";

const native = vi.hoisted(() => ({
  state: null as unknown as PreferenceFixture,
  retry: vi.fn<() => Promise<void>>(),
}));
vi.mock("$domain/preferences", async () => {
  const { PreferenceFixture } = await import("$shared/testing/preferences.svelte");
  native.state = new PreferenceFixture();
  return {
    preferences: Object.assign(native.state, { retryRead: native.retry, retrying: () => false }),
  };
});

beforeEach(() => {
  native.state.reset();
  native.retry.mockReset().mockResolvedValue(undefined);
  vi.spyOn(preferences, "unread").mockReturnValue(false);
  vi.spyOn(preferences, "set").mockClear();
});

async function form() {
  const screen = await render(TabsPage);
  const section = screen.getByRole("region", { name: "Responsive Preview" });
  return {
    section,
    width: section.getByRole("textbox", { name: "Width (px)" }),
    height: section.getByRole("textbox", { name: "Height (px)" }),
    save: section.getByRole("button", { name: "Save" }),
    swap: section.getByRole("button", { name: "Swap width and height" }),
  };
}

test("saves a width and height as one preference, including from the keyboard", async () => {
  native.state.values["tabs.preview-size"] = "375x812";
  const { width, height, save } = await form();
  await expect.element(width).toHaveValue("375");
  await expect.element(height).toHaveValue("812");
  await expect.element(save).toBeDisabled();
  await width.fill("820");
  await height.fill("390");
  await userEvent.keyboard("{Enter}");
  expect(preferences.set).toHaveBeenCalledExactlyOnceWith("tabs.preview-size", "820x390");
  await expect.element(save).toBeDisabled();
  native.state.values["tabs.preview-size"] = "390x844";
  await expect.element(width).toHaveValue("390");
  await expect.element(height).toHaveValue("844");
});

test("swap uses both current inputs and only Save persists the result", async () => {
  native.state.values["tabs.preview-size"] = "375x812";
  const { width, height, swap, save } = await form();
  await width.fill("380");
  await height.fill("820");
  (swap.element() as HTMLButtonElement).focus();
  await userEvent.keyboard("{Enter}");
  await expect.element(swap).toHaveFocus();
  await expect.element(width).toHaveValue("820");
  await expect.element(height).toHaveValue("380");
  expect(preferences.set).not.toHaveBeenCalled();
  await swap.click();
  await expect.element(width).toHaveValue("380");
  await expect.element(height).toHaveValue("820");
  await swap.click();
  await save.click();
  expect(preferences.set).toHaveBeenCalledExactlyOnceWith("tabs.preview-size", "820x380");
  await expect.element(save).toBeDisabled();
});

test("incomplete and square sizes cannot be swapped", async () => {
  native.state.values["tabs.preview-size"] = "480x480";
  const { width, height, swap } = await form();
  await expect.element(swap).toBeDisabled();
  await width.fill("");
  await expect.element(swap).toBeDisabled();
  await width.fill("390");
  await expect.element(swap).toBeEnabled();
  await height.fill("0");
  await expect.element(swap).toBeDisabled();
  expect(preferences.set).not.toHaveBeenCalled();
});

test("an unread size offers a retry before showing editable dimensions", async () => {
  const key = "tabs.preview-size";
  vi.spyOn(preferences, "unread").mockImplementation(
    (name) => name === key && native.state.values[key] === undefined,
  );
  const { section, width, height, swap, save } = await form();
  const retry = section.getByRole("button", { name: "Try again · Responsive Preview" });
  await expect.element(retry).toBeEnabled();
  expect(native.retry).toHaveBeenCalledExactlyOnceWith(key);
  expect(width.query()).toBeNull();
  expect(height.query()).toBeNull();
  expect(swap.query()).toBeNull();
  expect(save.query()).toBeNull();
  native.retry.mockImplementationOnce(async () => {
    native.state.values[key] = "414x896";
  });
  (retry.element() as HTMLButtonElement).focus();
  await userEvent.keyboard("{Enter}");
  await expect.element(width).toHaveValue("414");
  expect(native.retry).toHaveBeenCalledTimes(2);
  await expect.element(height).toHaveValue("896");
  await expect.element(width).toHaveFocus();
  await expect.element(save).toBeDisabled();
  expect(preferences.set).not.toHaveBeenCalled();
});

test("rejects malformed or partial sizes without sending a write", async () => {
  native.state.values["tabs.preview-size"] = "not-a-size";
  const { width, height, save } = await form();
  await expect.element(width).toHaveValue("390");
  await expect.element(height).toHaveValue("844");
  for (const invalid of ["0", "012", "1.5", "", "-1", "4e2", "10000"]) {
    await width.fill(invalid);
    await expect.element(width).toHaveAttribute("aria-invalid", "true");
    await expect.element(save).toBeDisabled();
    await userEvent.keyboard("{Enter}");
  }
  await width.fill("1");
  await height.fill("0");
  await expect.element(height).toHaveAttribute("aria-invalid", "true");
  await expect.element(save).toBeDisabled();
  expect(preferences.set).not.toHaveBeenCalled();
  await height.fill("9999");
  await save.click();
  expect(preferences.set).toHaveBeenCalledExactlyOnceWith("tabs.preview-size", "1x9999");
});

test("a refusal can be retried and an older reply leaves new edits alone", async () => {
  native.state.failed = true;
  const { width, height, save } = await form();
  await width.fill("360");
  await save.click();
  await expect.element(save).toBeEnabled();
  await expect.element(width).toHaveValue("360");
  native.state.failed = false;
  let finish!: () => void;
  vi.mocked(preferences.set).mockImplementationOnce(async () => {
    native.state.pending = true;
    await new Promise<void>((done) => {
      finish = done;
    });
    native.state.values["tabs.preview-size"] = "360x844";
    native.state.pending = false;
  });
  await save.click();
  await expect.element(save).toBeDisabled();
  await height.fill("640");
  await userEvent.keyboard("{Enter}");
  expect(preferences.set).toHaveBeenCalledTimes(2);
  finish();
  await expect.element(height).toHaveValue("640");
  await save.click();
  expect(preferences.set).toHaveBeenLastCalledWith("tabs.preview-size", "360x640");
});

test("both fields and Save fit a narrow settings column", async () => {
  await page.viewport(320, 720);
  const { section, width, height, save, swap } = await form();
  await expect.element(save).toBeVisible();
  const bounds = section.element().getBoundingClientRect();
  for (const control of [width, height, swap, save]) {
    const rect = control.element().getBoundingClientRect();
    expect(rect.left).toBeGreaterThanOrEqual(bounds.left);
    expect(rect.right).toBeLessThanOrEqual(bounds.right);
  }
});
