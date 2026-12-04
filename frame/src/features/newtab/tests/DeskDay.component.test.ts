import "$styles/global.css";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { cleanup, render } from "vitest-browser-svelte";
import { page } from "vitest/browser";
import DeskDay from "../components/DeskDay.svelte";

const state = vi.hoisted(() => ({ native: vi.fn() }));

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ blockerStats: state.native, timeCall: state.native });
});
const NOW = new Date(2026, 10, 29, 20, 0).getTime();

beforeEach(async () => {
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(NOW);
  await page.viewport(1280, 800);
  state.native.mockReset();
});

afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

test("an empty desk says what can be done here, and nothing else", async () => {
  const screen = await render(DeskDay, { agent: true });
  const line = screen.container.querySelector(".line")!;
  expect(line.textContent).toBe("Search, ask an agent, or put a note of your own on the desk.");
  expect(screen.container.querySelectorAll("button")).toHaveLength(0);
  screen.unmount();
  const plain = await render(DeskDay, { agent: false });
  expect(plain.container.querySelector(".line")?.textContent).toBe(
    "Search, open an address, or put a note of your own on the desk.",
  );
});

test("what waits for the person takes the line's place, and each part opens its place", async () => {
  const onfact = vi.fn();
  const quiet = await render(DeskDay, { facts: { decisions: 0 } });
  expect(quiet.container.querySelector(".fact")).toBeNull();
  quiet.unmount();

  const screen = await render(DeskDay, { facts: { decisions: 2, merged: 4 }, onfact });
  const line = screen.container.querySelector(".line")!;
  expect(line.textContent?.replace(/\s+/gu, " ").trim()).toBe("2 decisions, 4 PRs merged");
  await screen.getByRole("button", { name: "4 PRs merged" }).click();
  expect(onfact).toHaveBeenCalledWith("merged");
});
