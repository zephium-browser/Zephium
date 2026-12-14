import { expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import type { Component } from "svelte";
import Harness from "./Harness.svelte";
import Loaded from "./Loaded.svelte";

test("load failures are bounded presentation text and retry the actual loader", async () => {
  const loader = vi
    .fn()
    .mockRejectedValueOnce(new Error("private payload must not appear"))
    .mockResolvedValue({ default: Loaded });
  const screen = await render(Harness, { loader });
  await expect.element(screen.getByRole("alert")).toHaveTextContent("View unavailable");
  expect(screen.container.textContent).not.toContain("private payload");
  await screen.getByRole("button", { name: "Retry" }).click();
  await expect.element(screen.getByText("Ready", { exact: true })).toBeVisible();
  expect(loader).toHaveBeenCalledTimes(2);
});

test("retry waits for the view's missing stylesheet, even after reopening", async () => {
  const failed = document.createElement("link");
  failed.rel = "stylesheet";
  failed.dataset.viewSheet = "";
  failed.href = "/__missing__/lazy-view.css";
  const loader = vi
    .fn()
    .mockImplementationOnce(
      () =>
        new Promise((_resolve, reject) => {
          failed.addEventListener("error", () => reject(new Error("Unable to preload CSS")), {
            once: true,
          });
          document.head.append(failed);
        }),
    )
    .mockResolvedValue({ default: Loaded });
  const section = {};
  const first = await render(Harness, { loader, loaderKey: section });
  try {
    await expect.element(first.getByRole("alert")).toBeVisible();
    await first.getByRole("button", { name: "Retry" }).click();
    await expect.element(first.getByRole("alert")).toBeVisible();
    expect(loader).toHaveBeenCalledTimes(1);
    await first.unmount();

    // A different section can load while the first one's stylesheet is missing.
    const other = await render(Harness, {
      loader: async () => ({ default: Loaded }),
      loaderKey: {},
    });
    await expect.element(other.getByText("Ready")).toBeVisible();
    await other.unmount();
    failed.remove();
    failed.href = "data:text/css,.recovered-view{}";
    const next = await render(Harness, { loader: () => loader(), loaderKey: section });
    await expect.element(next.getByText("Ready")).toBeVisible();
    const sheets = document.head.querySelectorAll<HTMLLinkElement>("link[data-view-sheet]");
    expect(sheets).toHaveLength(1);
    expect(sheets[0]!.sheet).not.toBeNull();
    expect(loader).toHaveBeenCalledTimes(2);
    await next.unmount();
  } finally {
    for (const link of document.head.querySelectorAll("link[data-view-sheet]")) link.remove();
  }
});

test("a stale loader result cannot replace the newer view", async () => {
  let finish!: (module: { default: Component<{ label: string }> }) => void;
  const old = new Promise<{ default: Component<{ label: string }> }>((resolve) => {
    finish = resolve;
  });
  const screen = await render(Harness, { loader: () => old });
  await expect.element(screen.getByRole("status")).toHaveTextContent("Loading view");
  await screen.rerender({ loader: async () => ({ default: Loaded }) });
  await expect.element(screen.getByText("Ready", { exact: true })).toBeVisible();
  finish({
    default: (() => {
      throw new Error("stale view mounted");
    }) as Component<{ label: string }>,
  });
  await Promise.resolve();
  await expect.element(screen.getByText("Ready", { exact: true })).toBeVisible();
});
