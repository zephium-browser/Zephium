import "$styles/global.css";
import { beforeEach, expect, test, vi } from "vitest";
import { userEvent } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import { NoteSession } from "$domain/notes";
import type { NoteCall, NoteReply, NoteSummary } from "$shared/ipc/bindings";
import NotePanel from "../components/bar/NotePanel.svelte";

const native = vi.hoisted(() => vi.fn<(profile: string, call: NoteCall) => Promise<NoteReply>>());
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ noteCall: native });
});
vi.mock("$shared/lib/close", () => ({ registerCloseTask: () => () => {} }));

const profile = "01J9ZQ3V6Q4M8Y2K7T5R1N0B3P";
const summary = (id: string): NoteSummary => ({
  id,
  title: id,
  path: id + ".md",
  preview: "",
  revision: "1",
  pinned: false,
  trashed: false,
  editable: true,
  created_at: "1",
  modified_at: "1",
});
function page(...ids: string[]): NoteReply {
  return { profile, response: { kind: "page", items: ids.map(summary), next: null } };
}

function delayedPage() {
  let resolve!: (value: NoteReply) => void;
  const promise = new Promise<NoteReply>((done) => (resolve = done));
  return { promise, resolve };
}

beforeEach(() => {
  native.mockReset();
});

async function picker(busy = false) {
  const notes = new NoteSession(profile, "test");
  vi.spyOn(notes, "start").mockResolvedValue();
  const onpick = vi.fn();
  const screen = await render(NotePanel, {
    notes,
    placed: ["Placed"],
    busy,
    oncreate: vi.fn(),
    onpick,
  });
  const field = screen.getByRole("searchbox", { name: "Search notes" });
  return { notes, screen, onpick, field };
}

test("typing retires the old choices before Enter can place one", async () => {
  const next = delayedPage();
  native.mockResolvedValueOnce(page("Old")).mockReturnValueOnce(next.promise);
  const { screen, field, onpick } = await picker();
  const old = screen.getByRole("button", { name: "Old" });
  await expect.element(old).toBeVisible();
  await field.fill("  Plan ");
  (field.element() as HTMLInputElement).form!.requestSubmit();
  expect(onpick).not.toHaveBeenCalled();
  await expect.element(old).not.toBeInTheDocument();
  await expect
    .poll(() => native.mock.calls.at(-1)?.[1])
    .toEqual({
      kind: "list",
      query: { search: "Plan", trashed: false, after: null, limit: 8 },
    });
  next.resolve(page("Placed", "Plan"));
  await expect.element(screen.getByRole("button", { name: "Plan" })).toBeVisible();
  await userEvent.keyboard("{Enter}");
  expect(onpick).toHaveBeenCalledExactlyOnceWith("Plan");
  await screen.unmount();
});

test("a late list cannot replace the results of a newer search", async () => {
  const first = delayedPage();
  native.mockReturnValueOnce(first.promise).mockResolvedValueOnce(page("Plan"));
  const { screen, field, onpick } = await picker();
  await field.fill("Plan");
  await expect.element(screen.getByRole("button", { name: "Plan" })).toBeVisible();
  first.resolve(page("Old"));
  await userEvent.keyboard("{Enter}");
  expect(onpick).toHaveBeenCalledExactlyOnceWith("Plan");
  await screen.unmount();
});

test("Enter respects the same busy state as the note button", async () => {
  native.mockResolvedValue(page("Plan"));
  const { screen, onpick } = await picker(true);
  await expect.element(screen.getByRole("button", { name: "Plan" })).toBeDisabled();
  await userEvent.keyboard("{Enter}");
  expect(onpick).not.toHaveBeenCalled();
  await screen.unmount();
});

test("the open note can join the canvas but cannot link to itself", async () => {
  const pending = delayedPage();
  native.mockReturnValueOnce(pending.promise).mockResolvedValue(page("Open", "Other"));
  const { notes, screen } = await picker();
  notes.note = {
    id: "Open",
    summary: summary("Open"),
    source: "",
    version: 1,
    editable: true,
    trashed: false,
  };
  pending.resolve(page("Open", "Other"));
  await expect.element(screen.getByRole("button", { name: "Open" })).toBeVisible();
  expect(await notes.find("")).toEqual([summary("Other")]);
  await screen.unmount();
});

test("a refused search can be retried without losing the query", async () => {
  native
    .mockResolvedValueOnce(page())
    .mockResolvedValueOnce({ ...page("Other profile"), profile: "other" })
    .mockResolvedValueOnce(page());
  const { screen, field } = await picker();
  await expect.element(screen.getByText("No notes yet")).toBeVisible();
  await field.fill("No plans");
  await expect.element(screen.getByText("Notes are unavailable right now")).toBeVisible();
  await expect.element(screen.getByText("No notes match")).not.toBeInTheDocument();
  await expect.element(screen.getByText("Other profile")).not.toBeInTheDocument();
  await screen.getByRole("button", { name: "Try again" }).click();
  await expect.element(screen.getByText("No notes match")).toBeVisible();
  await expect.element(field).toHaveFocus();
  expect(native.mock.calls[2]).toEqual(native.mock.calls[1]);
  await screen.unmount();
});
