import "$styles/global.css";
import { afterEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page } from "vitest/browser";
import * as tools from "$session/tools.svelte";
import NeedsYouRow from "../components/NeedsYouRow.svelte";
import SearchRow from "../components/SearchRow.svelte";

const native = vi.hoisted(() => ({
  run: vi.fn(async () => ({ accepted: true, operation_id: null })),
  waiting: 0,
  kind: "default" as "default" | "incognito",
}));
vi.mock("$shared/platform", () => ({ IS_MAC: true, IS_WINDOWS: false }));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ runCommand: native.run, keymapEntries: async () => [] });
});
vi.mock("$domain/tabs", () => ({
  tabs: { profile: () => ({ id: "profile-a", name: "Personal", kind: native.kind }) },
}));
vi.mock("$domain/inbox", () => ({
  InboxBadge: class {
    get value() {
      return { needs_you: native.waiting, results: 0, updates: 0, captures: 0 };
    }
    start = async () => {};
    dispose() {}
  },
}));

afterEach(() => {
  tools.close();
  native.waiting = 0;
  native.kind = "default";
});

test("Needs you is absent until something waits, then says the count in words", async () => {
  native.waiting = 0;
  const quiet = await render(NeedsYouRow);
  await new Promise((resolve) => setTimeout(resolve, 50));
  expect(quiet.container.querySelector("button")).toBeNull();
  await quiet.unmount();

  native.waiting = 1;
  const one = await render(NeedsYouRow);
  await expect.element(page.getByRole("button", { name: "One thing needs you" })).toBeVisible();
  await one.unmount();

  native.waiting = 3;
  await render(NeedsYouRow);
  const row = page.getByRole("button", { name: "3 things need you" });
  await row.click();
  expect(tools.activeTool()).toBe("inbox");
  await expect.element(row).toHaveAttribute("aria-pressed", "true");
});

test("a private window shows no Needs you row", async () => {
  native.waiting = 2;
  native.kind = "incognito";
  const screen = await render(NeedsYouRow);
  await new Promise((resolve) => setTimeout(resolve, 50));
  expect(screen.container.querySelector("button")).toBeNull();
});

test("Search opens the launcher and shows its key quietly", async () => {
  await render(SearchRow);
  const row = page.getByRole("button", { name: "Search or enter an address" });
  await expect.element(row).toHaveTextContent("Search ⌘T");
  await row.click();
  expect(native.run).toHaveBeenCalledWith("launcher.toggle");
});
