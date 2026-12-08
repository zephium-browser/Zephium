import "$styles/global.css";
import { expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import ContextManifest from "../components/composer/ContextManifest.svelte";
import type { WorkContextDisclosureV1 } from "$shared/ipc/bindings";

const native = vi.hoisted(() => ({ preview: vi.fn() }));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ workContextPreview: native.preview });
});

const disclosure: WorkContextDisclosureV1 = {
  version: 1,
  environment: "env",
  environment_revision: "3",
  purpose: "public_read",
  total_bytes: 1500,
  items: [
    {
      element: "e-note",
      kind: "note",
      title: "Keyboard notes",
      revision: "12",
      digest: "a".repeat(64),
      bytes: 1000,
      truncated: false,
      visibility: "private",
    },
    {
      element: "e-art",
      kind: "artifact",
      title: "Keyboard comparison",
      revision: "art-9",
      digest: "b".repeat(64),
      bytes: 500,
      truncated: true,
      visibility: "public",
    },
  ],
};

test("each admitted object is a chip, its name and a cross, never a size or a visibility block", async () => {
  native.preview.mockResolvedValue({ kind: "admitted", disclosure });
  const onreview = vi.fn();
  const onremove = vi.fn();
  const selection = {
    environment: "env",
    items: [
      { element: "e-note", revision: "12" },
      { element: "e-art", revision: "art-9" },
    ],
  };
  const screen = await render(ContextManifest, {
    profile: "p",
    selection,
    purpose: "public_read",
    onreview,
    onremove,
  });
  const list = screen.getByRole("list", { name: "Using 2 selected objects as context" });
  await expect.element(list).toBeVisible();
  expect(native.preview).toHaveBeenCalledExactlyOnceWith("p", "public_read", selection);
  await expect.poll(() => onreview.mock.lastCall?.[0]).toBe(true);
  await expect.element(screen.getByText("Keyboard notes")).toBeVisible();
  await expect.element(screen.getByText("Keyboard comparison")).toBeVisible();
  // The review note rides in the chip's tooltip, not in a block of its own.
  expect(
    screen.getByText("Keyboard notes").element().closest(".chip")?.getAttribute("title"),
  ).toMatch(/Includes private objects/);
  const text = list.element().textContent ?? "";
  expect(text).not.toMatch(/KB|bytes|leaves|Private|Public|shortened/);
  await screen.getByRole("button", { name: "Remove Keyboard notes" }).click();
  expect(onremove).toHaveBeenCalledExactlyOnceWith("e-note");
  await screen.rerender({
    selection: { ...selection, items: selection.items.map((item) => ({ ...item })) },
  });
  await expect.element(screen.getByText("Keyboard notes")).toBeVisible();
  expect(native.preview).toHaveBeenCalledTimes(1);
  await screen.unmount();
});

test("past two objects the rest fold into a count named in its tooltip", async () => {
  const items = ["Alpha", "Beta", "Gamma", "Delta"].map((title, index) => ({
    ...disclosure.items[0]!,
    element: `e-${index}`,
    title,
  }));
  native.preview.mockResolvedValue({ kind: "admitted", disclosure: { ...disclosure, items } });
  const screen = await render(ContextManifest, {
    profile: "p",
    selection: {
      environment: "env",
      items: items.map((item) => ({ element: item.element, revision: "1" })),
    },
    purpose: "agent",
  });
  await expect.element(screen.getByText("Alpha")).toBeVisible();
  await expect.element(screen.getByText("Beta")).toBeVisible();
  await expect.element(screen.getByText("+2")).toHaveAttribute("title", "Gamma, Delta");
  expect(screen.getByText("Gamma").query()).toBeNull();
  await screen.unmount();
});

test("a stale selection is reported honestly instead of pretending admission", async () => {
  native.preview.mockResolvedValue({ kind: "refused", error: "conflict" });
  const onreview = vi.fn();
  const screen = await render(ContextManifest, {
    profile: "p",
    selection: { environment: "env", items: [{ element: "e-note", revision: "old" }] },
    purpose: "planning",
    onreview,
  });
  await expect.element(screen.getByText(/A selected object changed/)).toBeVisible();
  expect(screen.getByRole("button").query()).toBeNull();
  await expect.poll(() => onreview.mock.calls.length).toBe(1);
  expect(onreview).toHaveBeenLastCalledWith(false);
  await screen.unmount();
});
