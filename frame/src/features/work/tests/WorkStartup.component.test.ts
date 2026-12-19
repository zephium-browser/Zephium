import "$styles/global.css";
import { afterEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page } from "vitest/browser";
import { WorkEnvironmentSession } from "$domain/work-environment";
import type { WorkResponseV1 } from "$shared/ipc/bindings";
import WorkEnvironmentWorkspace from "../components/WorkEnvironmentWorkspace.svelte";

const native = vi.hoisted(() => ({ call: vi.fn() }));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockComposerBindings } = await import("./composer-fixtures");
  return mockComposerBindings({ workCall: native.call });
});

const profile = "00000000000000000000000001";
const space = "00000000000000000000000002";
const id = "00000000000000000000000003";

function response(reply: WorkResponseV1["reply"]): WorkResponseV1 {
  return { version: 1, profile, reply };
}
const listed = response({
  kind: "environment",
  reply: { kind: "page", works: [], selected: id, next: null },
});
const opened = response({
  kind: "environment",
  reply: {
    kind: "snapshot",
    snapshot: {
      version: 1,
      profile,
      space,
      id,
      title: "My notes",
      lifecycle: "active",
      revision: "1",
      elements: [],
      areas: [],
      view: { revision: "1", x: 0, y: 0, zoom_milli: 1000, placements: [] },
    },
  },
});

function pendingList() {
  let finish!: (value: WorkResponseV1) => void;
  const wait = new Promise<WorkResponseV1>((resolve) => (finish = resolve));
  return { wait, finish };
}

afterEach(() => {
  native.call.mockReset();
  vi.useRealTimers();
});

test("Refresh Work can recover with no selection and does not create a second Work", async () => {
  const list = pendingList();
  native.call
    .mockResolvedValueOnce(response({ kind: "error", error: "unavailable" }))
    .mockReturnValueOnce(list.wait)
    .mockResolvedValueOnce(opened);
  const session = new WorkEnvironmentSession(profile, space);
  await page.viewport(1200, 800);
  // Focus the frame before Work subscribes so the click only triggers the retry.
  window.focus();
  await session.start("New work");
  const screen = await render(WorkEnvironmentWorkspace, {
    session,
    tabs: [],
    spaceName: "Personal",
    aiEnabled: false,
    onopen: vi.fn(),
    onnewtab: vi.fn(),
  });
  const canvas = screen.container.querySelector<HTMLElement>(".environment")!;
  canvas.style.cssText = "width:1100px;height:720px";
  try {
    const refresh = screen.getByRole("button", { name: "Refresh Work" });
    await refresh.click();
    await expect.poll(() => native.call.mock.calls.length).toBe(2);
    await expect.element(refresh).toBeDisabled();
    list.finish(listed);
    await expect.poll(() => session.snapshot?.id).toBe(id);
    expect(native.call.mock.calls.map(([, call]) => call.request.kind)).toEqual([
      "list",
      "list",
      "open",
    ]);
    await expect.element(refresh).not.toBeInTheDocument();
    expect(session.failure).toBeNull();
  } finally {
    list.finish(listed);
    await screen.unmount();
    session.dispose();
  }
});

test("a focus event during the first list cannot leave an empty canvas", async () => {
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
  const list = pendingList();
  native.call
    .mockReturnValueOnce(list.wait)
    .mockImplementation(async (_profile, call) => (call.request.kind === "list" ? listed : opened));
  const session = new WorkEnvironmentSession(profile, space);
  try {
    const starting = session.start("New work");
    await vi.advanceTimersByTimeAsync(0);
    expect(native.call).toHaveBeenCalledOnce();
    window.dispatchEvent(new Event("focus"));
    await vi.advanceTimersByTimeAsync(100);
    list.finish(listed);
    await starting;
    await vi.advanceTimersByTimeAsync(100);
    expect(session.snapshot?.id).toBe(id);
    expect(session.loading).toBe(false);
    expect(native.call.mock.calls.map(([, call]) => call.request.kind)).toEqual([
      "list",
      "open",
      "list",
      "read",
    ]);
  } finally {
    list.finish(listed);
    session.dispose();
  }
});
