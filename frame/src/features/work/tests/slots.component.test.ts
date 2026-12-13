import { afterEach, expect, it, vi } from "vitest";
import type { Component } from "svelte";
import { loadView, loadedView } from "../components/run/slots";

const view = (() => null) as unknown as Component<Record<string, unknown>>;

afterEach(() => {
  for (const link of document.head.querySelectorAll("link[data-test-sheet]")) link.remove();
});

function failedSheet(href: string): HTMLLinkElement {
  const link = document.createElement("link");
  link.rel = "stylesheet";
  link.href = href;
  link.dataset.testSheet = "";
  document.head.append(link);
  link.dispatchEvent(new Event("error"));
  return link;
}

/** A view whose first import fails on its own stylesheet, as Vite's preload does. */
function failingOnce(href: string): {
  loader: () => Promise<{ default: typeof view }>;
  sheet: () => HTMLLinkElement | undefined;
} {
  let calls = 0;
  let sheet: HTMLLinkElement | undefined;
  return {
    loader: async () => {
      calls++;
      if (calls === 1) {
        sheet = failedSheet(href);
        throw new Error(`Unable to preload CSS for ${href}`);
      }
      return { default: view };
    },
    sheet: () => sheet,
  };
}

it("a retried view waits for the stylesheet that failed to load", async () => {
  const { loader, sheet } = failingOnce("data:text/css,.slot-sheet{}");
  await loadView(loader);
  expect(loadedView(loader)).toBe(view);
  expect(sheet()?.isConnected).toBe(false);
  const again = [...document.head.querySelectorAll("link[data-test-sheet]")];
  expect(again).toHaveLength(1);
  expect((again[0] as HTMLLinkElement).sheet).not.toBeNull();
});

it("after retries run out, the next row still waits for the missing stylesheet", async () => {
  const { loader, sheet } = failingOnce("/__missing__/slot-sheet.css");
  await expect(loadView(loader)).rejects.toThrow("slot-sheet.css");
  expect(loadedView(loader)).toBeNull();

  // A later row asks for the same module once the sheet is available again.
  const failed = sheet()!;
  failed.remove();
  failed.href = "data:text/css,.recovered-sheet{}";
  await loadView(loader);
  expect(loadedView(loader)).toBe(view);
  const links = document.head.querySelectorAll<HTMLLinkElement>("link[data-test-sheet]");
  expect(links).toHaveLength(1);
  expect(links[0]!.sheet).not.toBeNull();
});

it("a synchronous failure stops observing stylesheets before the retry", async () => {
  const loader = vi
    .fn(async () => ({ default: view }))
    .mockImplementationOnce(() => {
      throw new Error("module unavailable");
    });
  const request = loadView(loader);
  const other = failedSheet("data:text/css,.unrelated{}");
  await request;
  expect(loadedView(loader)).toBe(view);
  expect(other.isConnected).toBe(true);
});

it("another view's failing stylesheet does not hold a view back", async () => {
  const broken = failingOnce("/__missing__/other-sheet.css");
  const failed = expect(loadView(broken.loader)).rejects.toThrow("other-sheet.css");
  const fine = failingOnce("data:text/css,.fine-sheet{}");
  await loadView(fine.loader);
  expect(loadedView(fine.loader)).toBe(view);
  await failed;
  expect(loadedView(broken.loader)).toBeNull();
});
