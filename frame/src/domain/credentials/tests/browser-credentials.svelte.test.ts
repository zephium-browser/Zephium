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

it("keeps the newest capability when two requests overlap in one activation", async () => {
  const credentials = await import("../browser-credentials.svelte");
  native.capability.mockResolvedValueOnce(view(true));
  await credentials.activate();

  native.request.mockResolvedValueOnce(false);
  let older!: (value: BrowserCredentialCapabilityView) => void;
  native.capability.mockReturnValueOnce(new Promise((resolve) => (older = resolve)));
  const first = credentials.requestPasskeyAuthorization();
  await vi.waitFor(() => expect(native.capability).toHaveBeenCalledTimes(2));

  native.request.mockResolvedValueOnce(false);
  let newer!: (value: BrowserCredentialCapabilityView) => void;
  native.capability.mockReturnValueOnce(new Promise((resolve) => (newer = resolve)));
  const second = credentials.requestPasskeyAuthorization();
  await vi.waitFor(() => expect(native.capability).toHaveBeenCalledTimes(3));

  newer(view(false));
  await second;
  expect(credentials.current()?.can_request_passkey_authorization).toBe(false);

  older(view(true));
  await first;
  expect(credentials.current()?.can_request_passkey_authorization).toBe(false);
});

it("keeps an event that arrives while the first read is in flight", async () => {
  const credentials = await import("../browser-credentials.svelte");
  let first!: (value: BrowserCredentialCapabilityView) => void;
  native.capability.mockReturnValueOnce(new Promise((resolve) => (first = resolve)));
  const activating = credentials.activate();
  await vi.waitFor(() => expect(native.capability).toHaveBeenCalledTimes(1));

  native.listener?.({ payload: view(true) });
  expect(credentials.current()?.can_request_passkey_authorization).toBe(true);

  first(view(false));
  await activating;
  expect(credentials.current()?.can_request_passkey_authorization).toBe(true);
});
