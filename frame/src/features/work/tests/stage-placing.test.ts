import { expect, test, vi } from "vitest";
import type { WorkEnvironmentSession } from "$domain/work-environment";
import type { WorkEnvironmentEdit, WorkEnvironmentSnapshot } from "$shared/ipc/bindings";
import { CanvasPlacing } from "../lib/workspace/placing.svelte";

function placement(accepted = true) {
  const snapshot: WorkEnvironmentSnapshot = {
    version: 1,
    profile: "p",
    space: "s",
    id: "desk",
    title: "Desk",
    revision: "1",
    lifecycle: "active",
    areas: [
      { id: "a", title: "A" },
      { id: "b", title: "B" },
    ],
    elements: [],
    view: { revision: "1", x: 0, y: 0, zoom_milli: 1000, placements: [] },
  };
  const edit = vi.fn(async (operation: WorkEnvironmentEdit) => {
    if (!accepted || operation.kind !== "add") return false;
    snapshot.elements.push({
      id: "link",
      area: operation.area ?? null,
      reference: operation.reference,
    });
    return true;
  });
  const checkpoint = vi.fn();
  const owner = { snapshot, edit, checkpoint, flushView: async () => true };
  let area = "a";
  const placing = new CanvasPlacing({
    session: () => owner as unknown as WorkEnvironmentSession,
    busy: () => false,
    area: async () => area,
    currentArea: () => area,
    spot: () => ({ x: 400, y: 300 }),
    at: () => null,
  });
  return {
    placing,
    edit,
    checkpoint,
    focus: (next: string) => {
      area = next;
    },
  };
}

test("placing a link is idempotent in its task and cannot claim an element owned by another task", async () => {
  const { placing, edit, checkpoint, focus } = placement();
  expect(await placing.addLink("https://example.com")).toBe(true);
  expect(edit).toHaveBeenCalledExactlyOnceWith({
    kind: "add",
    area: "a",
    reference: { kind: "link", url: "https://example.com/", title: "example.com" },
  });
  expect(checkpoint.mock.calls[0]?.[0].placements).toMatchObject([
    { element: "link", revision: 4 },
  ]);
  expect(await placing.addLink("https://example.com")).toBe(true);
  focus("b");
  expect(await placing.addLink("https://example.com")).toBe(false);
  expect(edit).toHaveBeenCalledTimes(1);
});

test("malformed URLs and refused edits never schedule a placement", async () => {
  const { placing, edit, checkpoint } = placement(false);
  for (const url of [
    "",
    "javascript:alert(1)",
    "file:///tmp/example",
    "two words",
    "a".repeat(8193),
  ])
    expect(await placing.addLink(url)).toBe(false);
  expect(edit).not.toHaveBeenCalled();
  expect(await placing.addLink("https://example.com")).toBe(false);
  expect(checkpoint).not.toHaveBeenCalled();
});
