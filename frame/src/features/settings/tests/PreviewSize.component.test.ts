import "$styles/global.css";
import { beforeEach, expect, test, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import { preferences } from "$domain/preferences";
import type { PreferenceFixture } from "$shared/testing/preferences.svelte";
import TabsPage from "../components/sections/TabsPage.svelte";

const native = vi.hoisted(() => ({ state: null as unknown as PreferenceFixture }));
vi.mock("$domain/preferences", async () => {
  const { PreferenceFixture } = await import("$shared/testing/preferences.svelte");
  native.state = new PreferenceFixture();
  return { preferences: native.state };
});

beforeEach(() => {
  native.state.reset();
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
  const { section, width, height, save } = await form();
  await expect.element(save).toBeVisible();
  const bounds = section.element().getBoundingClientRect();
  for (const control of [width, height, save]) {
    const rect = control.element().getBoundingClientRect();
    expect(rect.left).toBeGreaterThanOrEqual(bounds.left);
    expect(rect.right).toBeLessThanOrEqual(bounds.right);
  }
});
