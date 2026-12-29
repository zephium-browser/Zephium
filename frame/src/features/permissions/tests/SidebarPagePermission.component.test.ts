import { afterEach, expect, test, vi } from "vitest";
import { fromStore, writable } from "svelte/store";
import { userEvent } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import "$styles/global.css";
import type { PagePermissionPromptEntryView } from "$shared/ipc/bindings";
import { loadPrompt } from "../components/prompt";
import DeferredPagePermission from "../components/DeferredPagePermission.svelte";
import SidebarPagePermission from "../components/SidebarPagePermission.svelte";

vi.mock("../components/prompt", { spy: true });

const native = vi.hoisted(() => ({
  prompt: null as PagePermissionPromptEntryView | null,
  respond: vi.fn(),
  release: vi.fn(),
  host: vi.fn(),
}));
const dismissal = writable({ busy: false, failure: null as string | null });
const response = fromStore(dismissal);

vi.mock("$domain/permissions", () => ({
  pagePermissions: {
    prompt: () => native.prompt,
    busy: () => response.current.busy,
    failure: () => response.current.failure,
    respond: native.respond,
    hostInSidebar: () => {
      native.host();
      return native.release;
    },
  },
}));
afterEach(() => {
  vi.clearAllMocks();
  native.prompt = null;
  dismissal.set({ busy: false, failure: null });
});

const prompt = (in_sidebar: boolean): PagePermissionPromptEntryView => ({
  profile_id: "00000000000000000000000901",
  item_id: "00000000000000000000000902",
  request_id: "0000000000000007",
  origin: "https://meet.example",
  kinds: ["camera"],
  rememberable: true,
  processing: false,
  in_sidebar,
  blocked_by_system: false,
});

test("the sidebar holds prompts while it is mounted", async () => {
  const screen = await render(SidebarPagePermission);
  expect(native.host).toHaveBeenCalledTimes(1);
  await expect.element(screen.getByRole("alertdialog")).not.toBeInTheDocument();
  screen.unmount();
  expect(native.release).toHaveBeenCalledTimes(1);
});

test("only a prompt placed in the sidebar shows there", async () => {
  native.prompt = prompt(false);
  const sheet = await render(SidebarPagePermission);
  await expect.element(sheet.getByRole("alertdialog")).not.toBeInTheDocument();
  sheet.unmount();

  native.prompt = prompt(true);
  const card = await render(SidebarPagePermission);
  await expect.element(card.getByRole("alertdialog")).toBeVisible();
  await expect.element(card.getByText("meet.example wants to use your camera")).toBeVisible();
});

test("a missing sidebar prompt leaves Escape alone and can dismiss its own request", async () => {
  vi.mocked(loadPrompt).mockRejectedValueOnce(new Error("load failed"));
  native.prompt = prompt(true);
  const screen = await render(SidebarPagePermission);
  const card = screen.getByRole("alertdialog");
  await expect.element(card).toBeVisible();
  await userEvent.keyboard("{Escape}");
  expect(native.respond).not.toHaveBeenCalled();
  await card.getByRole("button", { name: "Cancel" }).click();
  expect(native.respond.mock.calls).toEqual([[native.prompt, "dismiss"]]);
});

test("a failed sheet can be retried without deciding the request", async () => {
  vi.mocked(loadPrompt).mockRejectedValueOnce(new Error("load failed"));
  const screen = await render(DeferredPagePermission, { prompt: prompt(false) });
  await expect.element(screen.getByRole("button", { name: "Cancel" })).toHaveFocus();
  await screen.getByRole("button", { name: "Try again" }).click();
  await expect.element(screen.getByText("meet.example wants to use your camera")).toBeVisible();
  expect(native.respond).not.toHaveBeenCalled();
});

test("a failed sidebar dismissal returns focus to Cancel", async () => {
  vi.mocked(loadPrompt).mockRejectedValueOnce(new Error("load failed"));
  native.prompt = prompt(true);
  const screen = await render(SidebarPagePermission);
  const cancel = screen.getByRole("button", { name: "Cancel" });
  await expect.element(cancel).toBeVisible();
  await expect.element(screen.getByRole("alert")).not.toBeInTheDocument();
  cancel.element().focus();
  await userEvent.keyboard("{Enter}");
  expect(native.respond.mock.calls).toEqual([[native.prompt, "dismiss"]]);
  dismissal.set({ busy: true, failure: null });
  await expect.element(cancel).toBeDisabled();
  await new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve)));

  dismissal.set({ busy: false, failure: "Could not dismiss this request" });
  await expect
    .element(screen.getByRole("alert"))
    .toHaveTextContent("Could not dismiss this request");
  await expect.element(cancel).toBeEnabled();
  await expect.element(cancel).toHaveFocus();
  await userEvent.keyboard("{Escape}");
  expect(native.respond).toHaveBeenCalledTimes(2);
});

test("an error in the sidebar leaves focus outside the prompt if the user moved on", async () => {
  vi.mocked(loadPrompt).mockRejectedValueOnce(new Error("load failed"));
  native.prompt = prompt(true);
  const screen = await render(SidebarPagePermission);
  const cancel = screen.getByRole("button", { name: "Cancel" });
  await expect.element(cancel).toBeVisible();
  cancel.element().focus();
  await userEvent.keyboard("{Escape}");
  dismissal.set({ busy: true, failure: null });
  await expect.element(cancel).toBeDisabled();

  const outside = document.createElement("button");
  screen.container.append(outside);
  outside.focus();
  dismissal.set({ busy: false, failure: "Could not dismiss this request" });
  await expect.element(cancel).toBeEnabled();
  expect(document.activeElement).toBe(outside);
  await userEvent.keyboard("{Escape}");
  expect(native.respond.mock.calls).toEqual([[native.prompt, "dismiss"]]);
});
