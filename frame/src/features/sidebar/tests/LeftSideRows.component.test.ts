import "$styles/global.css";
import { expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page } from "vitest/browser";
import DeskNameRow from "../components/DeskNameRow.svelte";

const native = vi.hoisted(() => ({
  run: vi.fn(async () => ({ accepted: true, operation_id: null })),
}));
vi.mock("$shared/platform", () => ({ IS_MAC: true, IS_WINDOWS: false }));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ runCommand: native.run, keymapEntries: async () => [] });
});

test("on a desk the address row names the desk and opens the launcher", async () => {
  await render(DeskNameRow, { name: "Lisbon in March" });
  const row = page.getByRole("button", { name: /^Lisbon in March\./ });
  await expect.element(row).toHaveTextContent(/Lisbon in March\s*⌘T/);
  await row.click();
  expect(native.run).toHaveBeenCalledWith("launcher.toggle");
});
