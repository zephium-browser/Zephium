import { expect, test, vi } from "vitest";
import type { WorkDecisionChoiceV1, WorkDecisionPreferenceV1 } from "$shared/ipc/bindings";

const native = vi.hoisted(() => ({
  read: vi.fn(),
  set: vi.fn(),
  key: vi.fn(),
  clear: vi.fn(),
  changed: null as null | ((event: { payload: { profile: string } }) => void),
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    workDecisionPreference: native.read,
    workSetDecisionPreference: native.set,
    workSetDecisionKey: native.key,
    workClearDecisionKey: native.clear,
  });
});
vi.mock("$shared/ipc/native-events", () => ({
  events: {
    workDecisionPreferenceChanged: {
      listen: async (handler: (event: { payload: { profile: string } }) => void) => {
        native.changed = handler;
        return () => {
          if (native.changed === handler) native.changed = null;
        };
      },
    },
  },
}));

const PROFILE = "00000000000000000000000001";
const preference = (choice: WorkDecisionChoiceV1, key = true): WorkDecisionPreferenceV1 => ({
  version: 1,
  profile: PROFILE,
  choice,
  effective: choice,
  typesafe_key_present: key,
  error: null,
});
function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((done) => {
    resolve = done;
  });
  return { promise, resolve };
}
async function session() {
  const { WorkDecisionSession } = await import("../decision.svelte");
  const owner = new WorkDecisionSession(PROFILE);
  await owner.start();
  return owner;
}

test("a choice seen during a pending write is read again, not dropped", async () => {
  let stored = preference("recommended");
  native.read.mockImplementation(async () => stored);
  const reply = deferred<WorkDecisionPreferenceV1>();
  native.set.mockImplementation(() => reply.promise);
  const owner = await session();
  const choosing = owner.choose("standard");
  // Another host changes the stored choice while this write is still out.
  stored = preference("off");
  native.changed!({ payload: { profile: PROFILE } });
  // The reply carries the snapshot taken when the write applied, before that change.
  reply.resolve(preference("standard"));
  await choosing;
  await vi.waitFor(() => expect(owner.preference?.choice).toBe("off"));
  owner.dispose();
});

test("a key presence seen during a pending credential write is read again, not dropped", async () => {
  let stored = preference("recommended", false);
  native.read.mockImplementation(async () => stored);
  const reply = deferred<WorkDecisionPreferenceV1>();
  native.key.mockImplementation(() => reply.promise);
  const owner = await session();
  const saving = owner.setKey("fixed-nonsecret-fixture");
  // Another host adds the key while this write is still out.
  stored = preference("recommended", true);
  native.changed!({ payload: { profile: PROFILE } });
  reply.resolve(preference("recommended", false));
  await expect(saving).resolves.toBe(true);
  await vi.waitFor(() => expect(owner.preference?.typesafe_key_present).toBe(true));
  owner.dispose();
});

test.each(["rejected", "wrong profile"] as const)(
  "a queued read survives a %s key write and preserves its failure",
  async (kind) => {
    let stored = preference("recommended");
    native.read.mockImplementation(async () => stored);
    const reply = deferred<WorkDecisionPreferenceV1>();
    native.clear.mockImplementation(async () => {
      const result = await reply.promise;
      if (kind === "rejected") throw new Error("refused");
      return result;
    });
    const owner = await session();
    const clearing = owner.clearKey();
    stored = preference("off", false);
    native.changed!({ payload: { profile: PROFILE } });
    reply.resolve({ ...preference("standard"), profile: "00000000000000000000000002" });
    await expect(clearing).resolves.toBe(false);
    await vi.waitFor(() => expect(owner.preference).toEqual(stored));
    expect(owner.keyFailure).toBe(kind === "rejected" ? "unconfirmed" : "unavailable");
    owner.dispose();
  },
);
