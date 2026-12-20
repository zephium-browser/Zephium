import { beforeEach, expect, it, vi } from "vitest";
const host = vi.hoisted(() => ({
  page: null as string | null,
  open: vi.fn(),
  close: vi.fn(),
  extent: vi.fn(),
  stop: vi.fn(),
  listener: null as ((event: { payload: string }) => void) | null,
  listen: vi.fn(),
}));
vi.mock("$domain/surface", () => ({
  surface: { currentPage: () => host.page, open: host.open, close: host.close },
}));
vi.mock("../sidebar-mode.svelte", () => ({ setPanelExtent: host.extent }));
vi.mock("$shared/ipc/native-events", () => ({ events: { uiCommand: { listen: host.listen } } }));
beforeEach(() => {
  vi.resetModules();
  vi.resetAllMocks();
  host.page = null;
  host.listener = null;
  host.open.mockResolvedValue("deferred");
  host.listen.mockImplementation((listener: typeof host.listener) => {
    host.listener = listener;
    return Promise.resolve(host.stop);
  });
});
it("opens at once and widens the column in the same step", async () => {
  const tools = await import("../tools.svelte");
  const first = tools.init();
  expect(tools.init()).toBe(first);
  await first;
  tools.open("notes");
  expect(tools.activeTool()).toBe("notes");
  expect(host.extent).toHaveBeenCalledWith(336);
  tools.close();
  expect(tools.activeTool()).toBeNull();
  expect(host.extent).toHaveBeenLastCalledWith(0);
  tools.dispose();
  expect(host.stop).toHaveBeenCalledOnce();
});
it("the assistant takes a wider panel than a list, and gives it back on switching", async () => {
  const tools = await import("../tools.svelte");
  await tools.init();
  tools.open("ai");
  expect(host.extent).toHaveBeenLastCalledWith(372);
  tools.open("notes");
  expect(host.extent).toHaveBeenLastCalledWith(336);
  tools.dispose();
});
it("explicit close invalidates a queued tool before browser return settles", async () => {
  const tools = await import("../tools.svelte");
  await tools.init();
  host.page = "settings";
  tools.open("notes");
  tools.close();
  host.page = null;
  host.listener?.({ payload: "browser.return" });
  expect(tools.activeTool()).toBeNull();
  tools.dispose();
});
it.each(["failed", "rejected"])(
  "a %s return cannot open a panel on the next visit",
  async (outcome) => {
    const tools = await import("../tools.svelte");
    await tools.init();
    host.page = "settings";
    host.open.mockResolvedValueOnce(outcome);
    tools.open("bookmarks");
    await Promise.resolve();
    host.page = null;
    host.listener?.({ payload: "browser.return" });
    expect(tools.activeTool()).toBeNull();
    expect(host.extent).not.toHaveBeenCalled();
    tools.dispose();
  },
);

it("a confirmed return opens the panel even when the surface listener runs second", async () => {
  const tools = await import("../tools.svelte");
  await tools.init();
  host.page = "history";
  host.open.mockResolvedValueOnce("deferred");
  tools.open("notes");
  await Promise.resolve();
  expect(tools.activeTool()).toBeNull();
  host.listener?.({ payload: "browser.return" });
  expect(tools.activeTool()).toBe("notes");
  expect(host.open).toHaveBeenCalledExactlyOnceWith(null);
  expect(host.extent).toHaveBeenCalledExactlyOnceWith(336);
  tools.dispose();
});

it("an older refusal cannot cancel a retry of the same panel", async () => {
  const tools = await import("../tools.svelte");
  await tools.init();
  host.page = "downloads";
  let reject!: () => void;
  host.open.mockImplementationOnce(
    () => new Promise((resolve) => (reject = () => resolve("rejected"))),
  );
  tools.open("history");
  tools.open("history");
  reject();
  await Promise.resolve();
  host.page = null;
  host.listener?.({ payload: "browser.return" });
  expect(tools.activeTool()).toBe("history");
  tools.dispose();
});

it("choosing a different panel while Browse is coming back supersedes the first choice", async () => {
  const tools = await import("../tools.svelte");
  await tools.init();
  host.page = "settings";
  tools.open("history");
  host.page = null;
  tools.open("downloads");
  host.listener?.({ payload: "browser.return" });
  expect(tools.activeTool()).toBe("downloads");
  expect(host.extent).toHaveBeenCalledOnce();
  tools.dispose();
});

it.each(["work", "extensions", "source"])("a trip to %s cancels a pending panel", async (page) => {
  const tools = await import("../tools.svelte");
  await tools.init();
  host.page = "settings";
  tools.open("notes");
  host.page = page;
  host.listener?.({ payload: `browser.${page}` });
  host.page = null;
  host.listener?.({ payload: "browser.return" });
  expect(tools.activeTool()).toBeNull();
  tools.dispose();
});

it("a native failure discards the queued panel until the user asks again", async () => {
  const tools = await import("../tools.svelte");
  await tools.init();
  host.page = "settings";
  tools.open("history");
  host.listener?.({ payload: "browser.return-failed" });
  host.page = null;
  host.listener?.({ payload: "browser.return" });
  expect(tools.activeTool()).toBeNull();
  tools.open("history");
  expect(tools.activeTool()).toBe("history");
  tools.dispose();
});

it("releases a subscription that resolves after disposal", async () => {
  let finish!: (stop: () => void) => void;
  host.listen.mockImplementation(
    () =>
      new Promise((resolve) => {
        finish = resolve;
      }),
  );
  const tools = await import("../tools.svelte");
  const pending = tools.init();
  tools.dispose();
  finish(host.stop);
  await pending;
  expect(host.stop).toHaveBeenCalledOnce();
});

it("Ctrl+J opens the full Downloads page in either chrome shape and closes it again", async () => {
  const tools = await import("../tools.svelte");
  await tools.init();
  tools.open("notes");
  host.listener?.({ payload: "tool.downloads" });
  expect(host.open).toHaveBeenCalledExactlyOnceWith("downloads");
  expect(tools.activeTool()).toBeNull();
  expect(host.extent).toHaveBeenLastCalledWith(0);
  host.page = "downloads";
  host.listener?.({ payload: "tool.downloads" });
  expect(host.close).toHaveBeenCalledOnce();
  expect(host.open).toHaveBeenCalledOnce();
  tools.dispose();
});
