import { beforeEach, expect, test, vi } from "vitest";
import type { AccountReplyV1 } from "$shared/ipc/bindings";

const host = vi.hoisted(() => ({
  get: vi.fn(),
  refresh: vi.fn(),
  listener: null as null | (() => void),
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ accountGet: host.get, accountRefresh: host.refresh });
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
  host.refresh.mockReset();
  host.listener = null;
});

test("a refresh is not undone by a read that started before it", async () => {
  const { accountFixture } = await import("$shared/testing/account");
  const accountSession = await import("../account.svelte");
  const reply = (name: string): AccountReplyV1 => ({
    account: accountFixture({ signed_in: true, name }),
    fault: null,
    retry_after: null,
  });

  // The first read is still on its way when Account asks the server itself.
  const earlier = deferred<AccountReplyV1>();
  host.get.mockReturnValueOnce(earlier.promise);
  const retaining = accountSession.retain();
  await vi.waitFor(() => expect(host.get).toHaveBeenCalledOnce());

  host.refresh.mockResolvedValueOnce(reply("Ada"));
  await accountSession.refresh();
  expect(accountSession.account()?.name).toBe("Ada");

  // The older read settles last with what it saw before the refresh.
  earlier.resolve(reply("Older"));
  await retaining;
  expect(accountSession.account()?.name).toBe("Ada");
  accountSession.release();
});
