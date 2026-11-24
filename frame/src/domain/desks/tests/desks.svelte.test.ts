import { beforeEach, expect, it } from "vitest";
import { deskScene, ONE, SIX } from "$shared/testing/desk-scenes";
import { bounded, desks, TITLE_BYTES } from "../desks.svelte";
import { listed, refusal } from "../model";

let scene = deskScene(SIX, undefined, { now: 1_800_000_000_000 });
beforeEach(async () => {
  scene = deskScene(SIX, undefined, { now: 1_800_000_000_000 });
  desks.connect(scene);
  desks.follow("profile/space");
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

it("deletes only with a fresh confirmation, and says why when it cannot", async () => {
  const id = desks.all[2]!.id;
  const asked = await desks.ask(id);
  expect(asked.ok).toBe(true);
  if (!asked.ok) return;
  await desks.rename(id, "Kitchen renovation");
  expect(await desks.remove(id, asked.confirmation)).toEqual({ ok: false, refusal: "changed" });
  expect(desks.all.some((one) => one.id === id)).toBe(true);
  const again = await desks.ask(id);
  if (!again.ok) throw new Error("no confirmation");
  expect(await desks.remove(id, again.confirmation)).toEqual({ ok: true });
  expect(desks.all.some((one) => one.id === id)).toBe(false);
});

it("reads a refusal before any confirmation as running work", async () => {
  scene.refuse("confirm_delete", "conflict");
  expect(await desks.ask(desks.all[1]!.id)).toEqual({ ok: false, refusal: "running" });
  expect(refusal("unavailable")).toBe("busy");
  expect(refusal("not_found")).toBe("gone");
});

it("brings a new desk to the front and names an empty one by nothing", async () => {
  desks.connect(deskScene(ONE, []));
  desks.follow("profile/other");
  await desks.refresh();
  expect(await desks.create()).toEqual({ ok: true });
  expect(desks.current?.empty).toBe(true);
  expect(desks.current?.name).toBeNull();
});

it("bounds titles to whole characters", () => {
  expect(new TextEncoder().encode(bounded("é".repeat(400), TITLE_BYTES)).length).toBe(512);
  expect(bounded("  two   words ", TITLE_BYTES)).toBe("two words");
});

it("lists another desk's pages only while one of them is in front", () => {
  const on = new Map([["tab-b", "desk-b"]]);
  expect(listed("tab-a", on, "desk-a", null)).toBe(true);
  expect(listed("tab-b", on, "desk-a", null)).toBe(false);
  expect(listed("tab-b", on, "desk-a", "tab-b")).toBe(true);
});
