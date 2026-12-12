import { describe, expect, it, vi } from "vitest";

const admitFolder = vi.fn();
const pickFolder = vi.fn();
const revealPath = vi.fn();
vi.mock("$shared/ipc/bindings", () => ({
  commands: {
    workAdmitFolder: admitFolder,
    workPickFolder: pickFolder,
    workRevealPath: revealPath,
  },
}));

const { CanvasPlacing } = await import("../lib/workspace/placing.svelte");

function setup() {
  const snapshot = {
    id: "env",
    elements: [] as { id: string; reference: unknown }[],
    relations: [],
    view: { placements: [] as unknown[] },
  };
  const edits: unknown[] = [];
  const session = {
    profile: "p",
    snapshot,
    loading: false,
    captureWork: () => {
      const id = snapshot.id;
      return () => snapshot.id === id;
    },
    flushView: async () => true,
    edit: async (change: { kind: string; reference: unknown }) => {
      edits.push(change);
      if (change.kind === "add")
        snapshot.elements.push({
          id: `e${snapshot.elements.length + 1}`,
          reference: change.reference,
        });
      return true;
    },
    checkpoint: () => {},
  };
  const placing = new CanvasPlacing({
    session: () => session as never,
    busy: () => false,
    spot: () => ({ x: 100, y: 100 }),
    at: () => null,
  });
  return { edits, placing };
}

describe("CanvasPlacing", () => {
  it("reads a host and port as an address, not as a scheme", async () => {
    for (const raw of ["example.com:8080", "localhost:3000"]) {
      const { edits, placing } = setup();
      expect(await placing.addLink(raw)).toBe(true);
      expect(edits).toEqual([
        {
          kind: "add",
          reference: { kind: "link", url: `https://${raw}/`, title: raw },
          area: null,
        },
      ]);
    }
  });

  it("still refuses a scheme that is not http", async () => {
    const { edits, placing } = setup();
    expect(await placing.addLink("mailto:someone@example.com")).toBe(false);
    expect(await placing.addLink("tel:1234")).toBe(false);
    expect(edits).toEqual([]);
  });
});
