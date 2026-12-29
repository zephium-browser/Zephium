import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { AssistSession } from "../lib/assist-session.svelte";
import { CONVERSATION, SPACE, TAB, person, status } from "./fixtures";
import type { PageAssistPickResponseV1, PageStylesV1 } from "$shared/ipc/bindings";
import { PROFILE } from "$shared/testing/work-models";

const native = vi.hoisted(() => ({
  status: vi.fn(),
  environment: vi.fn(),
  pick: vi.fn(),
  styles: vi.fn(),
  toggle: vi.fn(),
  remove: vi.fn(),
  cancel: vi.fn(async () => true),
  detach: vi.fn(async () => true),
  ask: vi.fn(),
  history: vi.fn(),
  open: vi.fn(),
  new: vi.fn(),
  delete: vi.fn(async () => true),
}));
vi.mock("$domain/work-environment", () => ({
  environmentSession: native.environment,
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    pageAssistStatus: native.status,
    pageAssistPick: native.pick,
    pageStyles: native.styles,
    pageStyleToggle: native.toggle,
    pageStyleRemove: native.remove,
    pageAssistPickCancel: native.cancel,
    pageAssistDetach: native.detach,
    pageAssistClose: async () => true,
    pageAssistAsk: native.ask,
    pageAssistHistory: native.history,
    pageAssistOpen: native.open,
    pageAssistNew: native.new,
    pageAssistDelete: native.delete,
  });
});

let session: AssistSession;
async function follow(space: string) {
  session.follow(space, TAB);
  await expect.poll(() => session.status?.space).toBe(space);
}

beforeEach(async () => {
  vi.resetAllMocks();
  native.status.mockImplementation(async (space: string) =>
    status([], { space, conversation: { id: space + "-chat", title: null, messages: [], seq: 0 } }),
  );
  session = new AssistSession(PROFILE);
  await session.start();
  await follow(SPACE);
});
afterEach(() => session.dispose());

test.each(["return to the same Space", "change chat", "close the panel"])(
  "a pending Work selection stops when you %s",
  async (change) => {
    const original = session.conversation;
    const pending = session.selectWork("w1");
    if (change === "return to the same Space") {
      session.follow("next", TAB);
      session.follow(SPACE, TAB);
      session.conversation = original;
    } else if (change === "change chat") {
      session.conversation = { ...session.conversation, id: "c2" };
    } else {
      session.dispose();
    }
    expect(await pending).toBe(false);
    expect(native.environment).not.toHaveBeenCalled();
    expect(session.notice).toBeNull();
  },
);

test("Work stays closed when no environment can show the requested item", async () => {
  native.environment.mockReturnValueOnce(null);
  expect(await session.selectWork("w1")).toBe(false);
  expect(native.environment).toHaveBeenCalledWith(PROFILE, SPACE);
  expect(session.notice).toEqual({ reason: "unavailable" });
});

function pause<T>() {
  let resume!: (value: T) => void;
  const reply = new Promise<T>((resolve) => (resume = resolve));
  return { reply, resume };
}

test.each(["cancel", "space", "chat", "tab", "navigation"] as const)(
  "a previous element pick cannot finish its replacement (%s)",
  async (change) => {
    const first = pause<PageAssistPickResponseV1>();
    const second = pause<PageAssistPickResponseV1>();
    native.pick.mockReturnValueOnce(first.reply).mockReturnValueOnce(second.reply);
    const old = session.pick(null);
    if (change === "cancel") session.cancelPick();
    else if (change === "navigation") session.forget(() => "https://example.test/next");
    else if (change === "tab") {
      session.follow(SPACE, "another-tab");
      const returned = follow(SPACE);
      const early = session.pick(null);
      expect(native.pick).toHaveBeenCalledOnce();
      await Promise.all([early, returned]);
    } else if (change === "space") {
      await follow("next");
      await follow(SPACE);
    } else {
      native.status.mockResolvedValueOnce(status());
      session.refresh();
      await expect.poll(() => session.conversation.id).toBe(CONVERSATION);
    }
    const current = session.pick(null);
    expect(native.pick).toHaveBeenCalledTimes(2);
    const item = { tab: TAB, label: "Section", host: "news.ycombinator.com" };
    first.resume(
      change === "space"
        ? { pick: null, fault: { reason: "unavailable" } }
        : { pick: { ...item, pick: "11" }, fault: null },
    );
    await old;
    expect(session.picking).toBe(TAB);
    expect(session.notice).toBeNull();
    expect(session.picks).toEqual([]);
    expect(native.cancel).toHaveBeenCalledExactlyOnceWith(TAB);
    if (change === "space") expect(native.detach).not.toHaveBeenCalled();
    else expect(native.detach).toHaveBeenCalledExactlyOnceWith(TAB, "11");
    second.resume({ pick: { ...item, pick: "12" }, fault: null });
    await current;
    expect(session.picking).toBeNull();
    expect(session.picks.map((entry) => entry.pick)).toEqual(["12"]);
  },
);

function allowPicks() {
  let index = 0;
  native.pick.mockImplementation(async (_space: string, tab: string) => ({
    pick: { tab, pick: String(++index), label: "Section", host: "example.test" },
    fault: null,
  }));
}

test("another pick cannot evict an element that is still shown for the same tab", async () => {
  allowPicks();
  for (let i = 0; i < 4; i++) await session.pick(null);
  expect(native.pick).toHaveBeenCalledTimes(3);
  expect(session.picks.map((entry) => entry.pick)).toEqual(["1", "2", "3"]);
  session.detach(session.picks[1]!);
  await session.pick(null);
  expect(session.picks.map((entry) => entry.pick)).toEqual(["1", "3", "4"]);
});

test("a pending pick has a place in the message even if the selection is toggled", async () => {
  native.status.mockResolvedValueOnce(
    status([], { selection: "Words", conversation: session.conversation }),
  );
  session.refresh();
  await expect.poll(() => session.status?.selection).toBe("Words");
  const pending = pause<PageAssistPickResponseV1>();
  allowPicks();
  await session.pick(null);
  native.pick.mockReturnValueOnce(pending.reply);
  const picking = session.pick(null);
  for (const id of ["a", "b", "c", "d"]) session.attachTab(id);
  expect(session.others).toEqual(["a", "b", "c"]);
  session.selectionOn = true;
  expect(session.selectionOn).toBe(false);
  pending.resume({
    pick: { tab: TAB, pick: "2", host: "example.test", label: "Heading" },
    fault: null,
  });
  await picking;
  native.ask.mockResolvedValueOnce({ reply: null, fault: { reason: "unavailable" } });
  expect(await session.ask("Review all")).toBe(false);
  expect(native.ask.mock.calls[0]?.[0].attachments).toEqual([
    { kind: "page", tab: TAB },
    ...["a", "b", "c"].map((tab) => ({ kind: "page", tab })),
    { kind: "element", tab: TAB, pick: "1" },
    { kind: "element", tab: TAB, pick: "2" },
  ]);
  expect(session.picks).toHaveLength(2);
  session.detachTab("b");
  session.selectionOn = true;
  expect(session.selectionOn).toBe(true);
});

test("an overfull draft is never sent as a shorter message", async () => {
  session.picks = Array.from({ length: 7 }, (_, index) => ({
    tab: "t" + index,
    pick: String(index),
    host: "example.test",
    label: "Heading",
    url: null,
  }));
  expect(await session.ask("Review all")).toBe(false);
  expect(native.ask).not.toHaveBeenCalled();
  expect(session.picks).toHaveLength(7);
  expect(session.notice).toEqual({ reason: "invalid" });
});

test("a new foreground page does not displace any of six explicit attachments", async () => {
  session.pageOff = true;
  allowPicks();
  for (const id of ["a", "b", "c"]) {
    session.attachTab(id);
    await session.pick(null);
  }
  native.status.mockResolvedValueOnce(
    status([], {
      tab: "next",
      page: { tab: "next", host: "next.test", title: "Next" },
      conversation: session.conversation,
    }),
  );
  session.follow(SPACE, "next");
  await expect.poll(() => session.status?.tab).toBe("next");
  expect(session.pageAttached).toBe(false);
  native.ask.mockResolvedValueOnce({ reply: 2, fault: null });
  expect(await session.ask("Review all")).toBe(true);
  expect(native.ask.mock.calls[0]?.[0].attachments).toEqual([
    ...["a", "b", "c"].map((tab) => ({ kind: "page", tab })),
    ...["1", "2", "3"].map((pick) => ({ kind: "element", tab: TAB, pick })),
  ]);
  expect(session.pageAttached).toBe(true);
  expect(session.picks).toEqual([]);
});

const savedStyle: PageStylesV1 = {
  version: 2,
  tab: TAB,
  site: "ycombinator.com",
  styles: [{ id: "s1", summary: "Larger text", enabled: true }],
};

test("a styles reply for another tab cannot replace this site's disabled entries", async () => {
  const view = { ...savedStyle, styles: [{ ...savedStyle.styles[0]!, enabled: false }] };
  native.styles
    .mockResolvedValueOnce(view)
    .mockResolvedValueOnce({ ...savedStyle, tab: "elsewhere" });
  await session.readStyles();
  await session.readStyles();
  expect(session.styles).toEqual(view);
});

test("a previous page cannot put its styles back after navigation within one tab", async () => {
  const delayed = pause<PageStylesV1>();
  const fresh = { ...savedStyle, site: "example.com", styles: [] };
  native.styles
    .mockResolvedValueOnce(savedStyle)
    .mockReturnValueOnce(delayed.reply)
    .mockResolvedValue(fresh);
  await session.readStyles();
  const old = session.readStyles();
  native.status.mockResolvedValueOnce(
    status([], {
      page: { tab: TAB, host: "docs.example.com", title: "Guide" },
      styled: false,
    }),
  );
  session.refresh();
  await expect.poll(() => session.status?.page?.host).toBe("docs.example.com");
  delayed.resume(savedStyle);
  await old;
  expect(session.styles).toEqual(fresh);
});

test.each(["toggle", "remove"] as const)("a late styles read cannot undo a %s", async (action) => {
  const delayed = pause<PageStylesV1>();
  const updated = {
    ...savedStyle,
    styles: action === "remove" ? [] : [{ ...savedStyle.styles[0]!, enabled: false }],
  };
  native.styles.mockResolvedValueOnce(savedStyle).mockReturnValueOnce(delayed.reply);
  native[action].mockResolvedValueOnce(updated);
  await session.readStyles();
  const old = session.readStyles();
  if (action === "toggle") await session.toggleStyle("s1", false);
  else await session.removeStyle("s1");
  delayed.resume(savedStyle);
  await old;
  expect(session.styles).toEqual(updated);
});

test("a late style change on return reads the current page instead of restoring the old list", async () => {
  const change = pause<PageStylesV1>();
  const current = { ...savedStyle, site: "example.com", styles: [] };
  native.styles.mockResolvedValueOnce(savedStyle).mockResolvedValue(current);
  native.toggle.mockReturnValueOnce(change.reply);
  await session.readStyles();
  const old = session.toggleStyle("s1", false);
  await follow("next");
  await follow(SPACE);
  await session.readStyles();
  change.resume(savedStyle);
  await old;
  expect(session.styles).toEqual(current);
  expect(native.styles).toHaveBeenCalledTimes(3);
});

test("the next tab cannot attach a page or selection from an outdated status", async () => {
  const update = pause<unknown>();
  native.status.mockReturnValueOnce(update.reply);
  session.follow(SPACE, "tab-b");
  expect(session.pageAttached).toBe(false);
  expect(session.status?.can_pick).toBeFalsy();
  native.ask.mockResolvedValueOnce({ reply: 2, fault: null });
  expect(await session.ask("Question")).toBe(false);
  expect(native.ask).not.toHaveBeenCalled();

  update.resume(status([], { tab: "tab-b", page: { tab: "tab-b", host: "b.test", title: "B" } }));
  await expect.poll(() => session.pageAttached).toBe(true);
  expect(await session.ask("Question")).toBe(true);
  expect(native.ask.mock.calls[0]?.[0].attachments).toEqual([{ kind: "page", tab: "tab-b" }]);
});

test.each(["same tab", "next tab", "there and back"])(
  "a previous send cannot clear the next attachment choices (%s)",
  async (change) => {
    const update = async (tab: string) => {
      const current = status([], {
        tab,
        page: { tab, host: "example.test", title: tab },
        selection: "A few words",
        conversation: session.conversation,
      });
      native.status.mockResolvedValueOnce(current);
      if (session.tab === tab) session.refresh();
      else session.follow(SPACE, tab);
      await expect.poll(() => session.status).toBe(current);
    };
    await update(TAB);
    session.pageOff = true;
    session.selectionOn = true;
    session.attachTab("third");
    session.attachTab("fourth");
    const first = pause<unknown>();
    native.ask.mockReturnValueOnce(first.reply).mockResolvedValueOnce({ reply: 4, fault: null });
    const sending = session.ask("First");
    if (change !== "same tab") await update("tab-b");
    if (change === "there and back") await update(TAB);
    if (change === "same tab") {
      session.pageOff = false;
      session.selectionOn = false;
    }
    session.pageOff = true;
    session.selectionOn = true;
    session.detachTab("third");
    session.attachTab("third");

    first.resume({ reply: 2, fault: null });
    expect(await sending).toBe(true);
    expect(session.pageAttached).toBe(false);
    expect(session.selectionOn).toBe(true);
    expect(session.others).toEqual(["third"]);
    await session.ask("Next");
    expect(native.ask.mock.calls[1]?.[0].attachments).toEqual([
      { kind: "page", tab: "third" },
      { kind: "selection", tab: session.tab },
    ]);
    expect(session.pageAttached).toBe(true);
    expect(session.selectionOn).toBe(false);
    expect(session.others).toEqual([]);
  },
);

test("a previous Space's question cannot block a new one or settle its send", async () => {
  const old = pause<{ reply: number; fault: null }>();
  const next = pause<{ reply: number; fault: null }>();
  native.ask.mockReturnValueOnce(old.reply).mockReturnValueOnce(next.reply);
  const a = session.ask("Review this");
  await follow("next");
  const b = session.ask("Review this");
  expect(native.ask).toHaveBeenCalledTimes(2);
  old.resume({ reply: 2, fault: null });
  expect(await a).toBe(false);
  expect(session.sending).toBe(true);
  next.resume({ reply: 4, fault: null });
  expect(await b).toBe(true);
  expect(session.sending).toBe(false);
});

test("returning to the original Space does not resurface a late refusal", async () => {
  const old = pause<unknown>();
  native.ask.mockReturnValueOnce(old.reply);
  const sent = session.ask("Question");
  await follow("next");
  await follow(SPACE);
  old.resume({ reply: null, fault: { reason: "invalid" } });
  expect(await sent).toBe(false);
  expect(session.notice).toBeNull();
  expect(native.status).toHaveBeenCalledTimes(3);
});

test("a history result or open arriving after a Space change cannot replace the current list", async () => {
  const earlier = pause<unknown>();
  const pick = pause<boolean>();
  native.history.mockReturnValueOnce(earlier.reply);
  native.open.mockReturnValueOnce(pick.reply);
  const listing = session.history();
  const opening = session.openPast("old");
  await follow("next");
  const entry = { id: "new", title: "Next", space: "next", updated_ms: 0 };
  native.history.mockResolvedValueOnce({ version: 2, conversations: [entry] });
  await session.history();
  earlier.resume({ version: 2, conversations: [] });
  pick.resume(true);
  await listing;
  expect(session.past).toEqual([entry]);
  expect(await opening).toBe(false);
  expect(native.status).toHaveBeenCalledTimes(2);
});

test.each(["open", "new", "delete"] as const)(
  "returning to the same Space reconciles a late %s without leaving history",
  async (action) => {
    const before = status([person(1, "Unfinished")]);
    native.status.mockResolvedValueOnce(before);
    session.refresh();
    await expect.poll(() => session.conversation.id).toBe(before.conversation.id);

    const change = pause<boolean>();
    native[action].mockReturnValueOnce(change.reply);
    const pending =
      action === "open"
        ? session.openPast("selected")
        : action === "new"
          ? session.newConversation()
          : session.deleteCurrent();
    await follow("next");
    native.status.mockResolvedValueOnce(before);
    await follow(SPACE);
    expect(session.conversation.id).toBe(before.conversation.id);

    if (action === "delete") {
      const row = { id: before.conversation.id, title: "Current", space: SPACE, updated_ms: 0 };
      native.history
        .mockResolvedValueOnce({ version: 2, conversations: [row] })
        .mockResolvedValueOnce({ version: 2, conversations: [] });
      await session.history();
      expect(session.past).toEqual([row]);
    }
    const after = status([], {
      conversation: { id: "selected", title: null, messages: [], seq: 0 },
    });
    native.status.mockResolvedValueOnce(after);
    change.resume(true);
    const result = await pending;
    if (action === "open") expect(result).toBe(false);
    await expect.poll(() => session.conversation.id).toBe("selected");
    if (action === "delete") {
      await expect.poll(() => session.past).toEqual([]);
      expect(native.history).toHaveBeenCalledTimes(2);
    }
  },
);

test("a confirmed deletion supersedes the pending status read on return", async () => {
  const change = pause<boolean>();
  native.delete.mockReturnValueOnce(change.reply);
  const old = session.conversation.id;
  const pending = session.deletePast(old);
  await follow("next");
  const stale = pause<unknown>();
  native.status.mockReturnValueOnce(stale.reply).mockResolvedValueOnce(status());
  session.follow(SPACE, TAB);
  change.resume(true);
  await pending;
  stale.resume(status([], { conversation: { id: old, title: null, messages: [], seq: 0 } }));
  await expect.poll(() => session.conversation.id).toBe(status().conversation.id);
});

test("an older history read in the same Space cannot win after reopening the list", async () => {
  const earlier = pause<unknown>();
  native.history
    .mockReturnValueOnce(earlier.reply)
    .mockResolvedValueOnce({ version: 2, conversations: [] });
  const first = session.history();
  await session.history();
  earlier.resume({
    version: 2,
    conversations: [{ id: "old", title: "Old", space: SPACE, updated_ms: 0 }],
  });
  await first;
  expect(session.past).toEqual([]);
});

test.each(["admitted", "refused"] as const)(
  "a late %s question only consumes the picks native accepted",
  async (result) => {
    allowPicks();
    await session.pick(null);
    const request = pause<unknown>();
    native.ask.mockReturnValueOnce(request.reply);
    const first = session.ask("Review the first element");
    native.status.mockResolvedValueOnce(status());
    session.refresh();
    await expect.poll(() => session.conversation.id).toBe(CONVERSATION);
    await session.pick(null);
    session.attachTab("other");
    expect(session.picks.map((entry) => entry.pick)).toEqual(["1", "2"]);
    const admitted = result === "admitted";
    request.resume(
      admitted ? { reply: 2, fault: null } : { reply: null, fault: { reason: "unavailable" } },
    );
    expect(await first).toBe(false);
    expect(session.notice).toBeNull();
    expect(session.others).toEqual(["other"]);
    const remaining = admitted ? ["2"] : ["1", "2"];
    expect(session.picks.map((entry) => entry.pick)).toEqual(remaining);
    expect(native.detach).not.toHaveBeenCalled();

    native.ask.mockResolvedValueOnce({ reply: 3, fault: null });
    expect(await session.ask("Review the remaining elements")).toBe(true);
    expect(native.ask.mock.calls[1]![0].attachments).toEqual([
      { kind: "page", tab: TAB },
      { kind: "page", tab: "other" },
      ...remaining.map((pick) => ({ kind: "element", tab: TAB, pick })),
    ]);
  },
);

test("a page change only releases elements sent with the failed question", async () => {
  allowPicks();
  await session.pick(null);
  session.attachTab("other");
  const pending = pause<unknown>();
  native.ask.mockReturnValueOnce(pending.reply);
  const sent = session.ask("Read this section");
  await session.pick(null);
  pending.resume({ reply: null, fault: { reason: "page_changed" } });
  expect(await sent).toBe(false);
  expect(session.notice).toEqual({ reason: "page_changed" });
  expect(session.picks.map((entry) => entry.pick)).toEqual(["2"]);
  expect(session.others).toEqual(["other"]);
  expect(native.detach).toHaveBeenCalledExactlyOnceWith(TAB, "1");
});

test("an invalid reply never consumes a pick or clears the draft", async () => {
  allowPicks();
  await session.pick(null);
  for (const response of [
    {},
    { reply: -1, fault: null },
    { reply: 2, fault: { reason: "unavailable" } },
  ]) {
    native.ask.mockResolvedValueOnce(response);
    expect(await session.ask("Check the selection")).toBe(false);
    expect(session.picks.map((entry) => entry.pick)).toEqual(["1"]);
    expect(session.notice).toEqual({ reason: "unavailable" });
    expect(session.sending).toBe(false);
  }
});

test("opening a different conversation releases its composer before an old send returns", async () => {
  const request = pause<unknown>();
  native.ask.mockReturnValueOnce(request.reply);
  const old = session.ask("Review this");
  native.status.mockResolvedValueOnce(status());
  session.refresh();
  await expect.poll(() => session.conversation.id).toBe(status().conversation.id);
  expect(session.sending).toBe(false);
  request.resume({ reply: 2, fault: null });
  expect(await old).toBe(false);
});

test("deleting the current chat during the first history read cannot cache it for next time", async () => {
  const chat = status([person(1, "Question")]);
  native.status.mockResolvedValueOnce(chat);
  session.refresh();
  await expect.poll(() => session.conversation.id).toBe(chat.conversation.id);
  const old = { id: chat.conversation.id, title: "Current", space: SPACE, updated_ms: 0 };
  const kept = { id: "kept", title: "Earlier", space: SPACE, updated_ms: 0 };
  const earlier = pause<unknown>();
  native.history
    .mockReturnValueOnce(earlier.reply)
    .mockResolvedValueOnce({ version: 2, conversations: [kept] });
  const first = session.history();
  expect(session.past).toBeNull();
  await session.deleteCurrent();
  earlier.resume({ version: 2, conversations: [old, kept] });
  await first;
  await expect.poll(() => session.past).toEqual([kept]);
});

test("a history refresh started before deletion cannot put the row back", async () => {
  const entry = { id: "old", title: "Old", space: SPACE, updated_ms: 0 };
  const earlier = pause<unknown>();
  native.history
    .mockResolvedValueOnce({ version: 2, conversations: [entry] })
    .mockReturnValueOnce(earlier.reply);
  await session.history();
  const pending = session.history();
  await session.deletePast(entry.id);
  expect(session.past).toEqual([]);
  earlier.resume({ version: 2, conversations: [entry] });
  await pending;
  expect(session.past).toEqual([]);
});

test("refreshing the same conversation keeps the pending question", async () => {
  const request = pause<unknown>();
  native.ask.mockReturnValueOnce(request.reply);
  const old = session.ask("Review this");
  session.refresh();
  await Promise.resolve();
  expect(session.sending).toBe(true);
  request.resume({ reply: 2, fault: null });
  expect(await old).toBe(true);
});
