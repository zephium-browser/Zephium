import { beforeEach, expect, test, vi } from "vitest";
import type { WebExtensionStoreClicked } from "$shared/ipc/bindings";
import { extensionFixture as extension } from "$shared/testing/fixtures";

const native = vi.hoisted(() => ({
  list: vi.fn(),
  storeListen: vi.fn(),
}));

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ webExtensionList: native.list });
});

vi.mock("$shared/ipc/native-events", () => ({
  events: {
    webExtensionStoreClicked: { listen: native.storeListen },
  },
}));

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
