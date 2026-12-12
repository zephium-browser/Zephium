import { expect, test } from "vitest";
import { render } from "vitest-browser-svelte";
import { toolSession } from "$session/tool-drafts.svelte";
import ToolScrollStage from "./ToolScrollStage.svelte";

const profile = "scroll-regression";

test("a reopened tool returns to where it was left once its body loads", async () => {
  const first = await render(ToolScrollStage, { profile });
  const content = first.container.querySelector<HTMLElement>(".shared-tool-content")!;
  await expect.poll(() => content.scrollHeight).toBeGreaterThan(content.clientHeight);

  content.scrollTop = 220;
  content.dispatchEvent(new Event("scroll"));
  expect(toolSession(profile, "downloads").scrollTop).toBe(220);
  // Let the browser's own scroll event land while the frame still listens.
  await new Promise((resolve) => requestAnimationFrame(resolve));
  await first.unmount();

  const second = await render(ToolScrollStage, { profile });
  const reopened = second.container.querySelector<HTMLElement>(".shared-tool-content")!;
  await expect.poll(() => reopened.scrollHeight).toBeGreaterThan(reopened.clientHeight);
  expect(reopened.scrollTop).toBe(220);
});

test("input on the header cancels a pending scroll restore", async () => {
  const owner = "header-input";
  toolSession(owner, "downloads").scrollTop = 220;
  const screen = await render(ToolScrollStage, { profile: owner });
  const header = screen.container.querySelector("header")!;
  header.dispatchEvent(new KeyboardEvent("keydown", { key: "Tab", bubbles: true }));
  const content = screen.container.querySelector<HTMLElement>(".shared-tool-content")!;
  await expect.poll(() => content.scrollHeight).toBeGreaterThan(content.clientHeight);
  expect(content.scrollTop).toBe(0);
});
