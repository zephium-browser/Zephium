import "$styles/global.css";
import { expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page, userEvent } from "vitest/browser";
import { flushSync } from "svelte";
import { fromStore, writable } from "svelte/store";
import { canvasFar } from "../lib/canvas-context";
import MediaCard from "../components/cards/MediaCard.svelte";
import WorkMediaPicker from "../components/WorkMediaPicker.svelte";
import type { CanvasItem } from "../lib/canvas-model";
import type { MediaAssetV1 } from "$domain/resources";

const native = vi.hoisted(() => ({ resource: vi.fn(), mediaImport: vi.fn() }));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ resourceCall: native.resource, mediaImport: native.mediaImport });
});

const profile = "01ARZ3NDEKTSV4RRFFQ69G5FAV";
const digest = "c".repeat(64);
const image: MediaAssetV1 = {
  version: 1,
  kind: "image",
  mime: "image/png",
  bytes: 2048,
  digest,
  name: "keyboard.png",
  origin: { kind: "imported" },
  width: 64,
  height: 48,
};

const item: CanvasItem = {
  id: "m1",
  title: "keyboard.png",
  kind: "Image",
  type: "media",
  detail: "image/png",
  status: "",
  media: { profile, asset: image },
};
const pdf: CanvasItem = {
  ...item,
  title: "spec.pdf",
  kind: "PDF",
  media: {
    profile,
    asset: { ...image, kind: "pdf", mime: "application/pdf", name: "spec.pdf" },
  },
};

test("an image card previews through the media route and a file card shows its shape", async () => {
  await page.viewport(900, 600);
  const screen = await render(MediaCard, { item, selected: false });
  const img = screen.container.querySelector("img")!;
  expect(img.getAttribute("src")).toMatch(/zephium-media(:\/\/localhost|\.localhost)\//);
  expect(img.getAttribute("src")).toContain(`${profile}/${digest}`);
  expect(img.getAttribute("alt")).toBe("keyboard.png");
  await expect.element(screen.getByText("2 KB")).toBeVisible();
  await screen.unmount();
  const file = await render(MediaCard, { item: pdf, selected: false });
  expect(file.container.querySelector("img")).toBeNull();
  await expect.element(file.getByText("application/pdf")).toBeVisible();
  await file.unmount();
});

test("a missing thumbnail does not hide another size or mark a replacement PDF as missing", async () => {
  const far = writable(false);
  const scale = fromStore(far);
  const zoom = {
    get far() {
      return scale.current;
    },
  };
  const screen = await render(MediaCard, {
    props: { item, selected: false },
    context: new Map([[canvasFar, zoom]]),
  });
  const preview = () => screen.container.querySelector("img");
  expect(preview()?.getAttribute("src")).toContain("?w=480");
  const first = preview()!;
  flushSync(() => first.dispatchEvent(new Event("error")));
  expect(preview()).toBeNull();
  await screen.rerender({ selected: true });
  expect(preview()).toBeNull();
  flushSync(() => far.set(true));
  expect(preview()?.getAttribute("src")).toContain("?w=240");
  flushSync(() => first.dispatchEvent(new Event("error")));
  expect(preview()?.getAttribute("src")).toContain("?w=240");
  flushSync(() => preview()!.dispatchEvent(new Event("error")));
  expect(screen.container.textContent).toContain("The stored file is missing.");
  await screen.rerender({ item: pdf });
  expect(screen.container.textContent).toContain("application/pdf");
  expect(screen.container.textContent).not.toContain("The stored file is missing.");
});

test("the media tool lists the profile's media, imports through the native dialog, and attaches the result", async () => {
  await page.viewport(900, 600);
  native.resource.mockImplementation(async (_profile: string, call: { kind: string }) => ({
    profile,
    response:
      call.kind === "list"
        ? {
            kind: "page",
            items: [
              {
                id: "01ARZ3NDEKTSV4RRFFQ69G5FA1",
                revision: "1",
                title: "existing.png",
                pinned: false,
                updated_at: "0",
                completed: null,
                due_date: null,
              },
            ],
            next: null,
          }
        : { kind: "acknowledged" },
  }));
  native.mediaImport.mockResolvedValue({
    status: "ok",
    data: {
      kind: "imported",
      record: {
        id: "01ARZ3NDEKTSV4RRFFQ69G5FA2",
        revision: "1",
        created_at: "0",
        updated_at: "0",
        trashed: false,
        draft: {
          title: "new.png",
          pinned: false,
          content: { kind: "media", asset: image },
          related: [],
        },
      },
    },
  });
  const onattach = vi.fn();
  const screen = await render(WorkMediaPicker, {
    profile,
    kind: "image",
    attachedIds: [],
    pending: false,
    onattach,
  });
  await expect.element(screen.getByText("existing.png")).toBeVisible();
  await screen.getByRole("checkbox").click();
  await screen.getByRole("button", { name: "Add to Work (1)" }).click();
  expect(onattach).toHaveBeenLastCalledWith(["01ARZ3NDEKTSV4RRFFQ69G5FA1"]);
  await screen.getByRole("button", { name: "Import file…" }).click();
  await expect.poll(() => onattach.mock.calls.length).toBe(2);
  expect(native.mediaImport).toHaveBeenCalledExactlyOnceWith(profile);
  expect(onattach).toHaveBeenLastCalledWith(["01ARZ3NDEKTSV4RRFFQ69G5FA2"]);
  await screen.unmount();
});

function deferred() {
  let resolve!: (value: unknown) => void;
  const promise = new Promise((done) => {
    resolve = done;
  });
  return { promise, resolve };
}

function mediaPage(titles: string[], next: string | null = null) {
  return {
    profile,
    response: { kind: "page", items: titles.map((title) => ({ id: title, title })), next },
  };
}

test.each(["image", "document"] as const)(
  "a full page of the other kind cannot hide an older %s",
  async (kind) => {
    const onattach = vi.fn();
    const other = kind === "image" ? "pdf" : "png";
    const wanted = kind === "image" ? "photo.png" : "brief.pdf";
    native.resource
      .mockReset()
      .mockResolvedValueOnce(
        mediaPage(
          Array.from({ length: 100 }, (_, i) => `${i}.${other}`),
          "older",
        ),
      )
      .mockResolvedValueOnce(mediaPage([wanted]));
    const screen = await render(WorkMediaPicker, { profile, kind, onattach });
    await expect.poll(() => native.resource.mock.calls.length).toBe(1);
    const more = screen.getByRole("button", { name: "Show more" });
    await expect.element(more).toBeEnabled();
    expect(screen.getByText(/No media in this profile/).query()).toBeNull();
    (more.element() as HTMLButtonElement).focus();
    await userEvent.keyboard("{Enter}");
    await expect.element(screen.getByRole("checkbox")).toHaveFocus();
    await userEvent.keyboard(" ");
    expect(native.resource.mock.calls.map(([, call]) => call.query.after)).toEqual([null, "older"]);
    expect(more.query()).toBeNull();
    await screen.getByRole("button", { name: "Add to Work (1)" }).click();
    expect(onattach).toHaveBeenCalledExactlyOnceWith([wanted]);
    await screen.unmount();
  },
);

test("a failed page can be retried without losing a selection or duplicating a row", async () => {
  const onattach = vi.fn();
  native.resource
    .mockReset()
    .mockResolvedValueOnce(mediaPage(["first.pdf"], "older"))
    .mockRejectedValueOnce(new Error("unavailable"))
    .mockResolvedValueOnce(mediaPage(["first.pdf", "second.pdf"]));
  const screen = await render(WorkMediaPicker, { profile, onattach });
  await screen.getByRole("checkbox").click();
  await screen.getByRole("button", { name: "Show more" }).click();
  await expect.element(screen.getByRole("alert")).toBeVisible();
  await expect.element(screen.getByRole("checkbox")).toBeChecked();
  await screen.getByRole("button", { name: "Try again" }).click();
  await screen.getByRole("checkbox", { name: /second.pdf/ }).click();
  expect(native.resource.mock.calls.map(([, call]) => call.query.after)).toEqual([
    null,
    "older",
    "older",
  ]);
  expect(screen.getByRole("alert").query()).toBeNull();
  expect(screen.getByRole("checkbox").elements()).toHaveLength(2);
  await screen.getByRole("button", { name: "Add to Work (2)" }).click();
  expect(onattach).toHaveBeenCalledExactlyOnceWith(["first.pdf", "second.pdf"]);
  await screen.unmount();
});

test("search starts a new list and cannot be replaced by an old page", async () => {
  const page = deferred();
  const onattach = vi.fn();
  native.resource
    .mockReset()
    .mockResolvedValueOnce(mediaPage(["first.pdf"], "older"))
    .mockReturnValueOnce(page.promise)
    .mockResolvedValueOnce(mediaPage(["budget.pdf"]));
  const screen = await render(WorkMediaPicker, { profile, onattach });
  await screen.getByRole("button", { name: "Show more" }).click();
  await expect.poll(() => native.resource.mock.calls.length).toBe(2);
  const search = screen.getByRole("searchbox", { name: "Search" });
  await search.fill("budget");
  // A filter inside the Work composer must not submit the enclosing form.
  for (const composition of [{ isComposing: true }, { keyCode: 229 }]) {
    const enter = new KeyboardEvent("keydown", {
      key: "Enter",
      ...composition,
      bubbles: true,
      cancelable: true,
    });
    expect(search.element().dispatchEvent(enter)).toBe(true);
  }
  const enter = new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true });
  expect(search.element().dispatchEvent(enter)).toBe(false);
  await expect.element(screen.getByText("budget.pdf")).toBeVisible();
  expect(native.resource.mock.calls[2]![1].query).toMatchObject({
    kind: "media",
    search: "budget",
    after: null,
    trashed: false,
    limit: 100,
  });
  page.resolve(mediaPage(["late.pdf"]));
  await new Promise(requestAnimationFrame);
  await expect.element(search).toHaveFocus();
  expect(screen.getByText("late.pdf").query()).toBeNull();
  expect(screen.getByText("first.pdf").query()).toBeNull();
  await screen.getByRole("checkbox").click();
  await screen.getByRole("button", { name: "Add to Work (1)" }).click();
  expect(onattach).toHaveBeenCalledExactlyOnceWith(["budget.pdf"]);
  await screen.unmount();
});

test("an unavailable library offers retry and keeps file import available", async () => {
  native.resource
    .mockReset()
    .mockResolvedValueOnce({ ...mediaPage(["other.pdf"]), profile: "other" })
    .mockResolvedValueOnce(mediaPage(["own.pdf"]));
  const screen = await render(WorkMediaPicker, { profile, onattach: vi.fn() });
  await expect.element(screen.getByRole("alert")).toBeVisible();
  expect(screen.getByText("other.pdf").query()).toBeNull();
  await expect.element(screen.getByRole("button", { name: "Import file…" })).toBeEnabled();
  await screen.getByRole("button", { name: "Try again" }).click();
  await expect.element(screen.getByText("own.pdf")).toBeVisible();
  expect(screen.getByRole("alert").query()).toBeNull();
  await screen.unmount();
});

test("a closed picker ignores a late import without reading the library again", async () => {
  const result = deferred();
  const onattach = vi.fn();
  native.resource.mockClear().mockResolvedValue({ profile, response: { kind: "page", items: [] } });
  native.mediaImport.mockClear().mockReturnValue(result.promise);
  const screen = await render(WorkMediaPicker, { profile, onattach });
  await screen.getByRole("button", { name: "Import file…" }).click();
  expect(native.mediaImport).toHaveBeenCalledExactlyOnceWith(profile);
  await screen.unmount();
  result.resolve({ status: "ok", data: { kind: "imported", record: { id: "late" } } });
  await new Promise(requestAnimationFrame);
  expect(native.resource).toHaveBeenCalledTimes(1);
  expect(onattach).not.toHaveBeenCalled();
});

test("a profile change drops the previous selection and any import waiting on a refresh", async () => {
  const onattach = vi.fn();
  const refresh = deferred();
  const pageOf = (owner: string, title: string) => ({
    profile: owner,
    response: { kind: "page", items: [{ id: "file", title }] },
  });
  native.resource
    .mockClear()
    .mockResolvedValueOnce(pageOf(profile, "First.pdf"))
    .mockReturnValueOnce(refresh.promise)
    .mockResolvedValue(pageOf("second", "Second.pdf"));
  native.mediaImport.mockResolvedValue({
    status: "ok",
    data: { kind: "imported", record: { id: "late" } },
  });
  const screen = await render(WorkMediaPicker, { profile, onattach });
  await screen.getByRole("checkbox").click();
  await screen.getByRole("button", { name: "Import file…" }).click();
  await expect.poll(() => native.resource.mock.calls.length).toBe(2);
  await expect.element(screen.getByRole("button", { name: "Add to Work (1)" })).toBeDisabled();
  await screen.rerender({ profile: "second", onattach });
  refresh.resolve(pageOf(profile, "Late.pdf"));
  await expect.element(screen.getByText("Second.pdf")).toBeVisible();
  await expect.element(screen.getByRole("checkbox")).not.toBeChecked();
  await expect.element(screen.getByText("Late.pdf")).not.toBeInTheDocument();
  expect(onattach).not.toHaveBeenCalled();
  await screen.unmount();
});

test("an old refusal cannot finish or report an error for a new import", async () => {
  const first = deferred();
  const second = deferred();
  native.resource.mockImplementation(async (owner: string) => ({
    profile: owner,
    response: { kind: "page", items: [] },
  }));
  native.mediaImport.mockReturnValueOnce(first.promise).mockReturnValueOnce(second.promise);
  const onattach = vi.fn();
  const screen = await render(WorkMediaPicker, { profile, onattach });
  const upload = screen.getByRole("button", { name: "Import file…" });
  await upload.click();
  await screen.rerender({ profile: "second", onattach });
  await upload.click();
  first.resolve({ status: "ok", data: { kind: "refused", error: "capacity" } });
  await new Promise(requestAnimationFrame);
  await expect.element(screen.getByRole("button")).toBeDisabled();
  await expect.element(screen.getByRole("alert")).not.toBeInTheDocument();
  second.resolve({ status: "ok", data: { kind: "cancelled" } });
  await expect.element(upload).toBeEnabled();
  expect(onattach).not.toHaveBeenCalled();
  await screen.unmount();
});

test("an outgoing picker cannot attach during the panel transition", async () => {
  const result = deferred();
  const onattach = vi.fn();
  let panel = {};
  native.resource.mockClear().mockResolvedValue({ profile, response: { kind: "page", items: [] } });
  native.mediaImport.mockReturnValueOnce(result.promise);
  const screen = await render(WorkMediaPicker, { profile, onattach, scope: () => panel });
  await screen.getByRole("button", { name: "Import file…" }).click();
  panel = {};
  result.resolve({ status: "ok", data: { kind: "imported", record: { id: "late" } } });
  await new Promise(requestAnimationFrame);
  expect(native.resource).toHaveBeenCalledTimes(1);
  expect(onattach).not.toHaveBeenCalled();
  await screen.unmount();
});
