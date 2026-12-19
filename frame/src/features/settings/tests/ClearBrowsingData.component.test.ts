import "$styles/global.css";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page, userEvent } from "vitest/browser";
import ClearBrowsingData from "../components/ClearBrowsingData.svelte";

const native = vi.hoisted(() => ({ call: vi.fn(), switchProfile: (_id: string) => {} }));

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ browsingDataCall: native.call as never });
});
vi.mock("$domain/tabs", async () => {
  const { SvelteMap } = await import("svelte/reactivity");
  const active = new SvelteMap([["id", "profile"]]);
  native.switchProfile = (id) => active.set("id", id);
  return { tabs: { profile: () => ({ id: active.get("id") }) } };
});

beforeEach(() => native.switchProfile("profile"));

afterEach(async () => {
  vi.useRealTimers();
  if (page.getByRole("dialog").query()) await userEvent.keyboard("{Escape}");
  native.call.mockReset();
});

async function open() {
  const screen = await render(ClearBrowsingData);
  await screen.getByRole("button", { name: "Clear…" }).click();
  return { screen, dialog: page.getByRole("dialog") };
}

test("the dialog offers four kinds with history, cookies and cache chosen", async () => {
  const { dialog } = await open();

  await expect.element(dialog.getByRole("checkbox")).toHaveLength(4);
  await expect.element(dialog.getByRole("checkbox", { name: "Browsing history" })).toBeChecked();
  await expect
    .element(dialog.getByRole("checkbox", { name: "Cookies and site data" }))
    .toBeChecked();
  await expect
    .element(dialog.getByRole("checkbox", { name: "Cached images and files" }))
    .toBeChecked();
  await expect.element(dialog.getByRole("checkbox", { name: "Download list" })).not.toBeChecked();
  await expect.element(dialog.getByLabelText("Time range")).toHaveTextContent("Last hour");
});

test("clearing sends the chosen range and exactly the chosen kinds", async () => {
  native.call.mockResolvedValue({ kind: "cleared" });
  const { dialog } = await open();

  await dialog.getByLabelText("Time range").click();
  await page.getByRole("option", { name: "Last 4 weeks" }).click();
  await dialog.getByRole("checkbox", { name: "Cached images and files" }).click();
  await dialog.getByRole("checkbox", { name: "Download list" }).click();
  await dialog.getByRole("button", { name: "Clear data" }).click();

  expect(native.call).toHaveBeenCalledExactlyOnceWith("profile", {
    kind: "clear",
    range: "four_weeks",
    history: true,
    cookies: true,
    cache: false,
    downloads: true,
  });
  await expect.element(page.getByRole("status")).toHaveTextContent("Browsing data cleared.");
  await expect.element(page.getByRole("dialog")).not.toBeInTheDocument();
});

test("every time range is offered", async () => {
  const { dialog } = await open();
  await dialog.getByLabelText("Time range").click();
  for (const name of ["Last hour", "Last 24 hours", "Last 7 days", "Last 4 weeks", "All time"])
    await expect.element(page.getByRole("option", { name })).toBeVisible();
  await userEvent.keyboard("{Escape}");
  await expect.element(dialog.getByLabelText("Time range")).toHaveFocus();
});

test("time range options receive pointer input above the dialog", async () => {
  const { dialog } = await open();
  await dialog.getByLabelText("Time range").click();
  const option = page.getByRole("option", { name: "All time", exact: true });
  await expect.element(option).toBeVisible();
  await vi.waitFor(() => {
    const row = option.element();
    const box = row.getBoundingClientRect();
    expect(
      row.contains(document.elementFromPoint(box.x + box.width / 2, box.y + box.height / 2)),
    ).toBe(true);
  });
  await option.click();
  await expect.element(dialog.getByLabelText("Time range")).toHaveTextContent("All time");
  await expect.element(dialog).toBeVisible();
  expect(native.call).not.toHaveBeenCalled();
});

test("nothing chosen leaves nothing to clear", async () => {
  const { dialog } = await open();
  for (const name of ["Browsing history", "Cookies and site data", "Cached images and files"])
    await dialog.getByRole("checkbox", { name }).click();

  await expect.element(dialog.getByRole("button", { name: "Clear data" })).toBeDisabled();
  expect(native.call).not.toHaveBeenCalled();
});

test.each([
  [
    "the engine did not finish",
    () => native.call.mockResolvedValue({ kind: "error", error: "failed" }),
  ],
  [
    "the engine was unavailable",
    () => native.call.mockResolvedValue({ kind: "error", error: "unavailable" }),
  ],
  ["the call was lost", () => native.call.mockRejectedValue(new Error("offline"))],
  ["the reply was empty", () => native.call.mockResolvedValue(null)],
])("a clear that fails because %s keeps the dialog open and says so", async (_, fail) => {
  fail();
  const { screen, dialog } = await open();
  await dialog.getByRole("button", { name: "Clear data" }).click();
  await expect.element(page.getByRole("alert")).toHaveTextContent("Couldn't clear everything");
  await expect.element(page.getByRole("dialog")).toBeVisible();
  expect(screen.container.textContent).not.toContain("Browsing data cleared.");
});

function holdClear() {
  let finish!: (reply: { kind: "cleared" | "partly_cleared" }) => void;
  native.call.mockReturnValueOnce(new Promise((resolve) => (finish = resolve)));
  return finish;
}

test("a profile switch retires the confirmation before the dialog redraws", async () => {
  native.call.mockResolvedValue({ kind: "cleared" });
  const { screen, dialog } = await open();
  await dialog.getByLabelText("Time range").click();
  await page.getByRole("option", { name: "All time" }).click();
  await dialog.getByRole("checkbox", { name: "Download list" }).click();
  const confirm = dialog.getByRole("button", { name: "Clear data" }).element() as HTMLButtonElement;

  native.switchProfile("other");
  confirm.click();
  expect(native.call).not.toHaveBeenCalled();
  await expect.element(dialog).not.toBeInTheDocument();

  await screen.getByRole("button", { name: "Clear…" }).click();
  await expect.element(dialog.getByLabelText("Time range")).toHaveTextContent("Last hour");
  await expect.element(dialog.getByRole("checkbox", { name: "Download list" })).not.toBeChecked();
  await dialog.getByRole("button", { name: "Clear data" }).click();
  expect(native.call).toHaveBeenCalledExactlyOnceWith(
    "other",
    expect.objectContaining({ range: "hour" }),
  );
  await expect.element(screen.getByRole("status")).toHaveTextContent("Browsing data cleared.");
  native.switchProfile("profile");
  await expect.element(screen.getByRole("status")).not.toBeInTheDocument();
});

test("returning to a profile cannot let an old reply close a new confirmation", async () => {
  const finish = holdClear();
  const { screen, dialog } = await open();
  await dialog.getByLabelText("Time range").click();
  await page.getByRole("option", { name: "All time" }).click();
  const confirm = dialog.getByRole("button", { name: "Clear data" });
  await confirm.click();
  native.switchProfile("other");
  await expect.element(dialog).not.toBeInTheDocument();
  native.switchProfile("profile");
  await screen.getByRole("button", { name: "Clear…" }).click();
  (confirm.element() as HTMLButtonElement).click();
  expect(native.call).toHaveBeenCalledTimes(1);
  await expect.element(confirm).toBeDisabled();
  await expect.element(dialog.getByLabelText("Time range")).toHaveTextContent("All time");
  finish({ kind: "cleared" });
  await new Promise(requestAnimationFrame);

  await expect.element(confirm).toBeEnabled();
  await expect.element(dialog.getByLabelText("Time range")).toHaveTextContent("Last hour");
  expect(native.call).toHaveBeenCalledTimes(1);
  expect(screen.getByRole("status").query()).toBeNull();
});

test("closing a pending clear cannot change its choices or start a second request", async () => {
  const finish = holdClear();
  const { screen, dialog } = await open();
  const submit = dialog.getByRole("button", { name: "Clear data" });
  await submit.click();
  await expect.element(submit).toBeDisabled();
  await expect.element(dialog.getByLabelText("Time range")).toBeDisabled();
  await expect.element(dialog.getByRole("checkbox", { name: "Download list" })).toBeDisabled();
  await userEvent.keyboard("{Escape}");
  const trigger = screen.getByRole("button", { name: "Clear…" });
  await expect.element(trigger).toHaveFocus();
  await trigger.click();
  await expect.element(submit).toBeDisabled();
  await dialog.getByRole("button", { name: "Close", exact: true }).click();
  await expect.element(trigger).toHaveFocus();
  finish({ kind: "partly_cleared" });
  await expect.element(screen.getByRole("alert")).toHaveTextContent("Couldn't clear everything");
  await trigger.click();
  await expect.element(submit).toBeEnabled();
  expect(native.call).toHaveBeenCalledTimes(1);
});

test("a lost clear reply releases the form without repeating the request", async () => {
  const finish = holdClear();
  const { screen, dialog } = await open();
  const submit = dialog.getByRole("button", { name: "Clear data" });
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
  (submit.element() as HTMLButtonElement).click();
  await vi.advanceTimersByTimeAsync(50000);
  vi.useRealTimers();
  finish({ kind: "cleared" });
  await new Promise(requestAnimationFrame);
  await expect.element(dialog.getByRole("alert")).toHaveTextContent("Couldn't clear everything");
  await expect.element(submit).toBeEnabled();
  expect(screen.getByRole("status").query()).toBeNull();
  expect(native.call).toHaveBeenCalledTimes(1);
  await dialog.getByRole("button", { name: "Cancel" }).click();
  await expect.element(dialog).not.toBeInTheDocument();
  expect(screen.getByRole("alert").query()).toBeNull();
});

test("a private window says it has nothing to clear", async () => {
  native.call.mockResolvedValue({ kind: "error", error: "private" });
  const { dialog } = await open();
  await dialog.getByRole("button", { name: "Clear data" }).click();
  await expect
    .element(page.getByRole("alert"))
    .toHaveTextContent("A private window keeps nothing to clear.");
});
