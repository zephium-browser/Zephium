import "$styles/global.css";
import { afterEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page, userEvent } from "vitest/browser";
import WhatsNew from "../components/WhatsNew.svelte";

const native = vi.hoisted(() => ({
  raise: vi.fn(async (_rect: unknown, _purpose: string) => true),
  set: vi.fn(async () => ({ accepted: true, operation_id: null })),
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ chromeRaise: native.raise, settingSet: native.set });
});

afterEach(() => vi.clearAllMocks());

test("the sheet shows three pictures and lands focus on Show me", async () => {
  const onshow = vi.fn();
  const onsimple = vi.fn();
  const screen = await render(WhatsNew, { onshow, onsimple });
  const dialog = page.getByRole("dialog", { name: "What’s new in Zephium" });
  await expect.element(dialog).toBeVisible();
  expect(screen.container.querySelectorAll(".pictures li")).toHaveLength(3);
  await expect.element(page.getByRole("button", { name: "Show me" })).toHaveFocus();
  await expect.poll(() => native.raise.mock.calls.length).toBeGreaterThan(0);
  expect(native.raise.mock.calls[0]![1]).toBe("sheet");
  await page.getByRole("button", { name: "Show me" }).click();
  expect(onshow).toHaveBeenCalledOnce();
  expect(onsimple).not.toHaveBeenCalled();
  // A second press does nothing more: the sheet is said once.
  await page.getByRole("button", { name: "Keep it simple" }).click();
  expect(onsimple).not.toHaveBeenCalled();
  await screen.unmount();
  expect(native.raise).toHaveBeenLastCalledWith(null, "sheet");
});

test("Keep it simple and Escape each close it", async () => {
  const onsimple = vi.fn();
  const first = await render(WhatsNew, { onshow: () => {}, onsimple });
  await page.getByRole("button", { name: "Keep it simple" }).click();
  expect(onsimple).toHaveBeenCalledOnce();
  await first.unmount();

  const onshow = vi.fn();
  await render(WhatsNew, { onshow, onsimple: () => {} });
  await expect.element(page.getByRole("button", { name: "Show me" })).toHaveFocus();
  await userEvent.keyboard("{Escape}");
  expect(onshow).not.toHaveBeenCalled();
});
