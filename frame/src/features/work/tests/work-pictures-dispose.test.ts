import { beforeEach, describe, expect, it, vi } from "vitest";

const admit = vi.fn();
vi.mock("$shared/ipc/bindings", () => ({ commands: { mediaAdmitRemote: admit } }));
vi.mock("../lib/subjects", () => ({
  subjectsOf: () => [{ name: "one" }, { name: "two" }],
  subjectImageCandidates: (_run: unknown, subject: { name: string }) => [
    `https://cdn.example.com/${subject.name}.jpg`,
  ],
}));
vi.mock("../lib/link-media", () => ({ pickCandidates: () => [], youtubeThumbnail: () => null }));

const { PictureQueue } = await import("../lib/workspace/pictures.svelte");

describe("PictureQueue disposal", () => {
  beforeEach(() => {
    admit.mockReset();
    vi.useFakeTimers();
  });

  it("does not retry a refused picture after it is disposed mid-admission", async () => {
    const snapshot = {
      id: "env",
      elements: [
        {
          id: "s1",
          reference: { kind: "subject", objective: "o", execution: "x", artifact: "a", index: 0 },
        },
        {
          id: "s2",
          reference: { kind: "subject", objective: "o", execution: "x", artifact: "a", index: 1 },
        },
      ],
      relations: [] as { from: string; to: string; kind: string }[],
    };
    let answer: (value: unknown) => void = () => {};
    // The canvas goes away while this admission is still on its way.
    admit.mockImplementationOnce(() => new Promise((done) => (answer = done)));
    const queue = new PictureQueue({
      session: () => ({ profile: "p", snapshot }) as never,
      media: () => new Map(),
      objectives: () =>
        new Map([
          ["o", { executions: [{ id: "x", artifacts: [{ id: "a", data: {} }] }] }],
        ]) as never,
    });
    const running = queue.run();
    await vi.advanceTimersByTimeAsync(0);
    expect(admit).toHaveBeenCalledTimes(1);
    queue.dispose();
    answer({ status: "ok", data: { kind: "refused", error: "blocked" } });
    await running;
    // The refusal would ask for the picture again after a pause; a disposed
    // queue has nobody to show it to.
    await vi.advanceTimersByTimeAsync(30_000);
    expect(admit).toHaveBeenCalledTimes(1);
    vi.useRealTimers();
  });
});
