import { afterEach, expect, test, vi } from "vitest";
import { userEvent } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import type { Settlement } from "$domain/operations";
import { spaceFixture } from "$shared/testing/fixtures";
import SpaceEditor from "../components/SpaceEditor.svelte";

const native = vi.hoisted(() => ({
  update: vi.fn<typeof import("$domain/tabs").tabs.updateSpace>(),
  remove: vi.fn<typeof import("$domain/tabs").tabs.deleteSpace>(),
  profile: "personal",
}));
vi.mock("$domain/tabs", () => ({
  tabs: {
    updateSpace: native.update,
    deleteSpace: native.remove,
    profile: () => ({ id: native.profile }),
  },
}));

const applied: Settlement = { outcome: "applied", disposition: null };
const denied: Settlement = { outcome: "rejected", disposition: null };

function later() {
  let reply!: (result: Settlement) => void;
  const promise = new Promise<Settlement>((resolve) => (reply = resolve));
  return { promise, reply };
}

async function edit() {
  native.update.mockResolvedValue(applied);
  const close = vi.fn();
  const screen = await render(SpaceEditor, {
    space: spaceFixture("studio", "Studio"),
    deletable: true,
    onclose: close,
  });
  const name = screen.getByRole("textbox", { name: "Name" });
  const done = screen.getByRole("button", { name: "Done" });
  return { screen, close, name, done };
}

afterEach(() => {
  native.update.mockReset();
  native.remove.mockReset();
  native.profile = "personal";
});

test("Done waits for the name and keeps it available to retry after a refusal", async () => {
  const first = later();
  native.update.mockReturnValueOnce(first.promise).mockResolvedValueOnce(applied);
  const { screen, close, name, done } = await edit();
  await name.fill("Atelier");
  await done.click();
  expect(native.update).toHaveBeenCalledOnce();
  expect(close).not.toHaveBeenCalled();

  first.reply(denied);
  await expect.element(screen.getByRole("alert")).toBeVisible();
  await expect.element(name).toHaveValue("Atelier");
  expect(close).not.toHaveBeenCalled();
  await done.click();
  await expect.poll(() => close.mock.calls).toEqual([[true]]);
  expect(native.update).toHaveBeenCalledTimes(2);
  expect(native.update).toHaveBeenLastCalledWith("studio", "Atelier", expect.anything());
});

test.each([
  denied,
  { outcome: "failed", reason: "timeout" },
  { outcome: "deferred", disposition: null },
] satisfies Settlement[])("one click on Done sends one update on $outcome", async (result) => {
  native.update.mockResolvedValueOnce(result);
  const { screen, close, name, done } = await edit();
  // Keep the 450 ms autosave from spending the first reply before Done.
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
  try {
    await name.fill("Atelier");
    await done.click();
    await vi.advanceTimersByTimeAsync(450);
  } finally {
    vi.useRealTimers();
  }
  await expect.element(screen.getByRole("alert")).toBeVisible();
  expect(native.update).toHaveBeenCalledOnce();
  expect(close).not.toHaveBeenCalled();
});

test("Enter waits for the last edit queued behind an earlier save", async () => {
  const first = later();
  const last = later();
  native.update.mockReturnValueOnce(first.promise).mockReturnValueOnce(last.promise);
  const { screen, close, name } = await edit();
  await screen.getByRole("radio", { name: "Color 7" }).click();
  await name.fill("Atelier");
  await userEvent.keyboard("{Enter}");
  expect(close).not.toHaveBeenCalled();
  expect(native.update).toHaveBeenCalledOnce();
  first.reply(denied);
  await expect.poll(() => native.update.mock.calls.length).toBe(2);
  expect(native.update).toHaveBeenLastCalledWith("studio", "Atelier", {
    icon: null,
    color: 6,
    theme: null,
  });
  expect(close).not.toHaveBeenCalled();
  last.reply({ outcome: "no_op", disposition: null });
  await expect.poll(() => close.mock.calls).toEqual([[true]]);
});

test("a broken reply releases Done for another attempt", async () => {
  native.update.mockRejectedValueOnce(new Error("disconnected")).mockResolvedValueOnce(applied);
  const { screen, close, name, done } = await edit();
  await name.fill("Studio 2");
  await userEvent.keyboard("{Enter}");
  await expect.element(screen.getByRole("alert")).toBeVisible();
  expect(close).not.toHaveBeenCalled();
  await done.click();
  await expect.poll(() => close.mock.calls).toEqual([[true]]);
});

test("Escape while saving restores the original once and cancels Done", async () => {
  const first = later();
  native.update.mockReturnValueOnce(first.promise);
  const { close, name, done } = await edit();
  await name.fill("Atelier");
  await done.click();
  await userEvent.keyboard("{Escape}");
  first.reply(applied);
  await expect.poll(() => native.update.mock.calls.length).toBe(2);
  expect(native.update).toHaveBeenLastCalledWith("studio", "Studio", expect.anything());
  expect(close.mock.calls).toEqual([[false]]);
});

test("a reply after unmount cannot close the next editor", async () => {
  const first = later();
  native.update.mockReturnValueOnce(first.promise);
  const { screen, close, name, done } = await edit();
  await name.fill("Atelier");
  await done.click();
  await screen.unmount();
  first.reply(applied);
  await first.promise;
  expect(close).not.toHaveBeenCalled();
});

test("a profile switch drops a queued name when the editor leaves", async () => {
  const { screen, close, name } = await edit();
  await name.fill("Atelier");
  native.profile = "different";
  await screen.unmount();
  expect(native.update).not.toHaveBeenCalled();
  expect(close).not.toHaveBeenCalled();
});

test("a later edit cancels the pending close", async () => {
  const first = later();
  native.update.mockReturnValueOnce(first.promise).mockResolvedValueOnce(applied);
  const { close, name, done } = await edit();
  await name.fill("Atelier");
  await done.click();
  await name.fill("Personal");
  first.reply(applied);
  await first.promise;
  expect(close).not.toHaveBeenCalled();
  await done.click();
  await expect.poll(() => close.mock.calls).toEqual([[true]]);
  expect(native.update).toHaveBeenLastCalledWith("studio", "Personal", expect.anything());
});

test("a failed deletion keeps confirmation open and releases its button", async () => {
  const first = later();
  native.remove.mockReturnValueOnce(first.promise).mockResolvedValueOnce(applied);
  const { screen, close } = await edit();
  await screen.getByRole("button", { name: "Delete…" }).click();
  const confirm = screen.getByRole("button", { name: "Delete Space" });
  await confirm.click();
  await userEvent.keyboard("{Escape}");
  await expect.element(confirm).toBeDisabled();
  first.reply(denied);
  await expect.element(screen.getByRole("alert")).toBeVisible();
  expect(close).not.toHaveBeenCalled();
  await confirm.click();
  await expect.poll(() => close.mock.calls).toEqual([[true]]);
  expect(native.remove).toHaveBeenCalledTimes(2);
});

test("confirmation waits for the queued name before deleting", async () => {
  const nameReply = later();
  native.update.mockReturnValueOnce(nameReply.promise);
  native.remove.mockResolvedValueOnce(applied);
  const { screen, close, name } = await edit();
  await name.fill("New name");
  await screen.getByRole("button", { name: "Delete…" }).click();
  const confirm = screen.getByRole("button", { name: "Delete Space" });
  await expect.element(confirm).toBeDisabled();
  expect(native.remove).not.toHaveBeenCalled();
  nameReply.reply(applied);
  await expect.element(confirm).toBeEnabled();
  await confirm.click();
  await expect.poll(() => close.mock.calls).toEqual([[true]]);
  expect(native.remove).toHaveBeenCalledExactlyOnceWith("studio");
});

test("canceling a refused removal does not repeat the last save", async () => {
  native.remove.mockRejectedValueOnce(new Error("disconnected"));
  const { screen, close, done } = await edit();
  await screen.getByRole("button", { name: "Delete…" }).click();
  await screen.getByRole("button", { name: "Delete Space" }).click();
  await expect.element(screen.getByRole("alert")).toBeVisible();
  await screen.getByRole("button", { name: "Cancel" }).click();
  await done.click();
  expect(close.mock.calls).toEqual([[true]]);
  expect(native.update).not.toHaveBeenCalled();
});
