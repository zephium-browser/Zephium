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
const actionRevision = (value: number) => value.toString(16).padStart(16, "0");
const anchor = { left: 0, top: 0, width: 0, height: 0 } as DOMRect;

function actions(value: number): ExtensionActionsView {
  return {
    projection_revision: revision(value),
    profile_id: "profile",
    tab_id: "tab",
    actions: [
      {
        runtime: { install_id: "install-a", generation: "0000000000000001" },
        revision: actionRevision(2),
        label: "A",
        badge: "",
        icon_rgba_base64: null,
        enabled: true,
        presents_popup: false,
        unread_badge: false,
      },
    ],
  };
}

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

test("an action's marker is released when its own admission settles", async () => {
  const extensions = await import("../extensions.svelte");
  await extensions.init();
  receiveActions({ payload: actions(1) });
  native.invoke.mockResolvedValueOnce({ operation_id: "1", accepted: true });

  await extensions.invoke("profile", "tab", actions(1).actions[0]!, anchor);

  expect(extensions.isInvoking("install-a")).toBe(false);
});

test("a settlement from a replaced section keeps the new section's marker", async () => {
  const extensions = await import("../extensions.svelte");
  await extensions.init();
  receiveActions({ payload: actions(1) });

  let settle: (admission: { operation_id: string | null; accepted: boolean }) => void;
  native.invoke.mockImplementationOnce(() => new Promise((resolve) => (settle = resolve)));
  const invocation = extensions.invoke("profile", "tab", actions(1).actions[0]!, anchor);
  expect(extensions.isInvoking("install-a")).toBe(true);

  // The section is torn down and mounted again while the admission is out;
  // the new section starts its own invocation of the same action.
  extensions.dispose();
  await extensions.init();
  receiveActions({ payload: actions(3) });
  native.invoke.mockImplementationOnce(() => new Promise(() => {}));
  void extensions.invoke("profile", "tab", actions(3).actions[0]!, anchor);
  expect(extensions.isInvoking("install-a")).toBe(true);

  // The old admission settles: it must release only the marker it set.
  settle!({ operation_id: null, accepted: true });
  await invocation;
  expect(extensions.isInvoking("install-a")).toBe(true);
});
