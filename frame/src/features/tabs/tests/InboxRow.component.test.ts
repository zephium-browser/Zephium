import { afterEach, expect, test, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import "$styles/global.css";
import type { InboxCounts } from "$shared/ipc/bindings";
import { emitNativeEvent } from "$shared/testing/native-events";
import InboxRow from "../components/InboxRow.svelte";

const host = vi.hoisted(() => ({
  counts: null as InboxCounts | null,
  kind: "default",
  reads: 0,
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    inboxCall: async () => {
      host.reads++;
      return { kind: "counts", counts: host.counts } as never;
    },
  });
});
vi.mock("$domain/tabs", () => ({
  tabs: { profile: () => ({ id: "profile-a", name: "Personal", kind: host.kind }) },
}));

afterEach(() => {
  host.reads = 0;
  host.kind = "default";
  document.body.replaceChildren();
});

test("Needs you is tinted, the rest plain, and a change crossfades in", async () => {
  host.counts = { needs_you: 2, results: 1, updates: 1, captures: 1 };
  render(InboxRow, { onopen: () => {} });
  const row = page.getByRole("button", { name: "Inbox, 2 need you, 3 waiting" });
  await expect.element(row).toBeVisible();
  expect(row.element().querySelector(".needs")?.textContent).toBe("2");
  expect(row.element().querySelector(".rest")?.textContent).toBe("3");
  emitNativeEvent("systemChanged", {
    profile: "profile-a",
    topics: ["inbox"],
    counts: { needs_you: 0, results: 0, updates: 0, captures: 0 },
    today: null,
  });
  await expect.element(page.getByRole("button", { name: "Inbox", exact: true })).toBeVisible();
  expect(document.querySelector(".count")?.textContent).toBe("");
});

test("the rail shows a dot, and a private window reads no counts", async () => {
  host.counts = { needs_you: 1, results: 0, updates: 0, captures: 0 };
  render(InboxRow, { rail: true, onopen: () => {} });
  await expect.element(page.getByRole("button", { name: "Inbox, 1 needs you" })).toBeVisible();
  expect(document.querySelector(".dot")?.getAttribute("data-tone")).toBe("needs");
  document.body.replaceChildren();
  host.reads = 0;
  host.kind = "incognito";
  render(InboxRow, { onopen: () => {} });
  await expect.element(page.getByRole("button", { name: "Inbox", exact: true })).toBeVisible();
  expect(host.reads).toBe(0);
});
