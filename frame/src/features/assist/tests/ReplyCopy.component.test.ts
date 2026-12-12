import { tick } from "svelte";
import { afterEach, expect, test, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import "$styles/global.css";
import Reply from "../components/Reply.svelte";
import type { AssistSession } from "../lib/assist-session.svelte";
import type { Reply as ReplyModel } from "../lib/conversation";
import { reply, text } from "./fixtures";

vi.mock("$domain/tabs", async () => ({ tabs: (await import("./tabs-stub.svelte")).tabs }));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({});
});

afterEach(() => vi.useRealTimers());

/** Lets the clipboard promise and Svelte's flush settle. */
async function settle() {
  for (let turn = 0; turn < 4; turn++) await Promise.resolve();
  await tick();
}

test("a second copy keeps its confirmation for the full time", async () => {
  const writeText = vi.fn(async () => {});
  Object.defineProperty(navigator, "clipboard", { value: { writeText }, configurable: true });
  const session = { arrivals: {}, styles: null } as unknown as AssistSession;
  render(Reply, {
    reply: reply(2, [text("Three stand out.")]) as ReplyModel,
    session,
    latest: true,
    onwork: () => {},
  });
  const byName = (name: string) => page.getByRole("button", { name, exact: true });
  await expect.element(byName("Copy")).toBeVisible();

  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
  await byName("Copy").click();
  await settle();
  expect(writeText).toHaveBeenCalledTimes(1);
  expect(byName("Copied").element()).toBeTruthy();

  vi.advanceTimersByTime(1000);
  await byName("Copied").click();
  await settle();
  expect(writeText).toHaveBeenCalledTimes(2);

  // 700 ms after the second copy, the first copy's timer must not end it.
  vi.advanceTimersByTime(700);
  await settle();
  expect(byName("Copied").element()).toBeTruthy();

  // Its own 1600 ms are up: back to Copy.
  vi.advanceTimersByTime(900);
  await settle();
  expect(byName("Copy").element()).toBeTruthy();
});
