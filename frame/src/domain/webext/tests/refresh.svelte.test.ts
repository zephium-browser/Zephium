import { beforeEach, expect, test, vi } from "vitest";
import type { WebExtensionStoreClicked, WebExtensionView } from "$shared/ipc/bindings";

const native = vi.hoisted(() => ({
  list: vi.fn(),
  accessListen: vi.fn(),
  storeListen: vi.fn(),
}));

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ webExtensionList: native.list });
});

vi.mock("$shared/ipc/native-events", () => ({
  events: {
    webExtensionAccessRequested: { listen: native.accessListen },
    webExtensionStoreClicked: { listen: native.storeListen },
  },
}));

function extension(id: string): WebExtensionView {
  return {
    profile_id: "profile",
    install_id: `install-${id}`,
    id,
    name: id,
    version: "1.0",
    description: "",
    enabled: true,
    icon: null,
    state: "running",
    error: null,
    warnings: [],
    limitations: [],
    access: "all",
    sites: [],
    site_scoped: false,
    has_options: false,
    held_update: null,
    sideloaded: false,
    pinned: false,
  };
}

type Listed = { status: "ok"; data: WebExtensionView[] };

beforeEach(() => {
  vi.resetModules();
  vi.resetAllMocks();
});

test.each([{ install_id: "different" }, { profile_id: "other" }])(
  "an unclaimed removal request expires on a registry change to %o",
  async (change) => {
    const webext = await import("../webext.svelte");
    native.list.mockResolvedValue({ status: "ok", data: [extension("reader")] });
    await webext.refresh();
    native.storeListen.mockImplementationOnce(
      async (listener: (event: { payload: WebExtensionStoreClicked }) => void) => {
        listener({ payload: { tab_id: "tab", extension_id: "reader" } });
        return () => {};
      },
    );
    const unlisten = await webext.listenForStoreClicks();
    webext.requestRemoval("reader");
    expect(webext.isRemovalAsked("reader")).toBe(true);
    expect(webext.isRemovalRequested("reader")).toBe(true);
    await webext.refresh();
    expect(webext.isRemovalAsked("reader")).toBe(true);
    expect(webext.isRemovalRequested("reader")).toBe(true);

    native.list.mockResolvedValue({ status: "ok", data: [{ ...extension("reader"), ...change }] });
    await webext.refresh();
    expect(webext.isRemovalAsked("reader")).toBe(false);
    expect(webext.isRemovalRequested("reader")).toBe(false);
    native.list.mockResolvedValue({ status: "ok", data: [extension("reader")] });
    await webext.refresh();
    expect(webext.isRemovalAsked("reader")).toBe(false);
    expect(webext.isRemovalRequested("reader")).toBe(false);
    unlisten();
  },
);

test("a slower older list read cannot replace a newer one", async () => {
  const webext = await import("../webext.svelte");
  let settleOlder!: (value: Listed) => void;
  let settleNewer!: (value: Listed) => void;
  native.list.mockReturnValueOnce(new Promise((resolve) => (settleOlder = resolve)));
  native.list.mockReturnValueOnce(new Promise((resolve) => (settleNewer = resolve)));

  const older = webext.refresh();
  const newer = webext.refresh();
  settleNewer({ status: "ok", data: [extension("newer")] });
  await newer;
  expect(webext.list().map((entry) => entry.id)).toEqual(["newer"]);

  settleOlder({ status: "ok", data: [extension("older")] });
  await older;
  expect(webext.list().map((entry) => entry.id)).toEqual(["newer"]);
});
