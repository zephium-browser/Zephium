import { beforeEach, expect, it, vi } from "vitest";
const host = vi.hoisted(() => ({
  page: null as string | null,
  open: vi.fn(),
  stop: vi.fn(),
  listener: null as ((event: { payload: string }) => void) | null,
  listen: vi.fn(),
}));
vi.mock("$domain/surface", () => ({ surface: { currentPage: () => host.page, open: host.open } }));
vi.mock("$shared/ipc/native-events", () => ({ events: { uiCommand: { listen: host.listen } } }));
beforeEach(() => {
  vi.resetModules();
  vi.resetAllMocks();
  host.page = null;
  host.listener = null;
  host.listen.mockImplementation((listener: typeof host.listener) => {
    host.listener = listener;
    return Promise.resolve(host.stop);
  });
});
it("opens at once, swaps in place and closes, never asking the column to widen", async () => {
  const tools = await import("../tools.svelte");
  const first = tools.init();
  expect(tools.init()).toBe(first);
  await first;
  tools.open("notes");
  expect(tools.activeTool()).toBe("notes");
  tools.open("history");
  expect(tools.activeTool()).toBe("history");
  tools.close();
  expect(tools.activeTool()).toBeNull();
  tools.dispose();
  expect(host.stop).toHaveBeenCalledOnce();
});
it("gives each tool the width it reads best at", async () => {
  const tools = await import("../tools.svelte");
  expect(tools.panelWidth("history")).toBe(360);
  expect(tools.panelWidth("account")).toBe(360);
  expect(tools.panelWidth("notes")).toBe(380);
  expect(tools.panelWidth("inbox")).toBe(400);
  expect(tools.panelWidth("tasks")).toBe(400);
});
it("a tool's own shortcut closes it, another's swaps it, and pages close it", async () => {
  const tools = await import("../tools.svelte");
  await tools.init();
  host.listener?.({ payload: "tool.history" });
  expect(tools.activeTool()).toBe("history");
  host.listener?.({ payload: "tool.downloads" });
  expect(tools.activeTool()).toBe("downloads");
  host.listener?.({ payload: "tool.downloads" });
  expect(tools.activeTool()).toBeNull();
  host.listener?.({ payload: "tool.time" });
  host.listener?.({ payload: "browser.settings" });
  expect(tools.activeTool()).toBeNull();
  // Not a tool's shortcut, whatever it is called.
  host.listener?.({ payload: "tool.account" });
  expect(tools.activeTool()).toBeNull();
  tools.dispose();
});
it("Show All History opens History expanded, and an expand for a flat tool does nothing", async () => {
  const tools = await import("../tools.svelte");
  await tools.init();
  host.listener?.({ payload: "tool.history.expand" });
  expect(tools.activeTool()).toBe("history");
  expect(tools.isExpanded()).toBe(true);
  host.listener?.({ payload: "tool.bookmarks.expand" });
  expect(tools.activeTool()).toBe("history");
  host.listener?.({ payload: "tool.account.expand" });
  expect(tools.activeTool()).toBe("history");
  tools.dispose();
});
it("only Time, Tasks and History grow into a sheet, and the sheet resets when the panel closes", async () => {
  const tools = await import("../tools.svelte");
  await tools.init();
  tools.open("bookmarks");
  tools.expand();
  expect(tools.isExpanded()).toBe(false);
  tools.open("history");
  tools.expand();
  expect(tools.isExpanded()).toBe(true);
  tools.open("time");
  tools.expand();
  expect(tools.isExpanded()).toBe(true);
  tools.fold();
  expect(tools.isExpanded()).toBe(false);
  tools.open("time", { expanded: true });
  expect(tools.isExpanded()).toBe(true);
  tools.close();
  expect(tools.isExpanded()).toBe(false);
  tools.open("time");
  expect(tools.isExpanded()).toBe(false);
  tools.dispose();
});
it("remembers what opened the first tool and hands it back once", async () => {
  const tools = await import("../tools.svelte");
  await tools.init();
  const opener = { id: "disc" } as unknown as HTMLElement;
  const other = { id: "row" } as unknown as HTMLElement;
  tools.open("history", { opener });
  tools.open("downloads", { opener: other });
  tools.close();
  expect(tools.takeOpener()).toBe(opener);
  expect(tools.takeOpener()).toBeNull();
  tools.dispose();
});
it("explicit close invalidates a queued tool before browser return settles", async () => {
  const tools = await import("../tools.svelte");
  await tools.init();
  host.page = "settings";
  tools.open("notes");
  expect(host.open).toHaveBeenCalledWith(null);
  tools.close();
  host.page = null;
  host.listener?.({ payload: "browser.return" });
  expect(tools.activeTool()).toBeNull();
  tools.dispose();
});
it("a tool asked for from a page opens once the browser is back", async () => {
  const tools = await import("../tools.svelte");
  await tools.init();
  host.page = "settings";
  tools.open("account");
  expect(tools.activeTool()).toBeNull();
  host.page = null;
  host.listener?.({ payload: "browser.return" });
  expect(tools.activeTool()).toBe("account");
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
