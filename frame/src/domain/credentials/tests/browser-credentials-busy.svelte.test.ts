import type { BrowserCredentialCapabilityView } from "$shared/ipc/bindings";
import { beforeEach, expect, it, vi } from "vitest";

const native = vi.hoisted(() => ({
  capability: vi.fn(),
  request: vi.fn(),
  stop: vi.fn(),
  listener: null as null | ((event: { payload: BrowserCredentialCapabilityView }) => void),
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
      listen: (listener: typeof native.listener) => {
        native.listener = listener;
        return Promise.resolve(native.stop);
      },
    },
  },
}));

beforeEach(() => {
  vi.resetModules();
  vi.resetAllMocks();
  native.listener = null;
});

const view = (canRequest: boolean): BrowserCredentialCapabilityView => ({
  system_password_autofill: true,
  passkey_authorization: "not_determined",
  can_request_passkey_authorization: canRequest,
});

it("keeps a newer request busy when an older refusal settles", async () => {
  const credentials = await import("../browser-credentials.svelte");
  native.capability.mockResolvedValue(view(true));
  await credentials.activate();

  let refuseOlder!: (accepted: boolean) => void;
  native.request.mockReturnValueOnce(new Promise((resolve) => (refuseOlder = resolve)));
  const older = credentials.requestPasskeyAuthorization();
  await vi.waitFor(() => expect(native.request).toHaveBeenCalledTimes(1));

  credentials.deactivate();
  await credentials.activate();

  let acceptNewer!: (accepted: boolean) => void;
  native.request.mockReturnValueOnce(new Promise((resolve) => (acceptNewer = resolve)));
  const newer = credentials.requestPasskeyAuthorization();
  await vi.waitFor(() => expect(native.request).toHaveBeenCalledTimes(2));
  expect(credentials.busy()).toBe(true);

  refuseOlder(false);
  await older;
  expect(credentials.busy()).toBe(true);

  acceptNewer(true);
  await newer;
});

it("keeps a newer request busy when an older request rejects", async () => {
  const credentials = await import("../browser-credentials.svelte");
  native.capability.mockResolvedValue(view(true));
  await credentials.activate();

  let rejectOlder!: (error: Error) => void;
  native.request.mockReturnValueOnce(new Promise((_, reject) => (rejectOlder = reject)));
  const older = credentials.requestPasskeyAuthorization();
  await vi.waitFor(() => expect(native.request).toHaveBeenCalledTimes(1));

  credentials.deactivate();
  await credentials.activate();

  let acceptNewer!: (accepted: boolean) => void;
  native.request.mockReturnValueOnce(new Promise((resolve) => (acceptNewer = resolve)));
  const newer = credentials.requestPasskeyAuthorization();
  await vi.waitFor(() => expect(native.request).toHaveBeenCalledTimes(2));
  expect(credentials.busy()).toBe(true);

  rejectOlder(new Error("prompt dismissed"));
  await older;
  expect(credentials.busy()).toBe(true);

  acceptNewer(true);
  await newer;
});

it("does not restore a capability after the group was left", async () => {
  const credentials = await import("../browser-credentials.svelte");
  native.capability.mockResolvedValueOnce(view(true));
  await credentials.activate();

  native.request.mockResolvedValueOnce(false);
  let answer!: (value: BrowserCredentialCapabilityView) => void;
  native.capability.mockReturnValueOnce(new Promise((resolve) => (answer = resolve)));
  const reading = credentials.requestPasskeyAuthorization();
  await vi.waitFor(() => expect(native.capability).toHaveBeenCalledTimes(2));

  credentials.deactivate();
  expect(credentials.current()).toBeNull();
  answer(view(false));
  await reading;
  expect(credentials.current()).toBeNull();
});
