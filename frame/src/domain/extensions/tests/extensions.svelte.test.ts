import { beforeEach, expect, test, vi } from "vitest";
import type { ExtensionActionFailedView, ExtensionActionsView } from "$shared/ipc/bindings";

const native = vi.hoisted(() => ({
  actions: vi.fn(),
  failed: vi.fn(),
  shortcut: vi.fn(),
}));

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings();
});
vi.mock("$shared/ipc/native-events", () => ({
  events: {
    extensionActionsChanged: { listen: native.actions },
    extensionActionFailed: { listen: native.failed },
    extensionActionShortcut: { listen: native.shortcut },
  },
}));

type ActionsEvent = { payload: ExtensionActionsView };
type FailedEvent = { payload: ExtensionActionFailedView };

const revision = (value: number) => value.toString(16).padStart(32, "0");

function actions(value: number, tab = "tab"): ExtensionActionsView {
  return {
    projection_revision: revision(value),
    profile_id: "profile",
    tab_id: tab,
    actions: [],
  };
}

function failed(value: number): ExtensionActionFailedView {
  return {
    projection_revision: revision(value),
    profile_id: "profile",
    tab_id: "tab",
    reason: "action_disabled",
  };
}

let receiveActions: (event: ActionsEvent) => void;
let receiveFailure: (event: FailedEvent) => void;

beforeEach(() => {
  vi.resetModules();
  vi.clearAllMocks();
  native.actions.mockImplementation((listener: (event: ActionsEvent) => void) => {
    receiveActions = listener;
    return Promise.resolve(() => {});
  });
  native.failed.mockImplementation((listener: (event: FailedEvent) => void) => {
    receiveFailure = listener;
    return Promise.resolve(() => {});
  });
  native.shortcut.mockImplementation(() => Promise.resolve(() => {}));
});

test("an action failure keeps its notice when the toolbar refreshes", async () => {
  vi.useFakeTimers();
  try {
    const extensions = await import("../extensions.svelte");
    await extensions.init();
    receiveActions({ payload: actions(1) });
    receiveFailure({ payload: failed(2) });
    expect(extensions.failureReason("profile", "tab")).toBe("action_disabled");

    // A rejected action refreshes the toolbar right after it reports why.
    receiveActions({ payload: actions(3) });
    expect(extensions.failureReason("profile", "tab")).toBe("action_disabled");

    // The notice still ends on its own five-second lifetime.
    vi.advanceTimersByTime(5_000);
    expect(extensions.failureReason("profile", "tab")).toBeNull();
  } finally {
    vi.useRealTimers();
  }
});

test("a failure notice leaves with the tab the toolbar now describes", async () => {
  const extensions = await import("../extensions.svelte");
  await extensions.init();
  receiveActions({ payload: actions(1) });
  receiveFailure({ payload: failed(2) });
  receiveActions({ payload: actions(3, "other") });

  // Back on the failed tab the old notice is gone, not resurrected.
  expect(extensions.failureReason("profile", "tab")).toBeNull();
});
