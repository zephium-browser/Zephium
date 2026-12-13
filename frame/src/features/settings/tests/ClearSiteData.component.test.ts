import { afterEach, expect, test, vi } from "vitest";
import { tick } from "svelte";
import { render } from "vitest-browser-svelte";
import { page } from "vitest/browser";
import { clearRequest } from "$domain/site-data";
import * as notices from "$session/notice.svelte";
import ClearSiteData from "../components/ClearSiteData.svelte";

const native = vi.hoisted(() => ({
  owner: "profile",
  call: vi.fn(),
  modal: vi.fn(async (_open: boolean) => {}),
}));

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ browsingDataCall: native.call as never, chromeModal: native.modal });
});
vi.mock("$domain/tabs", () => ({ tabs: { profile: () => ({ id: native.owner }) } }));

afterEach(() => {
  native.owner = "profile";
  const notice = notices.notice();
  if (notice) notices.dismiss(notice.id);
  native.call.mockReset();
  native.modal.mockClear();
  clearRequest.dismiss();
});

test("nothing is shown until a command asks to clear a site's data", async () => {
  await render(ClearSiteData);
  await expect.element(page.getByRole("dialog")).not.toBeInTheDocument();
  expect(native.call).not.toHaveBeenCalled();
});

test("the dialog names the site and only clears it once confirmed", async () => {
  native.call.mockResolvedValue({ kind: "cleared" });
  await render(ClearSiteData);
  clearRequest.ask("https://www.example.com/a/b?c=d");

  const dialog = page.getByRole("dialog");
  await expect.element(dialog).toHaveTextContent("Clear data for www.example.com?");
  expect(native.call).not.toHaveBeenCalled();

  await dialog.getByRole("button", { name: "Clear data" }).click();

  expect(native.call).toHaveBeenCalledExactlyOnceWith("profile", {
    kind: "forget_page",
    origin: "https://www.example.com",
  });
  await expect.element(page.getByRole("dialog")).not.toBeInTheDocument();
  expect(notices.notice()?.text).toBe("Cleared the data of www.example.com");
});

test("a clear the engine could only partly do closes and says some data is left", async () => {
  native.call.mockResolvedValue({ kind: "partly_cleared" });
  await render(ClearSiteData);
  clearRequest.ask("https://example.com/");

  await page.getByRole("button", { name: "Clear data" }).click();

  await expect.element(page.getByRole("dialog")).not.toBeInTheDocument();
  expect(notices.notice()?.text).toBe(
    "Cleared the data of example.com, but some couldn't be removed",
  );
});

test("cancelling clears nothing and closes the dialog", async () => {
  await render(ClearSiteData);
  clearRequest.ask("https://example.com/");

  await page.getByRole("button", { name: "Cancel" }).click();

  await expect.element(page.getByRole("dialog")).not.toBeInTheDocument();
  expect(native.call).not.toHaveBeenCalled();
  expect(clearRequest.pending()).toBeNull();
});

test("a clear that fails keeps the dialog open and names the site", async () => {
  native.call.mockResolvedValue({ kind: "error", error: "failed" });
  await render(ClearSiteData);
  clearRequest.ask("https://example.com/");

  await page.getByRole("button", { name: "Clear data" }).click();

  await expect
    .element(page.getByRole("alert"))
    .toHaveTextContent("Couldn't clear the data of example.com");
  await expect.element(page.getByRole("dialog")).toBeVisible();
  await page.getByRole("button", { name: "Cancel" }).click();
});

test("a private window says it has nothing to clear", async () => {
  native.call.mockResolvedValue({ kind: "error", error: "private" });
  await render(ClearSiteData);
  clearRequest.ask("https://example.com/");

  await page.getByRole("button", { name: "Clear data" }).click();

  await expect
    .element(page.getByRole("alert"))
    .toHaveTextContent("A private window keeps nothing to clear.");
  await page.getByRole("button", { name: "Cancel" }).click();
});

test("pages leave the screen while the dialog is open, and come back when it closes", async () => {
  await render(ClearSiteData);
  clearRequest.ask("https://www.example.com/");
  await expect.element(page.getByRole("dialog")).toBeVisible();
  await expect.poll(() => native.modal.mock.calls.at(-1)).toEqual([true]);

  await page.getByRole("button", { name: "Cancel" }).click();
  await expect.poll(() => native.modal.mock.calls.at(-1)).toEqual([false]);
  expect(native.call).not.toHaveBeenCalled();
});

test.each(["cleared", "partly_cleared", "error"] as const)(
  "a late %s result belongs only to the confirmation that sent it",
  async (kind) => {
    let finish!: () => void;
    native.call.mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          finish = () => resolve(kind === "error" ? { kind, error: "failed" } : { kind });
        }),
    );
    await render(ClearSiteData);
    clearRequest.ask("https://first.example/path");
    await page.getByRole("button", { name: "Clear data" }).click();
    expect(native.call).toHaveBeenCalledTimes(1);

    clearRequest.ask("https://second.example/");
    await expect
      .element(page.getByRole("dialog"))
      .toHaveTextContent("Clear data for second.example?");
    finish();
    await new Promise((resolve) => requestAnimationFrame(resolve));
    await expect
      .element(page.getByRole("dialog"))
      .toHaveTextContent("Clear data for second.example?");
    await expect.element(page.getByRole("button", { name: "Clear data" })).toBeEnabled();
    await expect.element(page.getByRole("alert")).not.toBeInTheDocument();
    expect(notices.notice()).toBeNull();
    await page.getByRole("button", { name: "Cancel" }).click();
    expect(native.call).toHaveBeenCalledTimes(1);
  },
);

test("an unavailable response leaves the site named and requires another confirmation", async () => {
  native.call.mockRejectedValueOnce(new Error("unavailable"));
  await render(ClearSiteData);
  clearRequest.ask("https://example.com/");
  await page.getByRole("button", { name: "Clear data" }).click();
  await expect
    .element(page.getByRole("alert"))
    .toHaveTextContent("Couldn't clear the data of example.com");
  expect(native.call).toHaveBeenCalledTimes(1);
  await page.getByRole("button", { name: "Cancel" }).click();
  clearRequest.ask("https://other.example/");
  await expect.element(page.getByRole("dialog")).toHaveTextContent("Clear data for other.example?");
  await expect.element(page.getByRole("alert")).not.toBeInTheDocument();
  await page.getByRole("button", { name: "Cancel" }).click();
  expect(native.call).toHaveBeenCalledTimes(1);
});

test("the confirmation never submits a clear for a different profile", async () => {
  await render(ClearSiteData);
  clearRequest.ask("https://example.com/");
  const button = page.getByRole("button", { name: "Clear data" });
  await expect.element(button).toBeVisible();
  native.call.mockResolvedValueOnce({ kind: "cleared" });
  native.owner = "other";
  await button.click();
  expect(native.call).not.toHaveBeenCalled();
  await expect.element(page.getByRole("dialog")).not.toBeInTheDocument();
});

test("a delayed close from a cancelled prompt leaves its replacement open", async () => {
  await render(ClearSiteData);
  clearRequest.ask("https://first.example/");
  await expect.element(page.getByRole("dialog")).toBeVisible();
  const dialog = page.getByRole("dialog").element() as HTMLDialogElement;
  const closed = new Promise((resolve) =>
    dialog.addEventListener("close", resolve, { once: true }),
  );
  clearRequest.dismiss();
  await tick();
  clearRequest.ask("https://second.example/");
  await tick();
  await closed;
  await tick();
  expect(dialog.open).toBe(true);
  expect(clearRequest.pending()?.host).toBe("second.example");
  await page.getByRole("button", { name: "Cancel" }).click();
  expect(native.call).not.toHaveBeenCalled();
});

test("a detached dialog cannot dismiss a confirmation in a new view", async () => {
  const view = await render(ClearSiteData);
  clearRequest.ask("https://first.example/");
  await expect.element(page.getByRole("dialog")).toBeVisible();
  const dialog = page.getByRole("dialog").element() as HTMLDialogElement;
  const closed = new Promise((resolve) =>
    dialog.addEventListener("close", resolve, { once: true }),
  );
  clearRequest.dismiss();
  await tick();
  await view.unmount();
  expect(dialog.isConnected).toBe(false);
  clearRequest.ask("https://next.example/");
  await closed;
  expect(clearRequest.pending()?.host).toBe("next.example");
  expect(native.call).not.toHaveBeenCalled();
});
