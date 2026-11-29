import { expect, test, vi } from "vitest";

const native = vi.hoisted(() => ({
  tabSetDesk: vi.fn(async (_tab: string, _desk: string | null) => ({
    accepted: true,
    operation_id: null as string | null,
  })),
}));
vi.mock("$shared/ipc/bindings", () => ({ commands: { tabSetDesk: native.tabSetDesk } }));

const { moveToDesk } = await import("../lib/desk-moves");

test("a move is admitted through native and a refusal is not a move", async () => {
  expect(await moveToDesk("tab-a", null)).toBe(true);
  expect(native.tabSetDesk).toHaveBeenCalledWith("tab-a", null);

  native.tabSetDesk.mockResolvedValueOnce({ accepted: false, operation_id: null });
  expect(await moveToDesk("tab-a", "desk-b")).toBe(false);
});
