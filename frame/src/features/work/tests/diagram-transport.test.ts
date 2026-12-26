import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { diagramShape } from "../lib/diagram";

const shape = diagramShape({
  kind: "diagram",
  layers: [],
  nodes: [{ id: "node", name: "Node", kind: "service" }],
  edges: [],
});

class LayoutWorker extends EventTarget {
  postMessage = vi.fn<(request: { id: number; cmd: string }) => void>();
  terminate = vi.fn();

  answer(index: number, error?: string) {
    const { id } = this.postMessage.mock.calls[index]![0];
    this.dispatchEvent(new MessageEvent("message", { data: { id, error } }));
  }
}

let thread: LayoutWorker;
beforeEach(() => {
  vi.resetModules();
  thread = new LayoutWorker();
  vi.stubGlobal("Worker", function Worker() {
    return thread;
  });
});
afterEach(() => {
  vi.unstubAllGlobals();
  vi.useRealTimers();
});

test.each(["error", "messageerror", "postMessage", "registration"])(
  "a worker failure (%s) releases both layouts to the in-page engine",
  async (failure) => {
    const { engineLayout } = await import("../lib/diagram-worker");
    const first = engineLayout(shape);
    if (failure === "postMessage")
      thread.postMessage.mockImplementationOnce(() => {
        throw new Error("worker unavailable");
      });
    const results = Promise.allSettled([first, engineLayout(shape, "down")]);
    if (failure === "registration") thread.answer(0, "could not register");
    else if (failure !== "postMessage") thread.dispatchEvent(new Event(failure));

    await vi.waitFor(() => expect(thread.terminate).toHaveBeenCalledOnce());
    expect(await results).toMatchObject([
      { status: "fulfilled", value: { way: "right", settled: true } },
      { status: "fulfilled", value: { way: "down", settled: true } },
    ]);
  },
);

test("rejecting one graph leaves the worker available until it goes idle", async () => {
  const { engineLayout } = await import("../lib/diagram-worker");
  vi.useFakeTimers();
  const result = engineLayout(shape);
  thread.answer(0);
  thread.answer(1, "invalid graph");
  await expect(result).rejects.toThrow("invalid graph");
  expect(thread.terminate).not.toHaveBeenCalled();
  vi.advanceTimersByTime(15_000);
  expect(thread.terminate).toHaveBeenCalledOnce();
});
