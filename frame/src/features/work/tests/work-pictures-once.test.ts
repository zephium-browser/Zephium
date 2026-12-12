import { beforeEach, describe, expect, it, vi } from "vitest";

const admit = vi.fn();
vi.mock("$shared/ipc/bindings", () => ({ commands: { mediaAdmitRemote: admit } }));
vi.mock("../lib/subjects", () => ({
  subjectsOf: () => [{ name: "one" }, { name: "two" }],
  subjectImageCandidates: () => ["https://cdn.example.com/a.jpg"],
}));
vi.mock("../lib/link-media", () => ({ pickCandidates: () => [], youtubeThumbnail: () => null }));

const { PictureQueue } = await import("../lib/workspace/pictures.svelte");

function subject(id: string, index: number) {
  return {
    id,
    reference: { kind: "subject", objective: "o", execution: "x", artifact: "a", index },
  };
}

function setup() {
  const snapshot = {
    id: "env",
    elements: [subject("s1", 0), subject("s2", 1)],
    relations: [] as { from: string; to: string; kind: string }[],
  };
  const edit = vi.fn(async (change: { from: string; to: string }) => {
    snapshot.relations.push({ from: change.from, to: change.to, kind: "uses" });
    return true;
  });
  const queue = new PictureQueue({
    session: () => ({ profile: "p", snapshot, edit }) as never,
    media: () => new Map(),
    objectives: () =>
      new Map([["o", { executions: [{ id: "x", artifacts: [{ id: "a", data: {} }] }] }]]) as never,
  });
  return { snapshot, edit, queue };
}

describe("PictureQueue shared pictures", () => {
  beforeEach(() => admit.mockReset());

  it("asks once for a picture two elements share, then relates the other to it", async () => {
    const { snapshot, edit, queue } = setup();
    // The backend admitted the picture, but the environment projection that
    // carries its media element has not reached the frame yet.
    admit.mockResolvedValue({ status: "ok", data: { kind: "admitted", element: "m1" } });
    await queue.run();
    expect(admit).toHaveBeenCalledTimes(1);

    // The projection arrives: the media element stands, related to the first.
    snapshot.elements.push({ id: "m1", reference: { kind: "resource", resource: "r" } } as never);
    snapshot.relations.push({ from: "s1", to: "m1", kind: "uses" });
    await queue.run();
    expect(admit).toHaveBeenCalledTimes(1);
    expect(edit).toHaveBeenCalledWith({
      kind: "relate",
      from: "s2",
      to: "m1",
      relation: "uses",
    });
  });
});
