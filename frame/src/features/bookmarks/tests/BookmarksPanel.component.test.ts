import { afterEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page, userEvent } from "vitest/browser";
import "$styles/global.css";
import type { BookmarkCall, BookmarkResponse, BookmarkView } from "$shared/ipc/bindings";
import * as compose from "../lib/compose.svelte";
import * as reveal from "../lib/reveal.svelte";
import BookmarksPanel from "../components/BookmarksPanel.svelte";

const view = (id: string, title: string, url: string | null, children = 0): BookmarkView => ({
  id,
  title,
  url,
  icon: null,
  children,
  parent: null,
});

const top = [
  view("1", "Reading", null, 2),
  view("2", "Zephium", "https://zephium.app/"),
  view("3", "Rust docs", "https://doc.rust-lang.org/std/"),
];
const reading = [view("4", "Long read", "https://essay.example/a")];

const native = vi.hoisted(() => ({
  call: vi.fn(),
  open: vi.fn(async () => ({ operation_id: null, accepted: true })),
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ bookmarkCall: native.call, browserOpenUrl: native.open });
});

function answer(call: BookmarkCall): BookmarkResponse {
  if (call.kind === "list" && call.folder === "1") {
    return { kind: "listing", folder: "1", path: [{ id: "1", title: "Reading" }], items: reading };
  }
  if (call.kind === "reveal") return { kind: "listing", folder: null, path: [], items: top };
  if (call.kind === "list") return { kind: "listing", folder: null, path: [], items: top };
  return { kind: "saved", id: null };
}

afterEach(() => {
  vi.clearAllMocks();
  reveal.take();
});

test("browses folders, opens links, and renames in place", async () => {
  native.call.mockImplementation(async (_profile: string, call: BookmarkCall) => answer(call));
  const screen = await render(BookmarksPanel, { profile: "p", query: "" });
  await expect.element(screen.getByRole("button", { name: /Zephium/u })).toBeVisible();

  await screen.getByRole("button", { name: /Zephium/u }).click();
  expect(native.open).toHaveBeenLastCalledWith("https://zephium.app/", false);

  await screen
    .getByRole("button", { name: /Reading/u })
    .first()
    .click();
  await expect.element(screen.getByRole("button", { name: /Long read/u })).toBeVisible();
  await expect
    .element(screen.getByRole("button", { name: "Reading" }).last())
    .toHaveAttribute("aria-current", "location");

  await screen.getByRole("button", { name: "Rename" }).click();
  const field = screen.getByRole("textbox", { name: "Rename" });
  await userEvent.clear(field);
  await userEvent.type(field, "Essay{Enter}");
  await vi.waitFor(() =>
    expect(native.call).toHaveBeenCalledWith("p", { kind: "rename", id: "4", title: "Essay" }),
  );
});

test("Try again reopens the requested folder and waits for one listing", async () => {
  let complete!: (reply: BookmarkResponse) => void;
  let attempts = 0;
  native.call.mockImplementation(async (_profile: string, call: BookmarkCall) => {
    if (call.kind !== "list" || call.folder !== "1") return answer(call);
    if (++attempts === 1) return { kind: "error", error: "capacity" };
    return new Promise<BookmarkResponse>((resolve) => (complete = resolve));
  });
  const screen = await render(BookmarksPanel, { profile: "p", query: "" });
  await screen
    .getByRole("button", { name: /Reading/u })
    .first()
    .click();
  await expect.element(screen.getByText("Bookmarks are unavailable")).toBeVisible();
  const retry = screen.getByRole("button", { name: "Try again" });
  await retry.click();
  await expect.element(retry).toBeDisabled();
  expect(attempts).toBe(2);
  complete(answer({ kind: "list", folder: "1" }));
  await expect.element(screen.getByRole("button", { name: /Long read/u })).toBeVisible();
  await expect.element(retry).not.toBeInTheDocument();
});

test("after a lost deletion reply, Try again reads the folder without deleting twice", async () => {
  native.call.mockImplementation(async (_profile: string, call: BookmarkCall) => {
    if (call.kind === "remove") throw new Error("disconnected");
    return answer(call);
  });
  const screen = await render(BookmarksPanel, { profile: "p", query: "" });
  await screen.getByRole("button", { name: "Delete", exact: true }).nth(1).click();
  await screen.getByRole("button", { name: "Try again" }).click();
  await expect.element(screen.getByRole("button", { name: /Rust docs/u })).toBeVisible();
  expect(native.call.mock.calls.map(([, call]) => call)).toEqual([
    { kind: "list", folder: null },
    { kind: "remove", id: "3" },
    { kind: "list", folder: null },
  ]);
});

test("a folder with contents asks in its row before it goes", async () => {
  native.call.mockImplementation(async (_profile: string, call: BookmarkCall) => answer(call));
  const screen = await render(BookmarksPanel, { profile: "p", query: "" });
  await screen.getByRole("button", { name: "Delete this folder and its 2 items" }).click();
  expect(native.call).not.toHaveBeenCalledWith("p", { kind: "remove", id: "1" });
  const question = screen.getByRole("group", { name: "Delete this folder and its 2 items" });
  await expect.element(question).toHaveTextContent(/Delete 2 Items/u);
  await question.getByRole("button", { name: "Cancel" }).click();
  await expect.element(question).not.toBeInTheDocument();

  await screen.getByRole("button", { name: "Delete this folder and its 2 items" }).click();
  await screen
    .getByRole("group", { name: "Delete this folder and its 2 items" })
    .getByRole("button", { name: "Delete 2 Items" })
    .click();
  await vi.waitFor(() =>
    expect(native.call).toHaveBeenCalledWith("p", { kind: "remove", id: "1" }),
  );
  // A folder cannot be put back, so it offers no undo.
  await expect.element(screen.getByRole("button", { name: "Undo" })).not.toBeInTheDocument();
});

test("Escape backs out of a folder removal question without deleting", async () => {
  native.call.mockImplementation(async (_profile: string, call: BookmarkCall) => answer(call));
  const screen = await render(BookmarksPanel, { profile: "p", query: "" });
  await screen.getByRole("button", { name: "Delete this folder and its 2 items" }).click();
  const question = screen.getByRole("group", { name: "Delete this folder and its 2 items" });
  await expect.element(question).toBeVisible();
  await userEvent.keyboard("{Escape}");
  await expect.element(question).not.toBeInTheDocument();
  expect(native.call).not.toHaveBeenCalledWith("p", { kind: "remove", id: "1" });
});

test("a deleted link can be put back where it was", async () => {
  native.call.mockImplementation(async (_profile: string, call: BookmarkCall) =>
    call.kind === "add_link" ? { kind: "saved", id: "9" } : answer(call),
  );
  const screen = await render(BookmarksPanel, { profile: "p", query: "" });
  await screen.getByRole("button", { name: "Delete", exact: true }).nth(1).click();
  await vi.waitFor(() =>
    expect(native.call).toHaveBeenCalledWith("p", { kind: "remove", id: "3" }),
  );
  await expect.element(screen.getByRole("status")).toHaveTextContent("Deleted Rust docs");
  await screen.getByRole("button", { name: "Undo" }).click();
  await vi.waitFor(() =>
    expect(native.call).toHaveBeenCalledWith("p", {
      kind: "add_link",
      parent: null,
      title: "Rust docs",
      url: "https://doc.rust-lang.org/std/",
    }),
  );
  await vi.waitFor(() =>
    expect(native.call).toHaveBeenCalledWith("p", {
      kind: "move",
      id: "9",
      parent: null,
      index: 2,
    }),
  );
});

test("a requested bookmark opens where it lives, drawn apart", async () => {
  native.call.mockImplementation(async (_profile: string, call: BookmarkCall) => answer(call));
  reveal.request("2");
  const screen = await render(BookmarksPanel, { profile: "p", query: "" });
  await vi.waitFor(() =>
    expect(native.call).toHaveBeenCalledWith("p", { kind: "reveal", id: "2" }),
  );
  await expect.element(screen.getByRole("listitem").nth(1)).toHaveClass(/lit/u);
  document.documentElement.dataset.theme = "dark";
  await page.viewport(336, 360);
  await page.screenshot({ path: "../../../../../target/bookmarks-panel.png" });
  delete document.documentElement.dataset.theme;
});

test("takes its query from the frame that owns the field", async () => {
  native.call.mockImplementation(async (_profile: string, call: BookmarkCall) =>
    call.kind === "search"
      ? { kind: "results", items: [view("2", "Zephium", "https://zephium.app/")] }
      : answer(call),
  );
  await render(BookmarksPanel, { profile: "p", query: "Zeph" });
  // The first request already carries the query, so the unfiltered list never
  // appears and then vanishes.
  await vi.waitFor(() =>
    expect(native.call).toHaveBeenCalledWith("p", { kind: "search", query: "Zeph" }),
  );
  expect(native.call.mock.calls.map(([, call]) => call.kind)).toEqual(["search"]);
});

test("Escape during composition keeps the add-bookmark draft", async () => {
  native.call.mockImplementation(async (_profile: string, call: BookmarkCall) => answer(call));
  const screen = await render(BookmarksPanel, { profile: "p", query: "" });
  await expect.element(screen.getByRole("button", { name: /Zephium/u })).toBeVisible();
  compose.request("link");
  const address = screen.getByRole("textbox", { name: "Address" });
  const name = screen.getByRole("textbox", { name: "Name (optional)" });
  await address.fill("https://example.com/");
  await name.fill("日本語");

  name
    .element()
    .dispatchEvent(
      new KeyboardEvent("keydown", { key: "Escape", bubbles: true, isComposing: true }),
    );
  await expect.element(name).toHaveValue("日本語");
  address
    .element()
    .dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, keyCode: 229 }));
  await expect.element(address).toHaveValue("https://example.com/");

  await userEvent.keyboard("{Escape}");
  await expect.element(address).not.toBeInTheDocument();
  expect(native.call).not.toHaveBeenCalledWith("p", expect.objectContaining({ kind: "add_link" }));
});

test("adds a page by its address and says when it is not one", async () => {
  native.call.mockImplementation(async (_profile: string, call: BookmarkCall) => {
    if (call.kind === "add_link")
      return call.url === "not an address"
        ? { kind: "error", error: "invalid" }
        : { kind: "saved", id: "9" };
    return answer(call);
  });
  const screen = await render(BookmarksPanel, { profile: "p", query: "" });
  await expect.element(screen.getByRole("button", { name: /Zephium/u })).toBeVisible();
  // The header's Add menu asks; the panel opens the form.
  compose.request("link");
  const address = screen.getByRole("textbox", { name: "Address" });
  await userEvent.type(address, "not an address{Enter}");
  await expect.element(screen.getByRole("alert")).toHaveTextContent(/web address/u);

  await userEvent.clear(address);
  await userEvent.type(address, "example.com");
  await userEvent.type(screen.getByRole("textbox", { name: "Name (optional)" }), "Example");
  await screen.getByRole("button", { name: "Add", exact: true }).click();
  await vi.waitFor(() =>
    expect(native.call).toHaveBeenCalledWith("p", {
      kind: "add_link",
      parent: null,
      title: "Example",
      url: "example.com",
    }),
  );
  await expect.element(screen.getByRole("form")).not.toBeInTheDocument();
});

test("a new folder asked for from the header is made and named in place", async () => {
  native.call.mockImplementation(async (_profile: string, call: BookmarkCall) =>
    call.kind === "add_folder" ? { kind: "saved", id: "9" } : answer(call),
  );
  const screen = await render(BookmarksPanel, { profile: "p", query: "" });
  await expect.element(screen.getByRole("button", { name: /Zephium/u })).toBeVisible();
  compose.request("folder");
  await vi.waitFor(() =>
    expect(native.call).toHaveBeenCalledWith("p", expect.objectContaining({ kind: "add_folder" })),
  );
  expect(compose.requested()).toBeNull();
});

test("a folder created during a pending listing is named after the refresh", async () => {
  let finish!: (response: BookmarkResponse) => void;
  const initial = new Promise<BookmarkResponse>((resolve) => (finish = resolve));
  native.call
    .mockImplementation(async (_profile: string, call: BookmarkCall) => answer(call))
    .mockReturnValueOnce(initial)
    .mockResolvedValueOnce({ kind: "saved", id: "9" })
    .mockResolvedValueOnce({
      kind: "listing",
      folder: null,
      path: [],
      items: [...top, view("9", "New Folder", null)],
    });
  const screen = await render(BookmarksPanel, { profile: "p", query: "" });
  await vi.waitFor(() => expect(native.call).toHaveBeenCalledOnce());
  compose.request("folder");
  await vi.waitFor(() => expect(native.call).toHaveBeenCalledTimes(2));
  finish({ kind: "listing", folder: null, path: [], items: top });
  const rename = screen.getByRole("textbox", { name: "Rename", exact: true });
  await expect.element(rename).toHaveValue("New Folder");
  await expect.element(rename).toHaveFocus();
  await rename.fill("Research");
  await userEvent.keyboard("{Enter}");
  expect(native.call).toHaveBeenCalledWith("p", { kind: "rename", id: "9", title: "Research" });
});

test.each(["failure", "profile"] as const)(
  "a deferred folder rename is discarded after %s",
  async (change) => {
    let finish!: (response: BookmarkResponse) => void;
    native.call
      .mockImplementation(
        async (_profile: string, call: BookmarkCall): Promise<BookmarkResponse> =>
          call.kind === "search"
            ? { kind: "results", items: [view("9", "New Folder", null)] }
            : { kind: "listing", folder: null, path: [], items: [view("9", "New Folder", null)] },
      )
      .mockReturnValueOnce(new Promise<BookmarkResponse>((resolve) => (finish = resolve)))
      .mockResolvedValueOnce({ kind: "saved", id: "9" });
    const screen = await render(BookmarksPanel, { profile: "p", query: "" });
    await vi.waitFor(() => expect(native.call).toHaveBeenCalledOnce());
    compose.request("folder");
    await vi.waitFor(() => expect(native.call).toHaveBeenCalledTimes(2));
    await new Promise(requestAnimationFrame);
    if (change === "failure") {
      finish({ kind: "error", error: "unavailable" });
      await new Promise(requestAnimationFrame);
      await screen.rerender({ query: "New" });
    } else {
      await screen.rerender({ profile: "other" });
      finish({ kind: "listing", folder: null, path: [], items: [] });
    }
    await expect
      .element(screen.getByRole("button", { name: "New Folder", exact: true }))
      .toBeVisible();
    await expect
      .element(screen.getByRole("textbox", { name: "Rename", exact: true }))
      .not.toBeInTheDocument();
  },
);

test("submits a bookmark only once while the add is pending, and allows retry after refusal", async () => {
  let finish!: (response: BookmarkResponse) => void;
  native.call.mockImplementation((_profile: string, call: BookmarkCall) =>
    call.kind === "add_link"
      ? new Promise<BookmarkResponse>((resolve) => (finish = resolve))
      : Promise.resolve(answer(call)),
  );
  const screen = await render(BookmarksPanel, { profile: "p", query: "" });
  await expect.element(screen.getByRole("button", { name: /Zephium/u })).toBeVisible();
  compose.request("link");
  const address = screen.getByRole("textbox", { name: "Address" });
  await userEvent.type(address, "example.com{Enter}{Enter}");
  const additions = () => native.call.mock.calls.filter(([, call]) => call.kind === "add_link");
  expect(additions()).toHaveLength(1);
  await expect.element(screen.getByRole("button", { name: "Add", exact: true })).toBeDisabled();
  await page.screenshot({ path: "../../../../../target/bookmark-add-pending.png" });

  finish({ kind: "error", error: "invalid" });
  await expect.element(screen.getByRole("alert")).toHaveTextContent(/web address/u);
  await expect.element(address).toHaveValue("example.com");
  await expect.element(screen.getByRole("button", { name: "Add", exact: true })).toBeEnabled();
  await userEvent.type(address, "{Enter}");
  expect(additions()).toHaveLength(2);
  finish({ kind: "saved", id: "9" });
  await expect.element(address).not.toBeInTheDocument();
});

test.each(["saved", "invalid"] as const)(
  "an old %s reply cannot close or mark a newly opened add form",
  async (result) => {
    let finish!: (response: BookmarkResponse) => void;
    native.call.mockImplementation((_profile: string, call: BookmarkCall) =>
      call.kind === "add_link"
        ? new Promise<BookmarkResponse>((resolve) => (finish = resolve))
        : Promise.resolve(answer(call)),
    );
    const screen = await render(BookmarksPanel, { profile: "p", query: "" });
    await expect.element(screen.getByRole("button", { name: /Zephium/u })).toBeVisible();
    compose.request("link");
    const address = screen.getByRole("textbox", { name: "Address" });
    await userEvent.type(address, "old.example{Enter}");
    await screen.getByRole("button", { name: "Cancel", exact: true }).click();
    compose.request("link");
    await userEvent.type(address, "new.example");
    finish(result === "saved" ? { kind: "saved", id: "9" } : { kind: "error", error: "invalid" });
    await new Promise(requestAnimationFrame);
    await expect.element(address).toHaveValue("new.example");
    await expect.element(screen.getByRole("alert")).not.toBeInTheDocument();
    await expect.element(screen.getByRole("button", { name: "Add", exact: true })).toBeEnabled();
  },
);

test("a pending add does not carry its form into another profile", async () => {
  let finish!: (response: BookmarkResponse) => void;
  native.call.mockImplementation((_profile: string, call: BookmarkCall) =>
    call.kind === "add_link"
      ? new Promise<BookmarkResponse>((resolve) => (finish = resolve))
      : Promise.resolve(answer(call)),
  );
  const screen = await render(BookmarksPanel, { profile: "p", query: "" });
  await expect.element(screen.getByRole("button", { name: /Zephium/u })).toBeVisible();
  compose.request("link");
  const address = screen.getByRole("textbox", { name: "Address" });
  await userEvent.type(address, "old.example{Enter}");
  await screen.rerender({ profile: "other", query: "" });
  await expect.element(address).not.toBeInTheDocument();
  compose.request("link");
  await userEvent.type(address, "new.example");
  finish({ kind: "saved", id: "9" });
  await new Promise(requestAnimationFrame);
  await expect.element(address).toHaveValue("new.example");
  expect(native.call.mock.calls.filter(([, call]) => call.kind === "add_link")).toEqual([
    ["p", { kind: "add_link", parent: null, title: "", url: "old.example" }],
  ]);
});

test("folders end in a chevron, not a count, and the top level has no crumb row", async () => {
  native.call.mockImplementation(async (_profile: string, call: BookmarkCall) => answer(call));
  const screen = await render(BookmarksPanel, { profile: "p", query: "" });
  await expect.element(screen.getByRole("button", { name: /Zephium/u })).toBeVisible();
  expect(screen.container.querySelector(".crumbs")).toBeNull();
  expect(screen.container.textContent).not.toMatch(/\d+ items/u);
  expect(screen.container.querySelectorAll(".chevron")).toHaveLength(1);
});

test("dragging a bookmark reorders it, and onto a folder files it there", async () => {
  native.call.mockImplementation(async (_profile: string, call: BookmarkCall) => answer(call));
  const screen = await render(BookmarksPanel, { profile: "p", query: "" });
  await expect.element(screen.getByRole("button", { name: /Rust docs/u })).toBeVisible();
  const row = (name: RegExp) => screen.getByRole("button", { name }).element() as HTMLElement;

  const carry = async (from: HTMLElement, to: HTMLElement, share: number) => {
    const start = from.getBoundingClientRect();
    const end = to.getBoundingClientRect();
    const at = { x: end.left + 20, y: end.top + end.height * share };
    const pointer = { pointerId: 1, bubbles: true, button: 0 };
    from.dispatchEvent(
      new PointerEvent("pointerdown", {
        ...pointer,
        clientX: start.left + 20,
        clientY: start.top + 5,
      }),
    );
    from.dispatchEvent(
      new PointerEvent("pointermove", { ...pointer, clientX: at.x, clientY: at.y }),
    );
    await new Promise(requestAnimationFrame);
    from.dispatchEvent(new PointerEvent("pointerup", { ...pointer, clientX: at.x, clientY: at.y }));
  };

  await carry(row(/Rust docs/u), row(/Zephium/u), 0.1);
  await vi.waitFor(() =>
    expect(native.call).toHaveBeenCalledWith("p", {
      kind: "move",
      id: "3",
      parent: null,
      index: 1,
    }),
  );

  await carry(row(/Zephium/u), row(/Reading/u), 0.5);
  await vi.waitFor(() =>
    expect(native.call).toHaveBeenCalledWith("p", {
      kind: "move",
      id: "2",
      parent: "1",
      index: 0xffff_ffff,
    }),
  );
});

test("a late deletion cannot offer Undo in the next profile", async () => {
  let finish!: () => void;
  native.call.mockImplementation(async (_profile: string, call: BookmarkCall) => {
    if (call.kind === "remove") await new Promise<void>((done) => (finish = done));
    return answer(call);
  });
  const screen = await render(BookmarksPanel, { profile: "p", query: "" });
  await expect.element(screen.getByRole("button", { name: /Zephium/u })).toBeVisible();
  await screen.getByRole("button", { name: "Delete", exact: true }).nth(1).click();
  await expect.poll(() => typeof finish).toBe("function");
  await screen.rerender({ profile: "other", query: "" });
  finish();
  await new Promise<void>((done) => requestAnimationFrame(() => done()));
  expect(screen.getByRole("status").query()).toBeNull();
});

test("a profile switch drops a pending folder removal and undo", async () => {
  native.call.mockImplementation(async (_profile: string, call: BookmarkCall) => answer(call));
  const screen = await render(BookmarksPanel, { profile: "p", query: "" });
  await expect.element(screen.getByRole("button", { name: /Zephium/u })).toBeVisible();

  // A deleted link waits to be put back, and a folder removal waits for its
  // second press.
  await screen.getByRole("button", { name: "Delete", exact: true }).nth(1).click();
  await expect.element(screen.getByRole("status")).toHaveTextContent("Deleted Rust docs");
  await screen.getByRole("button", { name: "Delete this folder and its 2 items" }).click();
  await expect
    .element(screen.getByRole("group", { name: "Delete this folder and its 2 items" }))
    .toBeVisible();

  await screen.rerender({ profile: "other", query: "" });
  // Both belong to the profile that is gone, not the one now shown.
  expect(screen.getByRole("status").query()).toBeNull();
  expect(screen.getByRole("group").query()).toBeNull();
  await expect.element(screen.getByRole("button", { name: /Zephium/u })).toBeVisible();
  expect(native.call).not.toHaveBeenCalledWith(
    "other",
    expect.objectContaining({ kind: "add_link" }),
  );
});

test("a rename in progress does not carry into another profile", async () => {
  native.call.mockImplementation(async (_profile: string, call: BookmarkCall) => answer(call));
  const screen = await render(BookmarksPanel, { profile: "p", query: "" });
  await expect.element(screen.getByRole("button", { name: /Zephium/u })).toBeVisible();

  await screen.getByRole("button", { name: "Rename" }).nth(1).click();
  const field = screen.getByRole("textbox", { name: "Rename" });
  await expect.element(field).toBeVisible();
  await userEvent.clear(field);
  await userEvent.type(field, "Other name");

  await screen.rerender({ profile: "other", query: "" });
  await expect.element(screen.getByRole("button", { name: /Zephium/u })).toBeVisible();
  expect(screen.getByRole("textbox", { name: "Rename" }).query()).toBeNull();
  expect(native.call).not.toHaveBeenCalledWith(
    "other",
    expect.objectContaining({ kind: "rename" }),
  );
});

test.each(["Enter", "Escape"] as const)(
  "the rename field gives the keyboard back to its row after %s",
  async (key) => {
    native.call.mockImplementation(async (_profile: string, call: BookmarkCall) => answer(call));
    const screen = await render(BookmarksPanel, { profile: "p", query: "" });
    const row = screen.getByRole("button", { name: /Zephium/u });
    await expect.element(row).toBeVisible();
    await screen.getByRole("button", { name: "Rename" }).nth(1).click();
    const field = screen.getByRole("textbox", { name: "Rename" });
    await userEvent.clear(field);
    await userEvent.type(field, "Zephium docs");
    await userEvent.keyboard(`{${key}}`);
    await expect.element(field).not.toBeInTheDocument();
    await expect.element(row).toHaveFocus();
    if (key === "Enter")
      await vi.waitFor(() =>
        expect(native.call).toHaveBeenCalledWith("p", {
          kind: "rename",
          id: "2",
          title: "Zephium docs",
        }),
      );
    else
      expect(native.call).not.toHaveBeenCalledWith(
        "p",
        expect.objectContaining({ kind: "rename" }),
      );
  },
);

test("Escape from the add form consumes the key wherever focus sits in it", async () => {
  native.call.mockImplementation(async (_profile: string, call: BookmarkCall) => answer(call));
  const reachedWindow = vi.fn();
  const listener = (event: KeyboardEvent) => {
    if (event.key === "Escape") reachedWindow();
  };
  window.addEventListener("keydown", listener);
  try {
    const screen = await render(BookmarksPanel, { profile: "p", query: "" });
    await expect.element(screen.getByRole("button", { name: /Zephium/u })).toBeVisible();
    compose.request("link");
    const address = screen.getByRole("textbox", { name: "Address" });
    await userEvent.type(address, "example.com");
    screen.getByRole("button", { name: "Cancel", exact: true }).element().focus();
    await userEvent.keyboard("{Escape}");
    await expect.element(address).not.toBeInTheDocument();
    expect(reachedWindow).not.toHaveBeenCalled();
  } finally {
    window.removeEventListener("keydown", listener);
  }
});
