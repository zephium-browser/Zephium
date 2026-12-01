import { expect, it, vi } from "vitest";
import type {
  DeskCanvas_Serialize,
  DeskIntentV1_Deserialize,
  DeskResponseV1_Serialize,
} from "$shared/ipc/bindings";
import { NativeDeskPlacement } from "../native-placement.svelte";
import { DESK_COORDINATE_LIMIT } from "../placement.svelte";

const desk = "desk";
const search = { search: "search" };
const at = { x: 123, y: -45 };
const moves = [{ thing: search, ...at }];
const note = {
  element: "element",
  resource: "note",
  kind: "note",
  title: "My note",
  placement: at,
} as const;
const read = { kind: "contents", desk } as const;
const contents = (
  view_revision: string,
  fields?: Partial<DeskCanvas_Serialize>,
): DeskResponseV1_Serialize => ({
  kind: "contents",
  contents: {
    id: desk,
    view_revision,
    sessions: [],
    searches: [],
    pages: [],
    requests: [],
    things: [],
    ...fields,
  },
});
const applied = (view_revision: string): DeskResponseV1_Serialize => ({
  kind: "canvas_applied",
  view_revision,
  replayed: false,
});
const conflict = { kind: "error", error: "conflict" } as const;

function deferred() {
  let resolve!: (value: DeskResponseV1_Serialize) => void;
  const promise = new Promise<DeskResponseV1_Serialize>((done) => {
    resolve = done;
  });
  return { promise, resolve };
}

function fixture(current = () => true) {
  const call = vi.fn<(intent: DeskIntentV1_Deserialize) => Promise<DeskResponseV1_Serialize>>();
  return { call, port: new NativeDeskPlacement(desk, call, current) };
}

it("reads and admits the desk's native contents", async () => {
  const { port, call } = fixture();
  call.mockResolvedValueOnce(contents("2", { id: "elsewhere", things: [note] }));
  expect(await port.refresh()).toEqual({ ok: false, refusal: "busy" });
  expect(port.things()).toEqual([]);

  call.mockResolvedValueOnce(
    contents("2", {
      searches: [
        { ...search, placement: { x: DESK_COORDINATE_LIMIT + 1, y: at.y } },
        { search: "", placement: at },
        { search: "fraction", placement: { ...at, x: 1.5 } },
      ],
      pages: [{ page: "page", placement: at }],
      requests: [{ request: "request", placement: at }],
      things: [
        note,
        { ...note, resource: "" },
        { ...note, element: "other", kind: "unknown" as "note" },
      ],
    }),
  );
  expect(await port.refresh()).toEqual({ ok: true });
  expect(call).toHaveBeenLastCalledWith(read);
  expect(port.placement(search)).toEqual({ ...at, x: DESK_COORDINATE_LIMIT });
  expect(port.placement({ search: "" })).toBeUndefined();
  expect(port.placement({ search: "fraction" })).toBeUndefined();
  expect(port.placement({ page: "page" })).toEqual(at);
  expect(port.placement({ request: "request" })).toEqual(at);
  expect(port.placement({ element: note.element })).toEqual(at);
  expect(port.things()).toEqual([note]);
});

it.each([
  ["searches", "search", 32],
  ["pages", "page", 256],
  ["requests", "request", 32],
] as const)("ignores %s beyond the projection limit", async (list, field, limit) => {
  const { port, call } = fixture();
  call.mockResolvedValueOnce(
    contents("1", {
      [list]: Array.from({ length: limit + 1 }, (_, index) => ({
        [field]: String(index),
        placement: at,
      })),
    }),
  );
  await port.refresh();
  expect(port.placement({ [field]: String(limit - 1) } as typeof search)).toEqual(at);
  expect(port.placement({ [field]: String(limit) } as typeof search)).toBeUndefined();
});

it("waits for authoritative placement before settling a write", async () => {
  const { port, call } = fixture();
  call.mockResolvedValueOnce(contents("1"));
  await port.refresh();
  const reload = deferred();
  call.mockResolvedValueOnce(applied("2")).mockReturnValueOnce(reload.promise);
  const saved = vi.fn();
  const pending = port.place(moves).then((result) => saved(result, port.placement(search)));
  await Promise.resolve();
  expect(call.mock.calls.flat()).toEqual([
    read,
    { kind: "place", desk, expected: "1", changes: moves },
    read,
  ]);
  expect(port.placement(search)).toBeUndefined();
  expect(saved).not.toHaveBeenCalled();
  const nativePoint = { x: 9, y: 8 };
  reload.resolve(contents("2", { searches: [{ ...search, placement: nativePoint }] }));
  await pending;
  expect(saved).toHaveBeenCalledExactlyOnceWith({ ok: true }, nativePoint);

  call.mockResolvedValueOnce(applied("3")).mockResolvedValueOnce(contents("3"));
  expect(await port.tidy([search])).toEqual({ ok: true });
  expect(call).toHaveBeenCalledWith({ kind: "tidy", desk, expected: "2", things: [search] });
  expect(port.placement(search)).toBeUndefined();
});

it("rereads a stale revision and retries the same change once", async () => {
  const { port, call } = fixture();
  call
    .mockResolvedValueOnce(contents("1"))
    .mockResolvedValueOnce(conflict)
    .mockResolvedValueOnce(contents("2"))
    .mockResolvedValueOnce(applied("3"))
    .mockResolvedValueOnce(contents("3", { searches: [{ ...search, placement: at }] }));
  expect(await port.place(moves)).toEqual({ ok: true });
  expect(call.mock.calls.flat()).toEqual([
    read,
    { kind: "place", desk, expected: "1", changes: moves },
    read,
    { kind: "place", desk, expected: "2", changes: moves },
    read,
  ]);
  expect(port.placement(search)).toEqual(at);
});

it("settles the second conflict and preserves the current projection on refusal", async () => {
  const { port, call } = fixture();
  const before = { x: 1, y: 2 };
  call
    .mockResolvedValueOnce(contents("1"))
    .mockResolvedValueOnce(conflict)
    .mockResolvedValueOnce(contents("2", { searches: [{ ...search, placement: before }] }))
    .mockResolvedValueOnce(conflict);
  expect(await port.place(moves)).toEqual({ ok: false, refusal: "changed" });
  expect(call).toHaveBeenCalledTimes(4);
  expect(port.placement(search)).toEqual(before);

  call.mockClear().mockResolvedValueOnce({ kind: "error", error: "capacity" });
  expect(await port.tidy([search])).toEqual({ ok: false, refusal: "full" });
  expect(call).toHaveBeenCalledExactlyOnceWith({
    kind: "tidy",
    desk,
    expected: "2",
    things: [search],
  });
  expect(port.placement(search)).toEqual(before);
});

it("sends distinct command IDs for add at a point and remove", async () => {
  const { port, call } = fixture();
  call.mockResolvedValueOnce(applied("2")).mockResolvedValueOnce(contents("2", { things: [note] }));
  expect(await port.add("note", note.resource, at)).toEqual({ ok: true });
  const add = call.mock.calls[0]?.[0];
  const commandFormat = /^[0-7][0-9A-HJKMNP-TV-Z]{25}$/u;
  expect(add).toEqual({
    kind: "add",
    desk,
    command: expect.stringMatching(commandFormat),
    resource_kind: "note",
    resource: note.resource,
    at,
  });
  expect(call).toHaveBeenLastCalledWith(read);
  expect(port.things()).toEqual([note]);

  call.mockResolvedValueOnce(applied("3")).mockResolvedValueOnce(contents("3"));
  expect(await port.remove(note.element)).toEqual({ ok: true });
  const remove = call.mock.calls[2]?.[0];
  expect(remove).toEqual({
    kind: "remove",
    desk,
    command: expect.stringMatching(commandFormat),
    element: note.element,
  });
  expect(remove?.command).not.toBe(add?.command);
  expect(call).toHaveBeenLastCalledWith(read);
  expect(port.things()).toEqual([]);
});

it("keeps an acknowledged revision while a delayed read or scope change cannot publish", async () => {
  let current = true;
  const { port, call } = fixture(() => current);
  call.mockResolvedValueOnce(contents("1"));
  await port.refresh();
  const old = deferred();
  call
    .mockReturnValueOnce(old.promise)
    .mockResolvedValueOnce(applied("2"))
    .mockResolvedValueOnce(contents("1"));
  const initialRead = port.refresh();
  expect(await port.place(moves)).toEqual({ ok: false, refusal: "unknown" });
  expect(port.placement(search)).toBeUndefined();
  call
    .mockResolvedValueOnce(applied("3"))
    .mockResolvedValueOnce(contents("3", { searches: [{ ...search, placement: at }] }));
  expect(await port.place(moves)).toEqual({ ok: true });
  expect(call).toHaveBeenCalledWith({ kind: "place", desk, expected: "2", changes: moves });
  old.resolve(contents("1"));
  await initialRead;
  expect(port.placement(search)).toEqual(at);

  call.mockResolvedValueOnce(contents("4"));
  const leaving = port.refresh();
  current = false;
  expect(await leaving).toEqual({ ok: false, refusal: "busy" });
  expect(port.placement(search)).toEqual(at);
});
