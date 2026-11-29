import { afterEach, expect, it, vi } from "vitest";
import { flushSync } from "svelte";
import { preferences } from "$domain/preferences";
import * as intro from "../lib/intro.svelte";
import * as notices from "../lib/notices.svelte";

const native = vi.hoisted(() => ({
  read: vi.fn(),
  write: vi.fn(),
  open: vi.fn(),
  listeners: new Set<(event: { payload: string }) => void>(),
}));

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    settingGet: native.read,
    settingSet: native.write,
    searchShortcutDefaults: async () => [],
    aboutInfo: async () => ({ version: "1.0.1", os: "macOS", arch: "arm64" }),
    updateHighlights: async () => null,
    tabsOpen: native.open,
  });
});

vi.mock("$shared/ipc/native-events", () => ({
  events: {
    uiCommand: {
      listen: async (listener: (event: { payload: string }) => void) => {
        native.listeners.add(listener);
        return () => native.listeners.delete(listener);
      },
    },
  },
}));

const emit = (payload: string) => {
  for (const listen of native.listeners) listen({ payload });
  flushSync();
};
const applied = { accepted: true, operation_id: null };

async function start(stored = "pending") {
  native.read.mockImplementation(async (key: string) =>
    key === "notice.desk-intro" ? stored : key === "notice.seen-version" ? "1.0.0" : null,
  );
  native.write.mockResolvedValue(applied);
  native.open.mockResolvedValue(applied);
  await Promise.all([notices.init(), preferences.init()]);
}

afterEach(() => {
  notices.dispose();
  preferences.dispose();
  vi.resetAllMocks();
});

it("records the pending intro on first visible frame once and acknowledges the release", async () => {
  await start();
  expect(intro.due()).toBe(true);
  intro.visible();
  intro.visible();
  expect(intro.due()).toBe(false);
  expect(intro.active()).toBe(true);
  expect(native.write.mock.calls).toEqual([
    ["notice.desk-intro", "done"],
    ["notice.seen-version", "1.0.1"],
  ]);
  intro.fieldSubmitted();
  expect(intro.active()).toBe(false);
  expect(native.write).toHaveBeenCalledTimes(2);
});

it("lets another window's acknowledgment outrank an unfinished startup read", async () => {
  let reply!: (stored: string) => void;
  native.read.mockImplementation(() => new Promise((resolve) => (reply = resolve)));
  const ack = vi.fn();
  const init = intro.init(ack);
  await vi.waitFor(() => expect(native.read).toHaveBeenCalledWith("notice.desk-intro"));
  emit("preference.notice.desk-intro=done");
  reply("pending");
  await init;
  expect(intro.due()).toBe(false);
  expect(ack).not.toHaveBeenCalled();
});

it("replays and ends from the field without writing the intro setting", async () => {
  await start("done");
  intro.replay();
  expect(intro.active()).toBe(true);
  intro.visible();
  intro.next();
  intro.fieldSubmitted();
  expect(intro.active()).toBe(false);
  expect(intro.moment()).toBe(0);
  expect(native.write).not.toHaveBeenCalled();
});

it("waits for the new-tab projection and keeps the third moment on refusal", async () => {
  await start("done");
  intro.replay();
  intro.next();
  intro.next();
  intro.choose("classic");
  native.write.mockResolvedValueOnce({ accepted: false, operation_id: null });
  await intro.finish();
  expect(intro.moment()).toBe(2);
  expect(intro.error()).toBe(true);
  const finish = intro.finish();
  await Promise.resolve();
  expect(intro.active()).toBe(true);
  expect(intro.saving()).toBe(true);
  emit("preference.home.mode=classic");
  await finish;
  expect(native.write.mock.calls).toEqual([
    ["home.mode", "classic"],
    ["home.mode", "classic"],
  ]);
  expect(intro.active()).toBe(false);
});

it("keeps a refused Try the desk offer and opens only after the projection agrees", async () => {
  await start();
  emit("preference.home.mode=classic");
  native.write.mockResolvedValueOnce({ accepted: false, operation_id: null });
  await intro.open(true);
  expect(intro.offerFailed()).toBe(true);
  expect(intro.due()).toBe(true);
  expect(native.open).not.toHaveBeenCalled();
  const opening = intro.open(true);
  await Promise.resolve();
  expect(native.open).not.toHaveBeenCalled();
  emit("preference.home.mode=home");
  await opening;
  expect(native.open).toHaveBeenCalledOnce();
  expect(intro.offerFailed()).toBe(false);
});
