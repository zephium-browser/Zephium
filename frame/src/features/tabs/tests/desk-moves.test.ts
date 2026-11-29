import { afterEach, expect, test, vi } from "vitest";

const native = vi.hoisted(() => ({ commands: {} as Record<string, unknown> }));
vi.mock("$shared/ipc/bindings", () => native);

const { moveToDesk } = await import("../lib/desk-moves");

afterEach(() => {
  for (const key of Object.keys(native.commands)) delete native.commands[key];
});

test("a page stays where it is while native has no way to move it", async () => {
  expect(await moveToDesk("tab-a", "desk-a")).toBe(false);
});

test("a move is admitted through native and a refusal is not a move", async () => {
  const tabSetDesk = vi.fn(async () => ({ accepted: true, operation_id: null }));
  native.commands.tabSetDesk = tabSetDesk;
  expect(await moveToDesk("tab-a", null)).toBe(true);
  expect(tabSetDesk).toHaveBeenCalledWith("tab-a", null);

  tabSetDesk.mockResolvedValueOnce({ accepted: false, operation_id: null });
  expect(await moveToDesk("tab-a", "desk-b")).toBe(false);
});
