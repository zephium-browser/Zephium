import { beforeEach, expect, it, vi } from "vitest";
import type {
  DeskIntentV1,
  DeskResponseV1,
  DeskSaveRefusal,
  WorkEnvironmentSummary,
} from "$shared/ipc/bindings";
import { deskScene, ONE, SIX } from "$shared/testing/desk-scenes";
import { bounded, Desks, TITLE_BYTES } from "../desks.svelte";
import { card, deskLabel, refusal } from "../model";

let desks: Desks;
let scene: ReturnType<typeof deskScene>;
beforeEach(async () => {
  desks = new Desks();
  scene = deskScene(SIX, undefined, { now: 1_800_000_000_000 });
  desks.connect(scene);
  desks.follow("profile/space", "space");
  await desks.refresh();
});

it("lists the desk in front first, then the rest by when they were used", () => {
  expect(desks.current?.name).toBe("Lisbon in March");
  expect(desks.all.map((one) => one.name)).toEqual([
    "Lisbon in March",
    "standing desk under 400",
    "Kitchen",
    "typescript satisfies operator",
    "Taxes 2026",
    null,
  ]);
  expect(desks.held).toBe(2);
});

it("lists a desk left empty and unnamed only while it is in front", () => {
  const blank = desks.all.find((one) => one.name === null)!;
  expect(blank.empty).toBe(true);
  expect(desks.listed.map((one) => one.id)).not.toContain(blank.id);
  expect(desks.listed.map((one) => one.name)).toContain("Taxes 2026");
});

it("loads the shown desk and refreshes it only for its scope while it is shown", async () => {
  const call = vi.fn(scene.call);
  desks.connect({ call });
  await desks.refresh();
  const id = desks.current!.id;
  const thing = { search: "search" };
  const point = { x: 20, y: -30 };
  await scene.call({ kind: "place", desk: id, expected: "1", changes: [{ thing, ...point }] });
  const hide = desks.showPlacements(id);
  await vi.waitFor(() => expect(desks.placements(id).placement(thing)).toEqual(point));
  const model = desks.placements(id);

  await scene.call({ kind: "tidy", desk: id, expected: "2", things: [thing] });
  call.mockClear();
  desks.refreshPlacements("profile/other-space");
  expect(call).not.toHaveBeenCalled();
  desks.refreshPlacements("profile/space");
  await vi.waitFor(() => expect(model.placement(thing)).toBeUndefined());
  expect(call).toHaveBeenCalledExactlyOnceWith({ kind: "contents", desk: id });

  hide();
  call.mockClear();
  desks.refreshPlacements("profile/space");
  expect(call).not.toHaveBeenCalled();
});

it("uses an explicit placement override when native placement is available", async () => {
  const call = vi.fn(scene.call);
  desks.connect({ call });
  await desks.refresh();
  const id = desks.current!.id;
  const point = { x: 20, y: -30 };
  const add = vi.fn(async () => ({ ok: true }) as const);
  desks.connectPlacement(() => ({
    placement: () => point,
    things: () => [],
    place: vi.fn(),
    tidy: vi.fn(),
    add,
    remove: vi.fn(),
  }));
  call.mockClear();
  const hide = desks.showPlacements(id);
  expect(desks.placements(id).placement({ search: "search" })).toEqual(point);
  expect(await desks.placements(id).add("note", "note", point)).toBe(true);
  expect(add).toHaveBeenCalledExactlyOnceWith("note", "note", point);
  expect(call).not.toHaveBeenCalled();
  hide();
});

it("deletes only with a fresh confirmation, and says why when it cannot", async () => {
  const id = desks.all[2]!.id;
  const asked = await desks.ask(id);
  expect(asked.ok).toBe(true);
  if (!asked.ok) return;
  scene.refuse("delete", "running");
  expect(await desks.remove(id, asked.confirmation)).toEqual({ ok: false, refusal: "running" });
  await desks.rename(id, "Kitchen renovation");
  expect(await desks.remove(id, asked.confirmation)).toEqual({ ok: false, refusal: "changed" });
  expect(desks.all.some((one) => one.id === id)).toBe(true);
  const again = await desks.ask(id);
  if (!again.ok) throw new Error("no confirmation");
  expect(await desks.remove(id, again.confirmation)).toEqual({ ok: true });
  expect(desks.all.some((one) => one.id === id)).toBe(false);
});

it("shows the native conflict at confirmation", async () => {
  scene.refuse("confirm_delete", "conflict");
  expect(await desks.ask(desks.all[1]!.id)).toEqual({ ok: false, refusal: "changed" });
  expect(refusal("unavailable")).toBe("busy");
  expect(refusal("not_found")).toBe("gone");
});

it.each([
  ["running", "running"],
  ["conflict", "changed"],
  ["capacity", "full"],
  ["corrupt_run", "corrupt"],
  ["unavailable", "busy"],
  ["profile_unavailable", "busy"],
  ["shutdown", "busy"],
  ["review_required", "changed"],
  ["invalid", "invalid"],
  ["not_found", "gone"],
  ["outcome_unknown", "unknown"],
] as const)(
  "keeps the current desk and reports %s from a rejected create",
  async (error, words) => {
    const front = desks.selected;
    scene.refuse("create", error);
    expect(await desks.create("Another desk")).toEqual({ ok: false, refusal: words });
    expect(desks.selected).toBe(front);
    expect(desks.all.some((desk) => desk.name === "Another desk")).toBe(false);
  },
);

it("brings a new desk to the front only after the reply", async () => {
  desks.connect(deskScene(ONE, [], { space: "other" }));
  desks.follow("profile/other", "other");
  await desks.refresh();
  const prior = desks.current?.id;
  const create = desks.create();
  expect(desks.current?.id).toBe(prior);
  expect(await create).toEqual({ ok: true });
  await desks.refresh();
  expect(desks.current?.empty).toBe(true);
  expect(desks.current?.name).toBeNull();
});

it("bounds titles and queries to whole characters", async () => {
  expect(new TextEncoder().encode(bounded("é".repeat(400), TITLE_BYTES)).length).toBe(512);
  expect(bounded("  two   words ", TITLE_BYTES)).toBe("two words");
  const call = vi.fn(scene.call);
  desks.connect({ call });
  await desks.refresh();
  await desks.find("é".repeat(200));
  expect(call).toHaveBeenCalledWith({ kind: "find", query: "é".repeat(128), limit: 32 });
});

it("refuses oversized create and rename titles without changing them", async () => {
  const call = vi.fn(scene.call);
  desks.connect({ call });
  await desks.refresh();
  const atLimit = "é".repeat(TITLE_BYTES / 2);
  await expect(desks.create(atLimit)).resolves.toEqual({ ok: true });
  expect(call).toHaveBeenCalledWith({ kind: "create", title: atLimit });
  await desks.refresh();
  const current = desks.current!;
  call.mockClear();
  await expect(desks.create(atLimit + "x")).resolves.toEqual({ ok: false, refusal: "full" });
  await expect(desks.rename(current.id, atLimit + "x")).resolves.toEqual({
    ok: false,
    refusal: "full",
  });
  expect(call).not.toHaveBeenCalled();
  await expect(desks.rename(current.id, "")).resolves.toEqual({ ok: true });
  expect(desks.current?.name).toBeNull();
});

it("names a desk from its title, its first request, or its contents", async () => {
  const list = await scene.call({ kind: "list", after: null, limit: 1 });
  if (list.kind !== "listed" || !list.desks[0]) throw new Error("expected one desk");
  const desk = {
    ...list.desks[0],
    name: " First run’s name ",
    requests: ["First search", "Second search"],
  };
  const label = (changes: Partial<WorkEnvironmentSummary>) =>
    deskLabel(card({ ...desk, ...changes }, desk.id));
  expect(label({})).toBe("Lisbon in March");
  expect(label({ title: " \t\u0000 " })).toBe("First run’s name");
  expect(label({ title: "", name: null })).toBe("First search");
  expect(label({ title: "", name: null, requests: [" \t\u0000 ", "Second search"] })).toBe(
    "Untitled desk",
  );
  expect(label({ title: "", name: null, requests: [] })).toBe("Untitled desk");
  expect(label({ title: "", name: null, requests: [], empty: true })).toBe("Untitled desk");
  // Before its first request a desk is untitled; the area's name ("Area") is never its name.
  expect(deskLabel(null)).toBe("Untitled desk");
});

it.each(["selected", "applied"] as const)(
  "opens a page by its stable ID when native returns %s",
  async (kind) => {
    const call = vi.fn((intent: DeskIntentV1): Promise<DeskResponseV1> =>
      intent.kind === "open_page"
        ? Promise.resolve(kind === "selected" ? { kind, id: intent.desk } : { kind })
        : scene.call(intent),
    );
    desks.connect({ call });
    await desks.refresh();
    const desk = desks.selected!;
    expect(await desks.openPage(desk, "page-stable")).toEqual({ ok: true });
    expect(call).toHaveBeenCalledWith({ kind: "open_page", desk, page: "page-stable" });
  },
);

it("ignores a delayed reply issued from a different desk", async () => {
  let finish: ((reply: DeskResponseV1) => void) | undefined;
  const call = (intent: DeskIntentV1) =>
    intent.kind === "open_page"
      ? new Promise<DeskResponseV1>((resolve) => {
          finish = resolve;
        })
      : scene.call(intent);
  desks.connect({ call });
  await desks.refresh();
  const pending = desks.openPage(desks.selected!, "page-stable");
  const next = desks.all[1]!.id;
  expect(await desks.open(next)).toEqual({ ok: true });
  finish?.({ kind: "error", error: "corrupt_run" });
  expect(await pending).toEqual({ ok: false, ignored: true });
  expect(desks.selected).toBe(next);
});

it("discards delayed and mismatched replies from another Space", async () => {
  let finish: ((reply: DeskResponseV1) => void) | undefined;
  const call = (intent: DeskIntentV1) =>
    intent.kind === "list"
      ? scene.call(intent)
      : new Promise<DeskResponseV1>((resolve) => {
          finish = resolve;
        });
  desks.connect({ call });
  await desks.refresh();
  const pending = desks.create();
  desks.follow("profile/away", "away");
  finish?.({ kind: "selected", id: "other" });
  expect(await pending).toEqual({ ok: false, ignored: true });
  await desks.refresh();
  expect(desks.selected).toBeNull();
  expect(desks.all).toEqual([]);
});

it("sends no intent when the private or unbound projection clears the scope", async () => {
  const call = vi.fn(scene.call);
  desks.connect({ call });
  await desks.refresh();
  call.mockClear();
  desks.follow(null);
  await desks.refresh();
  expect(await desks.create()).toEqual({ ok: false, ignored: true });
  expect(call).not.toHaveBeenCalled();
});

it.each<DeskSaveRefusal>(["capacity", "unavailable", "conflict", "corrupt"])(
  "announces an opened tab that could not be kept (%s) once per desk",
  (refusal) => {
    const disposition = {
      operation_id: "one",
      outcome: { opened_not_kept: { refusal } },
      reason: "invalid_input",
    } as const;
    expect(desks.observe(disposition)).toBe(refusal);
    const note = desks.notice;
    expect(note).toMatchObject({ desk: desks.selected, kind: refusal });
    desks.observe(disposition);
    expect(desks.notice).toBe(note);
  },
);

it("reports unknown storage settlement separately from an opened-but-unsaved tab", () => {
  expect(
    desks.observe({
      operation_id: "one",
      outcome: "rejected",
      reason: "store_outcome_unknown",
    }),
  ).toBe("outcome_unknown");
  expect(desks.notice?.kind).toBe("outcome_unknown");
  expect(
    desks.observe({ operation_id: "two", outcome: "applied", reason: "mutation_applied" }),
  ).toBeNull();
});

it("reports a lost mutation reply as unknown", async () => {
  desks.connect({
    call: (intent) => (intent.kind === "create" ? Promise.reject(new Error()) : scene.call(intent)),
  });
  await desks.refresh();
  expect(await desks.create()).toEqual({ ok: false, refusal: "unknown" });
});

it("refuses a list that runs past the bounded page count", async () => {
  const call = vi.fn(async (): Promise<DeskResponseV1> => ({
    kind: "listed",
    desks: [],
    next: "repeated",
    selected: null,
    held: 0,
  }));
  const boundedDesks = new Desks();
  boundedDesks.connect({ call });
  boundedDesks.follow("profile/space");
  await vi.waitFor(() => expect(boundedDesks.failure).toBe("full"));
  expect(call).toHaveBeenCalledTimes(64);
  expect(boundedDesks.all).toEqual([]);
});

it("refuses held records beyond the bounded page count", async () => {
  const call = vi.fn((intent: DeskIntentV1): Promise<DeskResponseV1> =>
    intent.kind === "held_list"
      ? Promise.resolve({ kind: "held", desks: [], next: "repeated" })
      : scene.call(intent),
  );
  desks.connect({ call });
  await desks.refresh();
  call.mockClear();
  expect(await desks.heldList()).toEqual({ ok: false, refusal: "full" });
  expect(call).toHaveBeenCalledTimes(32);
});

it("moves and erases held desks after native replies", async () => {
  const first = await desks.heldList();
  if (!first.ok) throw new Error("no held records");
  const [readable, unreadable] = first.desks;
  expect(desks.held).toBe(2);
  expect(await desks.heldMove(readable!, "space")).toEqual({ ok: true });
  expect(desks.held).toBe(1);
  expect(desks.all.some((desk) => desk.id === readable!.id)).toBe(true);
  expect(await desks.heldRemove(unreadable!)).toEqual({ ok: true });
  expect(desks.held).toBe(0);
  expect(await desks.heldList()).toEqual({ ok: true, desks: [] });
});

it("preserves the admitted roster when a later list read is unavailable", async () => {
  const roster = desks.all.map((desk) => desk.id);
  scene.refuse("list", "unavailable");
  await desks.refresh();
  expect(desks.failure).toBe("busy");
  expect(desks.all.map((desk) => desk.id)).toEqual(roster);
});
