import { afterEach, expect, test, vi } from "vitest";
import { page } from "vitest/browser";
import { cleanup, render } from "vitest-browser-svelte";
import "$styles/global.css";
import { sitePicture } from "$shared/testing/home-pictures";
import RequestText from "../components/cards/RequestText.svelte";
import type { CanvasItem } from "../lib/canvas-model";

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({});
});

const shots = "../../../../../target/look/run-fold";
afterEach(() => {
  cleanup();
  document.documentElement.dataset.theme = "dark";
});

const request: CanvasItem = {
  id: "objective-card",
  type: "objective",
  kind: "Request",
  title: "Compare the RTX 4090 and 5090 for running local models",
  detail: "",
  status: "",
  when: "9:40",
};

test("a folded run shows its answer, picture and sources under its words, and opens on a click", async () => {
  for (const theme of ["light", "dark"]) {
    document.documentElement.dataset.theme = theme;
    const onfold = vi.fn();
    const screen = await render(RequestText, {
      item: {
        ...request,
        light: {
          request: request.title,
          headline: "The 5090 runs 70B models at twice the speed; the 4090 is the better value.",
          picture: sitePicture("nvidia.com", "GeForce RTX 5090"),
          sources: 12,
          settled: true,
        },
      },
      selected: false,
      ontoggle: () => {},
      onfold,
    });
    screen.container.style.inlineSize = "360px";
    await expect.element(screen.getByText("12 sources", { exact: true })).toBeVisible();
    await page.screenshot({ path: `${shots}/folded-${theme}.png` });
    const open = screen.getByRole("button", { name: "Show the run" });
    await expect.element(open).toHaveAttribute("aria-expanded", "false");
    await open.click();
    expect(onfold).toHaveBeenCalledOnce();
    cleanup();
  }
});

test("a run opened again offers to fold back, and a run with nothing to show says only its words", async () => {
  const onfold = vi.fn();
  const screen = await render(RequestText, {
    item: { ...request, foldable: true },
    selected: false,
    ontoggle: () => {},
    onfold,
  });
  const fold = screen.getByRole("button", { name: "Fold the run" });
  await expect.element(fold).toHaveAttribute("aria-expanded", "true");
  await fold.click();
  expect(onfold).toHaveBeenCalledOnce();
  cleanup();
  const bare = await render(RequestText, {
    item: request,
    selected: false,
    ontoggle: () => {},
    onfold,
  });
  expect(bare.container.querySelector(".light")).toBeNull();
  expect(bare.container.querySelector("button")).toBeNull();
});
