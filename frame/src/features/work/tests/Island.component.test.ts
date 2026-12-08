import "$styles/global.css";
import { afterEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { userEvent } from "vitest/browser";
import { setAgentLive } from "../lib/agent-live.svelte";
import IslandStage from "./IslandStage.svelte";

afterEach(() => setAgentLive(null));

const island = () => document.querySelector<HTMLElement>("[data-island]")!;
const toolsHidden = () => island().querySelector(".tools")!.hasAttribute("hidden");

test("idle, the island is its tools beside the line", async () => {
  const screen = await render(IslandStage);
  setAgentLive({ working: false, waiting: false, line: "Ready" });
  await expect.poll(toolsHidden).toBe(false);
  expect(island().dataset.working).toBeUndefined();
  await screen.unmount();
});

test("at work, the line stands alone; done, it stays until a move on the desk puts it away", async () => {
  const screen = await render(IslandStage);
  setAgentLive({ working: true, waiting: false, line: "Reading airbnb.com" });
  await expect.poll(toolsHidden).toBe(true);

  const rest = vi.fn(() =>
    setAgentLive({ working: false, waiting: false, line: "Done · 4 sources", told: false }),
  );
  setAgentLive({ working: false, waiting: false, line: "Done · 4 sources", told: true, rest });
  await expect.poll(() => island().dataset.told).toBe("true");
  expect(toolsHidden()).toBe(true);

  // Its own controls and a lone modifier key leave it standing.
  await screen.getByRole("button", { name: "Follow up" }).click();
  await userEvent.keyboard("{Shift}");
  expect(rest).not.toHaveBeenCalled();

  await screen.getByRole("button", { name: "Desk" }).click();
  expect(rest).toHaveBeenCalledTimes(1);
  await expect.poll(toolsHidden).toBe(false);
  expect(island().dataset.told).toBeUndefined();
  await screen.unmount();
});

test.each([
  ["a wheel", () => window.dispatchEvent(new WheelEvent("wheel", { deltaY: 40 }))],
  ["a key", () => window.dispatchEvent(new KeyboardEvent("keydown", { key: "v" }))],
])("%s on the desk puts a finished line away", async (_, act) => {
  const screen = await render(IslandStage);
  const rest = vi.fn();
  setAgentLive({ working: false, waiting: false, line: "Done", told: true, rest });
  await expect.poll(() => island().dataset.told).toBe("true");
  act();
  expect(rest).toHaveBeenCalledTimes(1);
  await screen.unmount();
});

test("no listener waits on the desk once nothing is told", async () => {
  const add = vi.spyOn(window, "addEventListener");
  const screen = await render(IslandStage);
  setAgentLive({ working: true, waiting: false, line: "Thinking" });
  await expect.poll(toolsHidden).toBe(true);
  expect(add.mock.calls.filter(([type]) => type === "wheel")).toHaveLength(0);
  await screen.unmount();
  add.mockRestore();
});
