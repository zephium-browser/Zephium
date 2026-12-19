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

afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
});

/** Lets the clipboard promise and Svelte's flush settle. */
async function settle() {
  for (let turn = 0; turn < 4; turn++) await Promise.resolve();
  await tick();
}

function conversation(id: string) {
  return { conversation: { id }, arrivals: {}, styles: null } as unknown as AssistSession;
}

function show() {
  return render(Reply, {
    reply: reply(2, [text("Three stand out.")]) as ReplyModel,
    session: conversation("first"),
    latest: true,
    onwork: () => {},
  });
}
const byName = (name: string) => page.getByRole("button", { name, exact: true });

test("a failed retry replaces Copied with an explanation and leaves Copy available", async () => {
  const write = vi
    .spyOn(navigator.clipboard, "writeText")
    .mockResolvedValueOnce()
    .mockRejectedValueOnce(new DOMException("Blocked", "NotAllowedError"))
    .mockResolvedValueOnce();
  await show();
  await byName("Copy").click();
  await byName("Copied").click();
  await settle();
  expect(byName("Copied").query()).toBeNull();
  const error = page.getByRole("alert");
  await expect.element(error).toHaveTextContent("Could not copy. Select the text and copy it.");
  await byName("Copy").click();
  await expect.element(byName("Copied")).toBeVisible();
  expect(error.query()).toBeNull();
  expect(write).toHaveBeenLastCalledWith("Three stand out.");
});

test("a stalled write releases Copy without a second write or a late confirmation", async () => {
  let finish!: () => void;
  const write = vi
    .spyOn(navigator.clipboard, "writeText")
    .mockReturnValueOnce(new Promise<void>((done) => (finish = done)))
    .mockRejectedValueOnce(new Error("blocked"))
    .mockResolvedValueOnce();
  await show();
  const copy = byName("Copy").element() as HTMLButtonElement;
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
  copy.click();
  await vi.advanceTimersByTimeAsync(10_000);
  expect(copy.getAttribute("aria-disabled")).not.toBe("true");
  expect(page.getByRole("alert").query()).not.toBeNull();
  expect(write).toHaveBeenCalledExactlyOnceWith("Three stand out.");
  copy.click();
  await settle();
  finish();
  await settle();
  expect(byName("Copied").query()).toBeNull();
  expect(page.getByRole("alert").query()).not.toBeNull();
  copy.click();
  await settle();
  expect(write).toHaveBeenCalledTimes(3);
  expect(byName("Copied").query()).not.toBeNull();
});

test("repeated clicks while writing send one copy", async () => {
  let complete!: () => void;
  const write = vi
    .spyOn(navigator.clipboard, "writeText")
    .mockReturnValue(new Promise<void>((resolve) => (complete = resolve)));
  await show();
  const copy = byName("Copy").element() as HTMLButtonElement;
  copy.click();
  copy.click();
  await settle();
  expect(write).toHaveBeenCalledTimes(1);
  complete();
  await expect.element(byName("Copied")).toBeVisible();
});

test.each(["conversation", "text"])(
  "a late write cannot confirm a replacement with the same reply ID (%s)",
  async (change) => {
    let complete!: () => void;
    vi.spyOn(navigator.clipboard, "writeText").mockReturnValueOnce(
      new Promise<void>((resolve) => (complete = resolve)),
    );
    const screen = await show();
    await byName("Copy").click();
    if (change === "conversation") {
      await screen.rerender({ session: conversation("second") });
      await screen.rerender({ session: conversation("first") });
    } else {
      await screen.rerender({ reply: reply(2, [text("Different answer.")]) as ReplyModel });
    }
    complete();
    await settle();
    expect(byName("Copied").query()).toBeNull();
    expect(byName("Copy").element()).toBeTruthy();
  },
);

test("a refusal for the previous conversation leaves the new confirmation alone", async () => {
  let refuse!: (error: Error) => void;
  vi.spyOn(navigator.clipboard, "writeText")
    .mockReturnValueOnce(new Promise<void>((_, reject) => (refuse = reject)))
    .mockResolvedValueOnce();
  const screen = await show();
  await byName("Copy").click();
  await screen.rerender({ session: conversation("second") });
  await byName("Copy").click();
  await expect.element(byName("Copied")).toBeVisible();
  refuse(new Error("unavailable"));
  await settle();
  expect(page.getByRole("alert").query()).toBeNull();
  expect(byName("Copied").element()).toBeTruthy();
});

test("a second copy keeps its confirmation for the full time", async () => {
  const writeText = vi.spyOn(navigator.clipboard, "writeText").mockResolvedValue();
  await show();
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
