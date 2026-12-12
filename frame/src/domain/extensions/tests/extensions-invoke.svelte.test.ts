import { beforeEach, expect, test, vi } from "vitest";
import type { ExtensionActionsView } from "$shared/ipc/bindings";

const native = vi.hoisted(() => ({
  actions: vi.fn(),
  failed: vi.fn(),
  shortcut: vi.fn(),
  invoke: vi.fn(),
}));

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ extensionActionInvoke: native.invoke });
});
vi.mock("$shared/ipc/native-events", () => ({
  events: {
    extensionActionsChanged: { listen: native.actions },
    extensionActionFailed: { listen: native.failed },
    extensionActionShortcut: { listen: native.shortcut },
  },
}));

const revision = (value: number) => value.toString(16).padStart(32, "0");

function actions(value: number): ExtensionActionsView {
  return {
    projection_revision: revision(value),
    profile_id: "profile",
    tab_id: "tab",
    actions: [
      {
        runtime: { install_id: "install-a", generation: "0000000000000001" },
        revision: "0000000000000002",
        label: "Bitwarden",
        badge: "",
        icon_rgba_base64: null,
        enabled: true,
        presents_popup: false,
        unread_badge: false,
      },
    ],
  };
}

const anchor = { left: 0, top: 0, width: 0, height: 0 } as DOMRect;
let receiveActions: (event: { payload: ExtensionActionsView }) => void;

beforeEach(() => {
  vi.resetModules();
  vi.clearAllMocks();
  native.actions.mockImplementation(
    (listener: (event: { payload: ExtensionActionsView }) => void) => {
      receiveActions = listener;
      return Promise.resolve(() => {});
    },
  );
  native.failed.mockImplementation(() => Promise.resolve(() => {}));
  native.shortcut.mockImplementation(() => Promise.resolve(() => {}));
});

test("a rejected action settlement after dispose leaves no notice", async () => {
  vi.useFakeTimers();
  try {
    const extensions = await import("../extensions.svelte");
    await extensions.init();
    receiveActions({ payload: actions(1) });
    let settle!: (admission: { operation_id: string | null; accepted: boolean }) => void;
    native.invoke.mockImplementation(() => new Promise((resolve) => (settle = resolve)));

    const invocation = extensions.invoke("profile", "tab", actions(1).actions[0]!, anchor);
    extensions.dispose();
    settle({ operation_id: null, accepted: false });
    await invocation;

    expect(extensions.failureReason("profile", "tab")).toBeNull();
  } finally {
    vi.useRealTimers();
  }
});

test("a thrown admission after dispose leaves no notice", async () => {
  vi.useFakeTimers();
  try {
    const extensions = await import("../extensions.svelte");
    await extensions.init();
    receiveActions({ payload: actions(1) });
    let fail!: (error: Error) => void;
    native.invoke.mockImplementation(() => new Promise((_, reject) => (fail = reject)));

    const invocation = extensions.invoke("profile", "tab", actions(1).actions[0]!, anchor);
    extensions.dispose();
    fail(new Error("ipc closed"));
    await invocation;

    expect(extensions.failureReason("profile", "tab")).toBeNull();
  } finally {
    vi.useRealTimers();
  }
});

test("a rejected action still reports while its section lives", async () => {
  vi.useFakeTimers();
  try {
    const extensions = await import("../extensions.svelte");
    await extensions.init();
    receiveActions({ payload: actions(1) });
    native.invoke.mockResolvedValue({ operation_id: null, accepted: false });

    await extensions.invoke("profile", "tab", actions(1).actions[0]!, anchor);
    expect(extensions.failureReason("profile", "tab")).toBe("invalid_request");

    vi.advanceTimersByTime(5_000);
    expect(extensions.failureReason("profile", "tab")).toBeNull();
  } finally {
    vi.useRealTimers();
  }
});
