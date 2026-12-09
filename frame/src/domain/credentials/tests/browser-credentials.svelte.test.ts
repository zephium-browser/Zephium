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

it("does not bring a capability back after the group was left", async () => {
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

it("keeps the newest capability when an older read settles late", async () => {
  const credentials = await import("../browser-credentials.svelte");
  native.capability.mockResolvedValueOnce(view(true));
  await credentials.activate();

  native.request.mockResolvedValueOnce(false);
  let older!: (value: BrowserCredentialCapabilityView) => void;
  native.capability.mockReturnValueOnce(new Promise((resolve) => (older = resolve)));
  const reading = credentials.requestPasskeyAuthorization();
  await vi.waitFor(() => expect(native.capability).toHaveBeenCalledTimes(2));

  credentials.deactivate();
  native.capability.mockResolvedValueOnce(view(false));
  await credentials.activate();
  expect(credentials.current()?.can_request_passkey_authorization).toBe(false);

  older(view(true));
  await reading;
  expect(credentials.current()?.can_request_passkey_authorization).toBe(false);
});
