import { beforeEach, expect, test, vi } from "vitest";
import type { AccountReplyV1 } from "$shared/ipc/bindings";

const host = vi.hoisted(() => ({
  get: vi.fn(),
  cancel: vi.fn(),
  listener: null as null | (() => void),
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ accountGet: host.get, accountCancelCode: host.cancel });
});
vi.mock("$shared/ipc/native-events", () => ({
  events: {
    accountChanged: {
      listen: (listener: typeof host.listener) => {
        host.listener = listener;
        return Promise.resolve(() => {
          host.listener = null;
        });
      },
    },
  },
}));

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((done) => {
    resolve = done;
  });
  return { promise, resolve };
}

beforeEach(() => {
  vi.resetModules();
  host.get.mockReset();
  host.cancel.mockReset();
  host.listener = null;
});

test("a read that started before the code was cancelled cannot restore it", async () => {
  const { accountFixture } = await import("$shared/testing/account");
  const accountSession = await import("../account.svelte");
  const reply = (pending: string | null): AccountReplyV1 => ({
    account: accountFixture({ signed_in: true, email: "ada@example.com", pending_email: pending }),
    fault: null,
    retry_after: null,
  });

  host.get.mockResolvedValueOnce(reply("ada@example.com"));
  await accountSession.retain();
  expect(accountSession.account()?.pending_email).toBe("ada@example.com");

  // A read started by the code being sent is still on its way...
  const earlier = deferred<AccountReplyV1>();
  host.get.mockReturnValueOnce(earlier.promise);
  host.listener?.();
  await vi.waitFor(() => expect(host.get).toHaveBeenCalledTimes(2));

  // ...when the person leaves the code step for another address.
  host.cancel.mockResolvedValueOnce(reply(null));
  await accountSession.cancelCode();
  expect(accountSession.account()?.pending_email).toBeNull();

  // The older read settles last, with what it saw before the cancel.
  earlier.resolve(reply("ada@example.com"));
  await new Promise((done) => setTimeout(done, 10));
  expect(accountSession.account()?.pending_email).toBeNull();
  accountSession.release();
});
