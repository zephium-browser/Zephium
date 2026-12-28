import "$styles/global.css";
import { afterEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { userEvent } from "vitest/browser";
import type { BookmarkCall, BookmarkResponse } from "$shared/ipc/bindings";
import { emitNativeEvent } from "$shared/testing/native-events";
import { revision, tabFixture } from "$shared/testing/fixtures";
import { tabs } from "$domain/tabs";
import BookmarkAllTabs from "../components/BookmarkAllTabs.svelte";

const native = vi.hoisted(() => ({ call: vi.fn() }));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    bookmarkCall: native.call,
    chromeModal: async () => {},
    tabsBootstrap: async () => {},
  });
});

afterEach(() => {
  tabs.dispose();
  vi.clearAllMocks();
});

function listing(): BookmarkResponse {
  return { kind: "listing", folder: null, path: [], items: [] };
}

async function openDialog() {
  await tabs.init();
  const tab = tabFixture();
  emitNativeEvent("itemsChanged", {
    projection_revision: revision(1),
    profile: { id: "profile-a", name: "Personal", kind: "default" },
    spaces: [],
    active_space_id: null,
    nodes: [],
    tabs: [tab],
    active: tab.id,
    split_group: null,
  });
  const screen = await render(BookmarkAllTabs, { request: 1 });
  await expect.element(screen.getByRole("dialog")).toBeVisible();
  return screen;
}

test("shows a folder-load error and disables Save", async () => {
  native.call.mockRejectedValue(new Error("offline"));
  const screen = await openDialog();
  await expect
    .element(screen.getByRole("alert"))
    .toHaveTextContent(/Couldn’t load bookmark folders/u);
  await expect.element(screen.getByRole("button", { name: "Save" })).toBeDisabled();
});

test("keeps the dialog open after save fails and closes after success", async () => {
  native.call.mockImplementation(async (_profile: string, call: BookmarkCall) => {
    if (call.kind === "list") return listing();
    return { kind: "error", error: "capacity" } satisfies BookmarkResponse;
  });
  const screen = await openDialog();
  await screen.getByRole("button", { name: "Save" }).click();
  await expect.element(screen.getByRole("alert")).toHaveTextContent(/folder may be incomplete/u);
  await expect.element(screen.getByRole("dialog")).toBeVisible();

  native.call.mockImplementation(async (_profile: string, call: BookmarkCall) => {
    if (call.kind === "list") return listing();
    return { kind: "saved", id: call.kind === "add_folder" ? "folder" : "link" };
  });
  await screen.getByRole("button", { name: "Save" }).click();
  await expect.poll(() => screen.container.querySelector("dialog")?.open).toBe(false);
});

test("disables Save for a blank name and Cancel or Escape never write", async () => {
  native.call.mockResolvedValue(listing());
  const screen = await openDialog();
  const name = screen.getByRole("textbox", { name: "Folder name" });
  await userEvent.clear(name);
  await userEvent.type(name, "   ");
  await expect.element(screen.getByRole("button", { name: "Save" })).toBeDisabled();
  await screen.getByRole("button", { name: "Cancel" }).click();
  await expect.poll(() => screen.container.querySelector("dialog")?.open).toBe(false);
  expect(native.call).not.toHaveBeenCalledWith(
    "profile-a",
    expect.objectContaining({ kind: "add_folder" }),
  );

  await screen.rerender({ request: 2 });
  await expect.poll(() => screen.container.querySelector("dialog")?.open).toBe(true);
  await userEvent.keyboard("{Escape}");
  await expect.poll(() => screen.container.querySelector("dialog")?.open).toBe(false);
  expect(
    native.call.mock.calls.some(
      ([, call]) => call.kind === "add_folder" || call.kind === "add_link",
    ),
  ).toBe(false);
});

test("ignores a failed folder load after cancel and a newer request", async () => {
  let rejectFirst!: (error: Error) => void;
  native.call
    .mockImplementationOnce(
      () =>
        new Promise<BookmarkResponse>((_resolve, reject) => {
          rejectFirst = reject;
        }),
    )
    .mockResolvedValue(listing());
  const screen = await openDialog();
  await screen.getByRole("button", { name: "Cancel" }).click();
  await screen.rerender({ request: 2 });
  rejectFirst(new Error("stale failure"));
  await expect.element(screen.getByRole("dialog")).toBeVisible();
  await expect.element(screen.getByRole("button", { name: "Save" })).toBeEnabled();
  expect(screen.container.querySelector('[role="alert"]')).toBeNull();
});

test("keeps an in-flight save visible when a newer request has no eligible tabs", async () => {
  let finishLink!: (response: BookmarkResponse) => void;
  native.call.mockImplementation(async (_profile: string, call: BookmarkCall) => {
    if (call.kind === "list") return listing();
    if (call.kind === "add_folder") return { kind: "saved", id: "folder" };
    return new Promise<BookmarkResponse>((resolve) => {
      finishLink = resolve;
    });
  });

  await tabs.init();
  const page = tabFixture({ id: "page" });
  const blank = tabFixture({ id: "blank", url: null });
  emitNativeEvent("itemsChanged", {
    projection_revision: revision(1),
    profile: { id: "profile-a", name: "Personal", kind: "default" },
    spaces: [],
    active_space_id: null,
    nodes: [],
    tabs: [page, blank],
    active: page.id,
    split_group: null,
  });
  const screen = await render(BookmarkAllTabs, { request: 1 });
  await screen.getByRole("button", { name: "Save" }).click();
  await expect
    .poll(() => native.call.mock.calls.some(([, call]) => call.kind === "add_link"))
    .toBe(true);

  emitNativeEvent("itemsChanged", {
    projection_revision: revision(2),
    profile: { id: "profile-a", name: "Personal", kind: "default" },
    spaces: [],
    active_space_id: null,
    nodes: [],
    tabs: [blank],
    active: blank.id,
    split_group: null,
  });
  await screen.rerender({ request: 2 });
  await expect.element(screen.getByRole("dialog")).toBeVisible();

  finishLink({ kind: "error", error: "capacity" });
  await expect.element(screen.getByRole("alert")).toHaveTextContent(/folder may be incomplete/u);
  await expect.element(screen.getByRole("dialog")).toBeVisible();
});
