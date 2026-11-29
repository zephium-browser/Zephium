import { beforeEach, expect, it, vi } from "vitest";
import type { DeskIntentV1, DeskResponseV1, DeskSaveRefusal } from "$shared/ipc/bindings";
import { deskScene, ONE, SIX } from "$shared/testing/desk-scenes";
import { Desks } from "../desks.svelte";
import type { DeskPlacementPort } from "../index";

let desks: Desks;
let scene: ReturnType<typeof deskScene>;
beforeEach(async () => {
  desks = new Desks();
  scene = deskScene(SIX, undefined, { now: 1_800_000_000_000 });
  desks.connect(scene);
  desks.follow("profile/space", "space");
  await desks.refresh();
});

it("loads the shown desk and refreshes it only for its scope while it is shown", async () => {
  const call = vi.fn(scene.call);
  desks.connect({ call });
  await desks.refresh();
  const id = desks.selected!;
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
  const id = desks.selected!;
  const point = { x: 20, y: -30 };
  const add = vi.fn(async () => ({ ok: true }) as const);
  const override: DeskPlacementPort = {
    placement: () => point,
    things: () => [],
    place: vi.fn(),
    tidy: vi.fn(),
    add,
    remove: vi.fn(),
  };
  desks.connectPlacement(() => override);
  call.mockClear();
  const hide = desks.showPlacements(id);
  expect(desks.placements(id).placement({ search: "search" })).toEqual(point);
  expect(await desks.placements(id).add("note", "note", point)).toBe(true);
  expect(add).toHaveBeenCalledExactlyOnceWith("note", "note", point);
  expect(call).not.toHaveBeenCalled();
  hide();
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
] as const)("keeps the current desk and reports %s from a refused open", async (error, words) => {
  const front = desks.selected;
  scene.refuse("open", error);
  expect(await desks.open("another-desk")).toEqual({ ok: false, refusal: words });
  expect(desks.selected).toBe(front);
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
  const page = await scene.call({ kind: "list", after: null, limit: 32 });
  if (page.kind !== "listed" || !page.desks[1]) throw new Error("expected a second desk");
  const next = page.desks[1].id;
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
  const pending = desks.open("other");
  desks.follow("profile/away", "away");
  finish?.({ kind: "selected", id: "other" });
  expect(await pending).toEqual({ ok: false, ignored: true });
  await desks.refresh();
  expect(desks.selected).toBeNull();

  const away = deskScene(ONE, [], { space: "away" });
  const page = await away.call({ kind: "list", after: null, limit: 1 });
  if (page.kind !== "listed" || !page.selected) throw new Error("expected an away desk");
  desks.connect(away);
  await desks.refresh();
  expect(desks.selected).toBe(page.selected);
});

it("sends no intent when the private or unbound projection clears the scope", async () => {
  const call = vi.fn(scene.call);
  desks.connect({ call });
  await desks.refresh();
  call.mockClear();
  desks.follow(null);
  await desks.refresh();
  expect(await desks.open("other")).toEqual({ ok: false, ignored: true });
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
    call: (intent) => (intent.kind === "open" ? Promise.reject(new Error()) : scene.call(intent)),
  });
  await desks.refresh();
  expect(await desks.open("other")).toEqual({ ok: false, refusal: "unknown" });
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
  expect(boundedDesks.selected).toBeNull();
});

it("preserves the selected desk when a later list read is unavailable", async () => {
  const selected = desks.selected;
  scene.refuse("list", "unavailable");
  await desks.refresh();
  expect(desks.failure).toBe("busy");
  expect(desks.selected).toBe(selected);
});
