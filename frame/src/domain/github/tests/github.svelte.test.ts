import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { GithubCallV1 } from "$shared/ipc/bindings";
import type { eventHub } from "$shared/testing/event-hub";

const host = vi.hoisted(() => ({
  github: null as null | ((profile: string, call: GithubCallV1) => Promise<unknown>),
  hub: null as null | ReturnType<typeof eventHub<"systemChanged">>,
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ githubCall: (profile, call) => host.github!(profile, call) as never });
});
vi.mock("$shared/ipc/native-events", async () => {
  const { eventHub } = await import("$shared/testing/event-hub");
  host.hub = eventHub("systemChanged");
  return { events: host.hub.events };
});

const { GithubSession } = await import("..");

const profile = "01J9ZQ3V6Q4M8Y2K7T5R1N0B3P";
const DEVICE = {
  kind: "device",
  user_code: "ABCD-1234",
  verification_uri: "https://github.com/login/device",
  flow: "flow-1",
  expires_in: 900,
};

let calls: GithubCallV1[];
let polls: unknown[];
let connected: boolean;
beforeEach(() => {
  vi.useFakeTimers();
  calls = [];
  polls = [];
  connected = false;
  host.github = async (_owner, call) => {
    calls.push(call);
    if (call.kind === "status")
      return connected
        ? { kind: "status", state: "connected", login: "ada", paused_reason: null }
        : { kind: "status", state: "disconnected", login: null, paused_reason: null };
    if (call.kind === "connect_device") return DEVICE;
    if (call.kind === "poll_device") {
      const next = polls.shift() ?? { kind: "error", error: { kind: "pending" } };
      if ((next as { kind: string }).kind === "connected") connected = true;
      return next;
    }
    return { kind: "error", error: { kind: "unavailable" } };
  };
});
afterEach(() => vi.useRealTimers());

test("a device sign-in is polled at GitHub's pace until it connects", async () => {
  const session = new GithubSession(profile);
  await session.start();
  expect(session.status?.state).toBe("disconnected");
  polls.push({ kind: "error", error: { kind: "pending" } }, null, {
    kind: "connected",
    login: "ada",
  });
  const done = session.connect();
  await vi.advanceTimersByTimeAsync(0);
  expect(session.device).toMatchObject({ code: "ABCD-1234" });
  await vi.advanceTimersByTimeAsync(4999);
  expect(calls.filter((call) => call.kind === "poll_device")).toHaveLength(0);
  await vi.advanceTimersByTimeAsync(15_001);
  expect(await done).toEqual({ ok: true });
  expect(session.device).toBeNull();
  expect(session.status).toEqual({ state: "connected", login: "ada", paused: null });
  session.dispose();
});

test("a declined or expired sign-in stops, and a foreign verification page is refused", async () => {
  const session = new GithubSession(profile);
  await session.start();
  polls.push({ kind: "error", error: { kind: "declined" } });
  const declined = session.connect();
  await vi.advanceTimersByTimeAsync(5000);
  expect(await declined).toEqual({ ok: false, error: { kind: "declined" } });
  expect(session.error).toEqual({ kind: "declined" });

  host.github = async (_owner, call) =>
    call.kind === "connect_device"
      ? { ...DEVICE, expires_in: 6 }
      : { kind: "error", error: { kind: "pending" } };
  const expired = session.connect();
  await vi.advanceTimersByTimeAsync(11_000);
  expect(await expired).toEqual({ ok: false, error: { kind: "expired" } });

  host.github = async () => ({ ...DEVICE, verification_uri: "https://evil.example/login/device" });
  expect(await session.connect()).toEqual({ ok: false, error: { kind: "unavailable" } });
  expect(session.device).toBeNull();
  session.dispose();
});

test("cancelling a sign-in stops asking about it", async () => {
  const session = new GithubSession(profile);
  await session.start();
  const done = session.connect();
  await vi.advanceTimersByTimeAsync(0);
  session.cancel();
  await vi.advanceTimersByTimeAsync(30_000);
  expect(await done).toEqual({ ok: false, error: { kind: "expired" } });
  expect(calls.filter((call) => call.kind === "poll_device")).toHaveLength(0);
  session.dispose();
});

test("a status that is not one is refused, and GitHub changes are heard", async () => {
  host.github = async () => ({ kind: "status", state: "maybe", login: null, paused_reason: null });
  const session = new GithubSession(profile);
  await session.start();
  expect(session.status).toBeNull();
  expect(session.error).toEqual({ kind: "unavailable" });
  host.github = async () => ({
    kind: "status",
    state: "paused",
    login: "ada",
    paused_reason: "signed_out",
  });
  host.hub!.emit("systemChanged", { profile, topics: ["github"] });
  await vi.advanceTimersByTimeAsync(0);
  expect(session.status).toEqual({ state: "paused", login: "ada", paused: "signed_out" });
  session.dispose();
});
