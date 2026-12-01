import { expect, it, vi } from "vitest";
import type { DeskRefusal } from "../model";
import {
  DESK_ELEMENT_LIMIT,
  DeskPlacements,
  admitElements,
  deskThingKey,
  type DeskElement,
  type DeskPlacement,
  type DeskThing,
} from "../placement.svelte";

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((done) => {
    resolve = done;
  });
  return { promise, resolve };
}

const thing = { search: "search" };
const elements = { things: () => [], add: vi.fn(), remove: vi.fn() };
const points = (length: number) =>
  Array.from({ length }, (_, index) => ({ thing: { search: `s-${index}` }, x: index, y: 0 }));
const move = (x: number) => [{ thing, x, y: 0 }];

it("clamps integer canvas coordinates and refuses non-finite or oversized patches", async () => {
  const place = vi.fn(async () => ({ ok: true }) as const);
  const tidy = vi.fn(async () => ({ ok: true }) as const);
  const desk = new DeskPlacements({ placement: () => undefined, place, tidy, ...elements });
  expect(
    desk.place([
      { thing, x: 1_000_001, y: -1_000_001 },
      {
        thing: { page: "saved" },
        x: 12.6,
        y: -9.1,
      },
    ]),
  ).toBe(true);
  expect(place).toHaveBeenCalledWith([
    { thing, x: 1_000_000, y: -1_000_000 },
    { thing: { page: "saved" }, x: 13, y: -9 },
  ]);
  await Promise.resolve();
  expect(desk.place(points(64))).toBe(true);
  expect(place).toHaveBeenCalledTimes(2);
  expect(desk.place(points(65))).toBe(false);
  expect(desk.tidy(points(65).map((change) => change.thing))).toBe(false);
  expect(desk.failure).toBe("full");
  expect(desk.place(move(NaN))).toBe(false);
  expect(desk.failure).toBe("invalid");
  expect(place).toHaveBeenCalledTimes(2);
  expect(tidy).not.toHaveBeenCalled();
});

it("serializes writes and coalesces the successor by thing, including tidy", async () => {
  const placed = new Map<string, DeskPlacement>();
  const first = deferred<{ ok: true }>();
  const place = vi
    .fn()
    .mockImplementationOnce(() => first.promise)
    .mockImplementation(async () => ({ ok: true }));
  const tidy = vi.fn(async () => ({ ok: true }) as const);
  const desk = new DeskPlacements({
    placement: (item) => placed.get(deskThingKey(item)),
    place,
    tidy,
    ...elements,
  });
  desk.place(move(1));
  desk.place(move(2));
  desk.place(move(3));
  desk.tidy([thing]);
  const other: DeskThing = { request: "one" };
  desk.place([{ thing: other, x: 42, y: 2 }]);
  expect(desk.position(thing)).toBeUndefined();
  expect(desk.position(other)).toEqual({ x: 42, y: 2 });
  expect(desk.placement(other)).toBeUndefined();
  expect(place).toHaveBeenCalledTimes(1);
  expect(tidy).not.toHaveBeenCalled();
  expect(desk.place(points(64))).toBe(false);
  placed.set(deskThingKey(thing), { x: 1, y: 0 });
  first.resolve({ ok: true });
  await vi.waitFor(() => expect(place).toHaveBeenCalledTimes(2));
  expect(tidy).toHaveBeenCalledExactlyOnceWith([thing]);
  expect(place).toHaveBeenLastCalledWith([{ thing: other, x: 42, y: 2 }]);
});

it("rolls a refused or failed operation back to the projection", async () => {
  const saved = { x: 12, y: -4 };
  const reply = deferred<{ ok: false; refusal: DeskRefusal }>();
  const place = vi
    .fn()
    .mockImplementationOnce(() => reply.promise)
    .mockRejectedValueOnce(new Error());
  const desk = new DeskPlacements({ placement: () => saved, place, tidy: vi.fn(), ...elements });
  desk.place(move(42));
  expect(desk.position(thing)).toEqual({ x: 42, y: 0 });
  reply.resolve({ ok: false, refusal: "changed" });
  await vi.waitFor(() => expect(desk.failure).toBe("changed"));
  expect(desk.position(thing)).toEqual(saved);
  desk.place(move(60));
  await vi.waitFor(() => expect(desk.failure).toBe("unknown"));
  expect(desk.position(thing)).toEqual(saved);
});

const element = (id: string, extra: Partial<DeskElement> = {}): DeskElement => ({
  element: id,
  kind: "note",
  resource: `r-${id}`,
  title: "Note",
  placement: { x: 10, y: 20 },
  ...extra,
});

it("admits only what it can draw, bounded, and reads an element's place from the model", () => {
  const list = [
    element("a"),
    element("a"),
    element("b", { kind: "poster" as never }),
    element("c", { resource: "" }),
    element("d", { placement: { x: 1.5, y: 0 }, title: "x".repeat(400) }),
    element("e".repeat(129)),
  ];
  const desk = new DeskPlacements({
    placement: () => undefined,
    place: vi.fn(),
    tidy: vi.fn(),
    things: () => list,
    add: vi.fn(),
    remove: vi.fn(),
  });
  expect(desk.things.map((one) => one.element)).toEqual(["a", "d"]);
  expect(desk.things[1]).toMatchObject({ placement: null });
  expect(desk.things[1]!.title).toHaveLength(200);
  expect(desk.placement({ element: "a" })).toEqual({ x: 10, y: 20 });
  expect(desk.placement({ element: "d" })).toBeUndefined();
  const many = Array.from({ length: DESK_ELEMENT_LIMIT + 4 }, (_, n) => element(`n${n}`));
  expect(admitElements(many)).toHaveLength(DESK_ELEMENT_LIMIT);
});

it("keeps a resource native did not take, and offers the same one again", async () => {
  const add = vi
    .fn()
    .mockResolvedValueOnce({ ok: false, refusal: "busy" })
    .mockRejectedValueOnce(new Error())
    .mockResolvedValueOnce({ ok: true });
  const desk = new DeskPlacements({
    placement: () => undefined,
    place: vi.fn(),
    tidy: vi.fn(),
    things: () => [],
    add,
    remove: vi.fn(),
  });
  expect(await desk.add("table", "r-1", { x: 3.4, y: 2_000_000 })).toBe(false);
  expect(add).toHaveBeenLastCalledWith("table", "r-1", { x: 3, y: 1_000_000 });
  expect(desk.failure).toBe("busy");
  expect(desk.unattached).toEqual({ kind: "table", resource: "r-1", at: { x: 3, y: 1_000_000 } });
  expect(await desk.retry()).toBe(false);
  expect(desk.failure).toBe("unknown");
  expect(await desk.retry()).toBe(true);
  expect(add).toHaveBeenCalledTimes(3);
  expect(add).toHaveBeenLastCalledWith("table", "r-1", { x: 3, y: 1_000_000 });
  expect(desk.unattached).toBeNull();
  expect(await desk.add("poster" as never, "r-2", { x: 0, y: 0 })).toBe(false);
  expect(await desk.add("note", "r-2", { x: NaN, y: 0 })).toBe(false);
  expect(desk.failure).toBe("invalid");
  expect(add).toHaveBeenCalledTimes(3);
});

it("refuses to add past the limit, keeping the resource, and reports a refused removal", async () => {
  const full = Array.from({ length: DESK_ELEMENT_LIMIT }, (_, n) => element(`n${n}`));
  const add = vi.fn();
  const remove = vi
    .fn()
    .mockResolvedValueOnce({ ok: false, refusal: "gone" })
    .mockResolvedValueOnce({ ok: true });
  const desk = new DeskPlacements({
    placement: () => undefined,
    place: vi.fn(),
    tidy: vi.fn(),
    things: () => full,
    add,
    remove,
  });
  expect(await desk.add("note", "r-new", { x: 0, y: 0 })).toBe(false);
  expect(desk.failure).toBe("full");
  expect(desk.unattached?.resource).toBe("r-new");
  expect(add).not.toHaveBeenCalled();
  expect(await desk.remove("n1")).toBe(false);
  expect(desk.failure).toBe("gone");
  expect(await desk.remove("n1")).toBe(true);
  expect(await desk.remove("")).toBe(false);
  expect(remove).toHaveBeenCalledTimes(2);
});
