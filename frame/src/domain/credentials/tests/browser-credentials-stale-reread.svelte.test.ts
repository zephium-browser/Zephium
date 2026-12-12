import type { BrowserCredentialCapabilityView } from "$shared/ipc/bindings";
import { beforeEach, expect, it, vi } from "vitest";

const native = vi.hoisted(() => ({
  capability: vi.fn(),
  request: vi.fn(),
  stop: vi.fn(),
}));

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    browserCredentialCapability: native.capability,
    browserPasskeyAuthorizationRequest: native.request,
  });
});
vi.mock("$shared/ipc/native-events", () => ({
  events: {
    browserCredentialCapabilityChanged: {
      listen: () => Promise.resolve(native.stop),
    },
  },
}));

beforeEach(() => {
  vi.resetModules();
  vi.resetAllMocks();
});

const view = (canRequest: boolean): BrowserCredentialCapabilityView => ({
  system_password_autofill: true,
  passkey_authorization: "not_determined",
  can_request_passkey_authorization: canRequest,
});

it("does not let an older refusal overwrite a newer capability in one activation", async () => {
  const credentials = await import("../browser-credentials.svelte");
  native.capability.mockResolvedValue(view(true));
  await credentials.activate();

  // Older request: the native prompt is refused, and its capability re-read
  // is deferred so a newer request can settle first.
  let refuseOlder!: (accepted: boolean) => void;
  let rereadOlder!: (capability: BrowserCredentialCapabilityView) => void;
  native.request.mockReturnValueOnce(new Promise((resolve) => (refuseOlder = resolve)));
  const older = credentials.requestPasskeyAuthorization();
  await vi.waitFor(() => expect(native.request).toHaveBeenCalledTimes(1));

  // The refusal clears busy while its re-read is still pending, so a second
  // request starts in the same activation.
  native.capability.mockReturnValueOnce(new Promise((resolve) => (rereadOlder = resolve)));
  refuseOlder(false);
  await vi.waitFor(() => expect(native.capability).toHaveBeenCalledTimes(2));
  expect(credentials.busy()).toBe(false);

  let refuseNewer!: (accepted: boolean) => void;
  native.request.mockReturnValueOnce(new Promise((resolve) => (refuseNewer = resolve)));
  const newer = credentials.requestPasskeyAuthorization();
  await vi.waitFor(() => expect(native.request).toHaveBeenCalledTimes(2));

  // The newer refusal's re-read resolves first and reports the newer truth.
  native.capability.mockResolvedValueOnce(view(false));
  refuseNewer(false);
  await newer;
  expect(credentials.current()?.can_request_passkey_authorization).toBe(false);

  // The stale older re-read resolves last and must not win.
  rereadOlder(view(true));
  await older;

  expect(credentials.current()?.can_request_passkey_authorization).toBe(false);
});
