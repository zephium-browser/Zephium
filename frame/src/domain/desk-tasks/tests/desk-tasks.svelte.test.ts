import { test, expect, vi } from "vitest";
import { DeskTasks, deskTasks } from "../index";

test("following a desk exposes an empty projection and starts no timers", async () => {
  vi.useFakeTimers();
  try {
    const scope = { profile: "p", space: "s", desk: "d" };
    const rows = deskTasks.rows;
    expect(deskTasks.scope).toBeNull();
    deskTasks.follow(scope);
    expect(deskTasks.scope).toEqual(scope);
    expect(deskTasks.rows).toEqual([]);
    expect(deskTasks.needsYou).toBe(0);
    expect(await deskTasks.create({ title: "Review", select: true })).toBeNull();
    expect(await deskTasks.rename("a", "Renamed")).toBe(false);
    expect(await deskTasks.complete("a", true)).toBe(false);
    expect(await deskTasks.waiting("a", true)).toBe(false);
    expect(await deskTasks.remove("a")).toBe(false);
    expect(await deskTasks.putAwayDone()).toBe(false);
    deskTasks.seen("a");
    deskTasks.follow(null);
    expect(deskTasks.scope).toBeNull();
    expect(deskTasks.rows).toBe(rows);
    const other = new DeskTasks();
    other.follow(scope);
    other.stop();
    expect(other.scope).toBeNull();
    expect(vi.getTimerCount()).toBe(0);
  } finally {
    deskTasks.stop();
    vi.useRealTimers();
  }
});
