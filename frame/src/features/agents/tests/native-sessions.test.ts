import { afterEach, expect, test, vi } from "vitest";
import { nativeTransport } from "../components/native-sessions";

const native = vi.hoisted(() => ({ sessions: vi.fn(), needs: vi.fn() }));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ agentsSessions: native.sessions, agentsNeeds: native.needs });
});
afterEach(() => vi.unstubAllGlobals());

test("a live session list wins over the initial snapshot and disposal drops pending needs", async () => {
  vi.stubGlobal("window", new EventTarget());
  let settle!: (v: unknown) => void;
  let settleNeeds!: (v: unknown) => void;
  native.sessions.mockImplementation(
    () =>
      new Promise((resolve) => {
        settle = resolve;
      }),
  );
  native.needs.mockImplementation(
    () =>
      new Promise((resolve) => {
        settleNeeds = resolve;
      }),
  );
  const receive = { sessions: vi.fn(), needs: vi.fn(), tiles: vi.fn() };
  const stop = nativeTransport.subscribe({ profile: "profile", space: "desk" }, receive);
  const changed = (space: string) =>
    window.dispatchEvent(
      new CustomEvent("zephium:agent-sessions-changed", { detail: { space, sessions: [] } }),
    );
  changed("elsewhere");
  changed("desk");
  settle({ status: "ok", data: [] });
  await Promise.resolve();
  await Promise.resolve();
  expect(receive.sessions).toHaveBeenCalledExactlyOnceWith({ space: "desk", sessions: [] });
  stop();
  changed("desk");
  settleNeeds({ status: "ok", data: [] });
  await Promise.resolve();
  await Promise.resolve();
  expect(receive.sessions).toHaveBeenCalledTimes(1);
  expect(receive.needs).not.toHaveBeenCalled();
});
