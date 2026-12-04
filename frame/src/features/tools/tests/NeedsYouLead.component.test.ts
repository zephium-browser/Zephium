import "$styles/global.css";
import { afterEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page } from "vitest/browser";
import * as tools from "$session/tools.svelte";
import NeedsYouLead from "../components/NeedsYouLead.svelte";

const native = vi.hoisted(() => ({
  waiting: 0,
  kind: "default" as "default" | "incognito",
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ keymapEntries: async () => [] });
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

test("Tasks is headed by what needs you, in words, once something waits", async () => {
  native.waiting = 0;
  const quiet = await render(NeedsYouLead);
  await new Promise((resolve) => setTimeout(resolve, 50));
  expect(quiet.container.querySelector("button")).toBeNull();
  await quiet.unmount();

  native.waiting = 1;
  const one = await render(NeedsYouLead);
  await expect.element(page.getByRole("button", { name: "One thing needs you" })).toBeVisible();
  await one.unmount();

  native.waiting = 3;
  await render(NeedsYouLead);
  await page.getByRole("button", { name: "3 things need you" }).click();
  expect(tools.activeTool()).toBe("inbox");
});

test("a private window shows no Needs you lead", async () => {
  native.waiting = 2;
  native.kind = "incognito";
  const screen = await render(NeedsYouLead);
  await new Promise((resolve) => setTimeout(resolve, 50));
  expect(screen.container.querySelector("button")).toBeNull();
});
