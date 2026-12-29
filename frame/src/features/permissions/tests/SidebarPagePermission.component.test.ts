import { afterEach, expect, test, vi } from "vitest";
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
  failure: null as string | null,
  release: vi.fn(),
  host: vi.fn(),
}));
vi.mock("$domain/permissions", () => ({
  pagePermissions: {
    prompt: () => native.prompt,
    busy: () => false,
    failure: () => native.failure,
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
  native.failure = null;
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

test("a failed dismissal leaves its message and Cancel in the fallback", async () => {
  vi.mocked(loadPrompt).mockRejectedValueOnce(new Error("load failed"));
  native.failure = "Could not dismiss this request";
  const request = prompt(false);
  const screen = await render(DeferredPagePermission, { prompt: request });
  await expect.element(screen.getByRole("alert")).toHaveTextContent(native.failure);
  await screen.getByRole("button", { name: "Cancel" }).click();
  expect(native.respond.mock.calls).toEqual([[request, "dismiss"]]);
});
