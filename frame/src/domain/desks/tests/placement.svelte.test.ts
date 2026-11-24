import { expect, it, vi } from "vitest";
import type { DeskRefusal } from "../model";
import {
  DeskPlacements,
  deskThingKey,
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
const points = (length: number) =>
  Array.from({ length }, (_, index) => ({ thing: { search: `s-${index}` }, x: index, y: 0 }));
const move = (x: number) => [{ thing, x, y: 0 }];

it("clamps integer canvas coordinates and refuses non-finite or oversized patches", async () => {
  const place = vi.fn(async () => ({ ok: true }) as const);
  const tidy = vi.fn(async () => ({ ok: true }) as const);
  const desk = new DeskPlacements({ placement: () => undefined, place, tidy });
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
  const desk = new DeskPlacements({ placement: () => saved, place, tidy: vi.fn() });
  desk.place(move(42));
  expect(desk.position(thing)).toEqual({ x: 42, y: 0 });
  reply.resolve({ ok: false, refusal: "changed" });
  await vi.waitFor(() => expect(desk.failure).toBe("changed"));
  expect(desk.position(thing)).toEqual(saved);
  desk.place(move(60));
  await vi.waitFor(() => expect(desk.failure).toBe("unknown"));
  expect(desk.position(thing)).toEqual(saved);
});
