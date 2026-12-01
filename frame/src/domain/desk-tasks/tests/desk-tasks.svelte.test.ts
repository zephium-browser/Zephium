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

test("an area refusal leaves the new user task in the Tasks tool and does not focus it", async () => {
  const resources = await import("$domain/resources");
  const { environmentSession, stage } = await import("$domain/work-environment");
  const scope = { profile: "p", space: "s", desk: "refusal" };
  const env = environmentSession(scope.profile, scope.space, scope.desk)!;
  env.snapshot = {
    version: 1,
    id: scope.desk,
    space: scope.space,
    profile: scope.profile,
    revision: "1",
    lifecycle: "active",
    title: "",
    elements: [],
    areas: [],
    view: { revision: "1", x: 0, y: 0, zoom_milli: 1000, placements: [] },
  };
  const task = vi
    .spyOn(resources.taskSession("p", "desk"), "create")
    .mockResolvedValue("saved-task");
  const edit = vi.spyOn(env, "edit").mockResolvedValue(false);
  const store = new DeskTasks();
  try {
    store.follow(scope);
    expect(await store.create({ title: "Review" })).toBeNull();
    expect(task).toHaveBeenCalledWith({ title: "Review", origin: "user" });
    expect(edit.mock.calls).toEqual([
      [{ kind: "create_area", title: "Review", task: "saved-task" }, "1"],
    ]);
    expect(stage.focus).toBeNull();
  } finally {
    store.stop();
    env.snapshot = null;
  }
});

test("refuses empty titles and full desks before creating a resource", async () => {
  const { taskSession } = await import("$domain/resources");
  const { environmentSession } = await import("$domain/work-environment");
  const scope = { profile: "p", space: "s", desk: "capacity" };
  const env = environmentSession(scope.profile, scope.space, scope.desk)!;
  const source: NonNullable<typeof env.snapshot> = {
    version: 1,
    id: scope.desk,
    space: scope.space,
    profile: scope.profile,
    title: "Desk",
    lifecycle: "active",
    revision: "1",
    areas: [],
    elements: [],
    view: { revision: "1", x: 0, y: 0, zoom_milli: 1000, placements: [] },
  };
  env.snapshot = source;
  const create = vi.spyOn(taskSession("p", "desk"), "create");
  const store = new DeskTasks();
  try {
    store.follow(scope);
    for (const title of ["  ", "name\u0000", "🖊".repeat(200)])
      expect(await store.create({ title })).toBeNull();
    env.snapshot = {
      ...source,
      areas: Array.from({ length: 64 }, (_, i) => ({ id: String(i), title: "Area" })),
    };
    expect(await store.create({ title: "Review" })).toBeNull();
    expect(create).not.toHaveBeenCalled();
  } finally {
    store.stop();
    env.snapshot = null;
  }
});

test("a late resource creation cannot attach or focus a task in the next desk", async () => {
  const { taskSession } = await import("$domain/resources");
  const { environmentSession, stage } = await import("$domain/work-environment");
  const scope = { profile: "p", space: "s", desk: "leaving" };
  const env = environmentSession(scope.profile, scope.space, scope.desk)!;
  env.snapshot = {
    version: 1,
    id: scope.desk,
    profile: scope.profile,
    space: scope.space,
    revision: "1",
    lifecycle: "active",
    title: "",
    areas: [],
    elements: [],
    view: { revision: "1", x: 0, y: 0, zoom_milli: 1000, placements: [] },
  };
  let settle!: (id: string) => void;
  const pending = new Promise<string>((resolve) => {
    settle = resolve;
  });
  vi.spyOn(taskSession("p", "desk"), "create").mockImplementation(() => pending);
  const edit = vi.spyOn(env, "edit");
  const store = new DeskTasks();
  try {
    store.follow(scope);
    const created = store.create({ title: "Review" });
    store.follow({ ...scope, desk: "next" });
    settle("task");
    expect(await created).toBeNull();
    expect(edit).not.toHaveBeenCalled();
    expect(stage.focus).toBeNull();
    store.follow({ ...scope, desk: " " });
    expect(store.scope).toBeNull();
  } finally {
    store.stop();
    env.snapshot = null;
  }
});
