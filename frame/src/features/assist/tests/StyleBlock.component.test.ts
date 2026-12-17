import { expect, test, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import "$styles/global.css";
import type { PageStyleProposalV1 } from "$shared/ipc/bindings";
import StyleBlock from "../components/blocks/StyleBlock.svelte";

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({});
});

const PROPOSAL: PageStyleProposalV1 = {
  id: null,
  summary: "Stories as cards",
  site: "ycombinator.com",
  rules: 14,
  state: "proposed",
};

function show(ondecide: () => Promise<boolean>) {
  render(StyleBlock, {
    style: PROPOSAL,
    stored: undefined,
    ondecide,
    ontoggle: () => {},
    onremove: () => {},
  });
  return page.getByRole("button", { name: "Apply", exact: true });
}

test("a decision that does not reach the app gives the style controls back", async () => {
  const apply = show(async () => false);
  await apply.click();
  await expect.element(apply).toBeEnabled();
  await expect
    .element(page.getByRole("alert"))
    .toHaveTextContent("Couldn’t send your choice. Try again.");
});

test("a delivered decision keeps the controls answered", async () => {
  const apply = show(async () => true);
  await apply.click();
  await expect.element(apply).toBeDisabled();
  await expect.element(page.getByRole("button", { name: "Discard", exact: true })).toBeDisabled();
});
