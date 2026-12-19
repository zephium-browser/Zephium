import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { ChangedNote, NoteCall } from "$shared/ipc/bindings";
import { notesTestServer } from "$shared/testing/notes/server";

const host = vi.hoisted(() => ({
  call: null as null | ((profile: string, call: NoteCall) => Promise<unknown>),
  listener: null as null | ((event: { payload: unknown }) => void),
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ noteCall: (profile, call) => host.call!(profile, call) as never });
});
vi.mock("$shared/ipc/native-events", () => ({
  events: {
    notesChanged: {
      listen: (listener: typeof host.listener) => {
        host.listener = listener;
        return Promise.resolve(() => {
          host.listener = null;
        });
      },
    },
  },
}));
vi.mock("$shared/lib/close", () => ({ registerCloseTask: () => () => {} }));

const { NoteSession } = await import("../notes.svelte");

const profile = "01J9ZQ3V6Q4M8Y2K7T5R1N0B3P";
let server: ReturnType<typeof notesTestServer>;

beforeEach(() => {
  vi.useFakeTimers();
  server = notesTestServer(profile, (notes: ChangedNote[], reset: boolean, links: string[]) =>
    queueMicrotask(() => host.listener?.({ payload: { profile, notes, reset, links } })),
  );
  host.call = server.call;
});
afterEach(() => {
  vi.unstubAllGlobals();
  vi.useRealTimers();
});

async function settle(ms = 0) {
  await vi.advanceTimersByTimeAsync(ms);
}

async function started() {
  const session = new NoteSession(profile, "test");
  await session.start();
  return session;
}

test("an unreadable open note never copies its empty placeholder", async () => {
  const missing = server.seed("# Missing\n");
  const session = await started();
  server.notes.delete(missing.id);
  expect(await session.open(missing.id)).toBe(false);
  const writeText = vi.fn();
  vi.stubGlobal("navigator", { clipboard: { writeText } });
  await session.copyMarkdown();
  expect(writeText).not.toHaveBeenCalled();
  expect(session.copyFailed).toBe(true);
});

test("Copy as Markdown reads the open editor synchronously, including unsaved edits", async () => {
  const note = server.seed("# On disk\n");
  const session = await started();
  await session.open(note.id);
  session.edit("# In the editor\n");
  const writeText = vi.fn().mockResolvedValue(undefined);
  vi.stubGlobal("navigator", { clipboard: { writeText } });
  const copied = session.copyMarkdown(note.id);
  expect(writeText).toHaveBeenCalledExactlyOnceWith("# In the editor\n");
  await copied;
  expect(session.copyFailed).toBe(false);
  expect(server.writes()).toHaveLength(0);
});

test.each(["stop", "newer copy"])(
  "an obsolete read cannot overwrite the clipboard on a text-only host (%s)",
  async (change) => {
    const first = server.seed("# First\n");
    const second = server.seed("# Second\n");
    const session = await started();
    const writeText = vi.fn().mockResolvedValue(undefined);
    vi.stubGlobal("navigator", { clipboard: { writeText } });
    let finish!: () => void;
    const pending = new Promise<void>((done) => (finish = done));
    host.call = async (profile, call) => {
      if (call.kind === "get" && call.id === first.id) await pending;
      return server.call(profile, call);
    };
    const previous = session.copyMarkdown(first.id);
    if (change === "stop") {
      session.stop();
      await session.start();
    } else await session.copyMarkdown(second.id);
    finish();
    await previous;
    expect(writeText.mock.calls).toEqual(change === "stop" ? [] : [["# Second\n"]]);
    expect(session.copyFailed).toBe(false);
  },
);

test("a missing note does not clear the clipboard or replace the trash undo", async () => {
  const removed = server.seed("# Removed\n");
  const session = await started();
  await session.moveToTrash(removed.id);
  const writeText = vi.fn();
  vi.stubGlobal("navigator", { clipboard: { writeText } });
  await session.copyMarkdown("missing");
  expect(writeText).not.toHaveBeenCalled();
  expect(session.copyFailed).toBe(true);
  expect(session.notice?.id).toBe(removed.id);
  await session.undo();
  expect(session.items.map((row) => row.id)).toContain(removed.id);
});

test("a new note has no file until it has something in it, then exactly one", async () => {
  const session = await started();
  await session.create();
  expect(session.note?.id).toBeNull();
  await session.close();
  expect(server.writes()).toEqual([]);

  await session.create();
  session.edit("# Groceries");
  session.edit("# Groceries\n\nMilk");
  await settle(1300);
  expect(server.writes().map((call) => call.kind)).toEqual(["create"]);
  expect(session.note?.id).toBeTruthy();
  expect(session.items[0]?.title).toBe("Groceries");
  expect(session.saveState).toBe("saved");
});

test.each([false, true])(
  "a slow open cannot replace or cancel the save of a newly created note (failed read: %s)",
  async (failed) => {
    const old = server.seed("# Old note\n");
    const session = await started();
    let resolve!: () => void;
    const pending = new Promise<void>((done) => (resolve = done));
    host.call = async (profile, call) => {
      if (call.kind === "get" && call.id === old.id) {
        await pending;
        if (failed) return { profile, response: { kind: "error", error: "not_found" } };
      }
      return server.call(profile, call);
    };
    const opening = session.open(old.id);
    await settle();
    await session.create();
    session.edit("# New note\n\nKeep these words");
    const version = session.note?.version;
    resolve();
    expect(await opening).toBe(false);
    expect(session.note?.version).toBe(version);
    expect(session.markdown).toBe("# New note\n\nKeep these words");
    expect(session.saveState).toBe("unsaved");
    expect(session.openError).toBeNull();
    await settle(1300);
    expect(session.saveState).toBe("saved");
    expect(session.note?.id).not.toBe(old.id);
    expect(server.notes.get(session.note!.id!)?.markdown).toBe("# New note\n\nKeep these words");
  },
);

test("typing saves after a pause, and at least every few seconds while it goes on", async () => {
  const session = await started();
  const note = server.seed("# Plans\n");
  await session.open(note.id);
  for (let tick = 1; tick <= 20; tick++) {
    session.edit(`# Plans\n\n${"a".repeat(tick)}`);
    await settle(300);
  }
  const during = server.writes().length;
  expect(during).toBeGreaterThanOrEqual(1);
  expect(during).toBeLessThanOrEqual(3);
  await settle(1300);
  expect(server.notes.get(note.id)?.markdown).toBe(`# Plans\n\n${"a".repeat(20)}`);
  expect(session.saveState).toBe("saved");
});

test("the list follows the title as it is typed", async () => {
  const note = server.seed("# Old title\n");
  const session = await started();
  await session.open(note.id);
  session.edit("# New title\n\nBody");
  expect(session.items.find((item) => item.id === note.id)?.title).toBe("New title");
  expect(session.note?.summary?.preview).toBe("Body");
});

test("a change made elsewhere reloads a note with nothing unsaved", async () => {
  const session = await started();
  const note = server.seed("# Shared\n");
  await session.open(note.id);
  const version = session.note!.version;
  server.editOnDisk(note.id, "# Shared\n\nFrom another app");
  await settle(10);
  expect(session.note!.version).toBeGreaterThan(version);
  expect(session.note!.source).toBe("# Shared\n\nFrom another app");
});

test("a slow refresh cannot replace a note reopened since", async () => {
  const session = await started();
  const note = server.seed("# First\n");
  await session.open(note.id);
  let release!: () => void;
  const gate = new Promise<void>((done) => (release = done));
  let gated = false;
  host.call = async (profile, call) => {
    const reply = await server.call(profile, call);
    if (gated && call.kind === "get" && call.id === note.id) {
      gated = false;
      await gate;
    }
    return reply;
  };
  gated = true;
  server.editOnDisk(note.id, "# Second\n");
  await settle(10);
  await session.close();
  await session.open(note.id);
  server.editOnDisk(note.id, "# Third\n");
  await settle(20);
  release();
  await settle(20);
  expect(session.note?.source).toBe("# Third\n");
});

test("the browser's own saves do not reload the editor", async () => {
  const session = await started();
  const note = server.seed("# Mine\n");
  await session.open(note.id);
  const version = session.note!.version;
  session.edit("# Mine\n\nTyped here");
  await settle(1300);
  await settle(200);
  expect(session.note!.version).toBe(version);
});

test("a slow listing cannot put back a row saved since", async () => {
  const session = await started();
  const other = server.seed("# Other\n");
  const note = server.seed("# Mine\n");
  await session.reload();
  let release!: () => void;
  const gate = new Promise<void>((done) => (release = done));
  let gated = false;
  const call = host.call!;
  host.call = async (profile, request) => {
    const reply = await call(profile, request);
    if (gated && request.kind === "list") {
      gated = false;
      await gate;
    }
    return reply;
  };
  gated = true;
  server.editOnDisk(other.id, "# Other changed\n");
  await settle(130);
  await session.open(note.id);
  session.edit("# Mine changed\n");
  await settle(1300);
  expect(session.items.find((item) => item.id === note.id)?.title).toBe("Mine changed");
  release();
  await settle(20);
  expect(session.items.find((item) => item.id === note.id)?.title).toBe("Mine changed");
});

test("a save that meets another app's change keeps both until one is chosen", async () => {
  const session = await started();
  const note = server.seed("# Draft\n");
  await session.open(note.id);
  session.edit("# Draft\n\nmine");
  server.editOnDisk(note.id, "# Draft\n\ntheirs");
  await settle(1300);
  expect(session.saveState).toBe("conflict");
  expect(session.conflict?.markdown).toBe("# Draft\n\ntheirs");
  expect(server.notes.get(note.id)?.markdown).toBe("# Draft\n\ntheirs");

  await session.resolve("mine");
  expect(server.notes.get(note.id)?.markdown).toBe("# Draft\n\nmine");
  expect(session.saveState).toBe("saved");
});

test("choosing the other version replaces the editor's text", async () => {
  const session = await started();
  const note = server.seed("# Draft\n");
  await session.open(note.id);
  session.edit("# Draft\n\nmine");
  server.editOnDisk(note.id, "# Draft\n\ntheirs");
  await settle(1300);
  await session.resolve("theirs");
  expect(session.note?.source).toBe("# Draft\n\ntheirs");
  expect(session.saveState).toBe("saved");
});

test("text whose file disappeared is saved as a new note", async () => {
  const session = await started();
  const note = server.seed("# Doomed\n");
  await session.open(note.id);
  session.edit("# Doomed\n\nstill typing");
  server.removeOnDisk(note.id);
  await settle(1300);
  await settle(1300);
  const saved = [...server.notes.values()].find((stored) =>
    stored.markdown.includes("still typing"),
  );
  expect(saved).toBeTruthy();
  expect(saved!.summary.id).not.toBe(note.id);
  expect(session.note?.id).toBe(saved!.summary.id);
});

test("an unknown outcome is retried with the same request, never duplicated", async () => {
  const session = await started();
  await session.create();
  let dropped = false;
  host.call = async (expected: string, call: NoteCall) => {
    const reply = await server.call(expected, call);
    if (!dropped) {
      dropped = true;
      return { profile, response: { kind: "error", error: "outcome_unknown" } };
    }
    return reply;
  };
  session.edit("# Once\n");
  await settle(1300);
  expect(session.saveState).toBe("retrying");
  await settle(2000);
  const creates = server.calls.filter((call) => call.kind === "create");
  expect(creates).toHaveLength(2);
  expect(creates[0]).toMatchObject({
    request_id: (creates[1] as { request_id: string }).request_id,
  });
  expect(server.notes.size).toBe(1);
  expect(session.saveState).toBe("saved");
});

test("a note emptied and left goes to the trash, and trash can be undone", async () => {
  const session = await started();
  const note = server.seed("# Temporary\n\ntext");
  await session.open(note.id);
  session.edit("");
  await session.close();
  expect(server.notes.get(note.id)?.summary.trashed).toBe(true);

  const kept = server.seed("# Kept\n");
  await session.reload();
  await session.moveToTrash(kept.id);
  expect(session.items.some((item) => item.id === kept.id)).toBe(false);
  expect(session.notice?.id).toBe(kept.id);
  await session.undo();
  expect(server.notes.get(kept.id)?.summary.trashed).toBe(false);
  expect(session.items.some((item) => item.id === kept.id)).toBe(true);
});

test("an unconfirmed move with the file still present keeps the note open", async () => {
  const note = server.seed("# Keep");
  const session = await started();
  await session.open(note.id);
  const calls: string[] = [];
  host.call = async (owner, call) => {
    calls.push(call.kind);
    if (call.kind === "trash") throw new Error("offline");
    return server.call(owner, call);
  };
  expect(await session.moveToTrash(note.id)).toBe(false);
  expect(calls).toEqual(["trash", "get"]);
  expect(session.note?.id).toBe(note.id);
  expect(session.trashUnconfirmed).toBe(note.id);
  expect(session.notice).toBeNull();
});

test("a previous host's reply cannot settle a new move of the same note", async () => {
  const note = server.seed("# Kept");
  const session = await started();
  await session.open(note.id);
  const releases: (() => void)[] = [];
  host.call = async (owner, call) => {
    if (call.kind === "trash") {
      const index = releases.length;
      await new Promise<void>((resolve) => releases.push(resolve));
      if (index === 0) return { profile: owner, response: { kind: "error", error: "read_only" } };
    }
    return server.call(owner, call);
  };
  const old = session.moveToTrash(note.id);
  await settle();
  session.stop();
  await session.start();
  const next = session.moveToTrash(note.id);
  await settle();
  releases[0]!();
  expect(await old).toBe(false);
  expect(releases).toHaveLength(2);
  expect(session.trashPending(note.id)).toBe(true);
  expect(session.trashUnconfirmed).toBeNull();
  releases[1]!();
  expect(await next).toBe(true);
  expect(session.trashPending(note.id)).toBe(false);
  expect(session.notice?.id).toBe(note.id);
});

test("a refused trash keeps the saved editor open and leaves the previous Undo available", async () => {
  const prior = server.seed("# Earlier");
  const kept = server.seed("# Draft");
  const session = await started();
  await session.moveToTrash(prior.id);
  await session.open(kept.id);
  const version = session.note?.version;
  session.edit("# Draft\n\nLast edit");
  host.call = async (owner, call) =>
    call.kind === "trash"
      ? { profile: owner, response: { kind: "error", error: "read_only" } }
      : server.call(owner, call);
  expect(await session.moveToTrash(kept.id)).toBe(false);
  expect(session.note?.id).toBe(kept.id);
  expect(session.note?.version).toBe(version);
  expect(session.markdown).toBe("# Draft\n\nLast edit");
  expect(server.notes.get(kept.id)?.markdown).toBe(session.markdown);
  expect(session.notice?.id).toBe(prior.id);
  await session.undo();
  expect(server.notes.get(prior.id)?.summary.trashed).toBe(false);
  session.edit("Still editable");
  await session.flush();
  expect(server.notes.get(kept.id)?.markdown).toBe("Still editable");
});

test("repeated Delete submits once and a late success leaves the next editor alone", async () => {
  const a = server.seed("# A");
  const b = server.seed("# B");
  const session = await started();
  await session.open(a.id);
  let release!: () => void;
  const gate = new Promise<void>((resolve) => (release = resolve));
  let moves = 0;
  host.call = async (owner, call) => {
    if (call.kind === "trash") {
      moves++;
      await gate;
    }
    return server.call(owner, call);
  };
  const first = session.moveToTrash(a.id);
  const again = session.moveToTrash(a.id);
  await settle();
  expect(moves).toBe(1);
  expect(session.note?.id).toBe(a.id);
  await session.open(b.id);
  session.edit("# B\n\nDraft");
  release();
  expect(await first).toBe(true);
  expect(await again).toBe(false);
  expect(session.note?.id).toBe(b.id);
  expect(session.markdown).toBe("# B\n\nDraft");
  expect(session.saveState).toBe("unsaved");
  expect(session.notice?.id).toBe(a.id);
});

test("a lost trash reply is checked against the file without repeating the move", async () => {
  const note = server.seed("# Already moved");
  const session = await started();
  await session.open(note.id);
  let moves = 0;
  host.call = async (owner, call) => {
    const reply = await server.call(owner, call);
    if (call.kind !== "trash") return reply;
    moves++;
    throw new Error("reply lost");
  };
  expect(await session.moveToTrash(note.id)).toBe(true);
  expect(moves).toBe(1);
  expect(session.note).toBeNull();
  expect(session.notice?.id).toBe(note.id);
  await session.undo();
  expect(server.notes.get(note.id)?.summary.trashed).toBe(false);
});

test("a reply for a different file cannot dismiss the requested note", async () => {
  const note = server.seed("# Keep");
  const other = server.seed("# Another", { trashed: true });
  const session = await started();
  await session.open(note.id);
  host.call = async (owner, call) =>
    call.kind === "trash"
      ? { profile: owner, response: { kind: "applied", request_id: "", summary: other } }
      : server.call(owner, call);
  expect(await session.moveToTrash(note.id)).toBe(false);
  expect(session.note?.id).toBe(note.id);
  expect(session.notice).toBeNull();
});

test("hiding the host saves pending text before letting go", async () => {
  const session = await started();
  const note = server.seed("# Hidden\n");
  await session.open(note.id);
  session.edit("# Hidden\n\nlast words");
  session.stop();
  await settle(10);
  expect(server.notes.get(note.id)?.markdown).toBe("# Hidden\n\nlast words");
});

test("a save waiting to retry does not keep trying while hidden, and resumes when shown", async () => {
  const session = await started();
  const note = server.seed("# Retry\n");
  await session.open(note.id);
  let offline = true;
  let attempts = 0;
  const call = host.call!;
  host.call = async (profile, request) => {
    if (request.kind === "write") {
      attempts++;
      if (offline) return { profile, response: { kind: "error", error: "outcome_unknown" } };
    }
    return call(profile, request);
  };
  session.edit("# Retry\n\nkept words");
  await settle(1300);
  expect(session.saveState).toBe("retrying");
  session.stop();
  await settle(10);
  const hidden = attempts;
  await settle(60_000);
  expect(attempts).toBe(hidden);
  offline = false;
  await session.start();
  await settle(10);
  expect(session.saveState).toBe("saved");
  expect(server.notes.get(note.id)?.markdown).toBe("# Retry\n\nkept words");
});

test("its own saves cost no listing and no link lookups", async () => {
  const session = await started();
  const note = server.seed("# Plans\n\nSee [[Roadmap]]");
  await session.open(note.id);
  await session.resolveTargets(["Roadmap"]);
  await settle(200);
  const before = server.calls.filter((call) => call.kind !== "write").length;
  for (let tick = 1; tick <= 5; tick++) {
    session.edit(`# Plans\n\nSee [[Roadmap]] ${tick}`);
    await settle(1300);
  }
  expect(server.writes().length).toBe(5);
  expect(server.calls.filter((call) => call.kind !== "write")).toHaveLength(before);
  expect(session.items.find((item) => item.id === note.id)?.revision).toBe(
    server.notes.get(note.id)?.summary.revision,
  );

  // A new title changes where links to the old and the new title lead, and
  // nothing else: the listing already shows it and other links stay cached.
  await session.resolveTargets(["Plans", "Roadmap"]);
  const retitled = server.calls.length;
  session.edit("# Roadmap notes\n\nSee [[Roadmap]]");
  await settle(1300);
  const since = server.calls.length;
  await session.resolveTargets(["Roadmap"]);
  expect(server.calls.length).toBe(since);
  await session.resolveTargets(["Plans"]);
  expect(server.calls.slice(since).map((call) => call.kind)).toEqual(["resolve"]);
  expect(server.calls.slice(retitled).some((call) => call.kind === "list")).toBe(false);
});

test("a retitled file takes its new name once the title settles", async () => {
  const session = await started();
  const note = server.seed("# Draft\n");
  await session.open(note.id);
  session.edit("# Fin\n");
  await settle(1300);
  session.edit("# Final\n");
  await settle(1300);
  expect(server.writes().every((call) => call.kind === "write" && !call.settle)).toBe(true);
  expect(server.notes.get(note.id)?.summary.path).toBe("Draft.md");
  await settle(5000);
  expect(server.notes.get(note.id)?.summary.path).toBe("Final.md");
  expect(session.items.find((item) => item.id === note.id)?.path).toBe("Final.md");
});

test("leaving a retitled note gives its file the new name at once", async () => {
  const session = await started();
  const note = server.seed("# Draft\n");
  await session.open(note.id);
  session.edit("# Final\n\nDone");
  expect(await session.close()).toBe(true);
  expect(server.notes.get(note.id)?.summary.path).toBe("Final.md");
  expect(server.notes.get(note.id)?.markdown).toBe("# Final\n\nDone");
});

test("a note's first save is not mistaken for someone else's new note", async () => {
  const session = await started();
  await session.create();
  const before = server.calls.length;
  session.edit("# Groceries\n");
  await settle(1300);
  await settle(200);
  expect(server.calls.slice(before).map((call) => call.kind)).toEqual(["create", "backlinks"]);
  expect(session.items[0]?.title).toBe("Groceries");
});

test("a pause shorter than a breath is not yet a save", async () => {
  const session = await started();
  const note = server.seed("# Pace\n");
  await session.open(note.id);
  session.edit("# Pace\n\nOne");
  await settle(800);
  expect(server.writes()).toEqual([]);
  session.edit("# Pace\n\nOne two");
  await settle(800);
  expect(server.writes()).toEqual([]);
  await settle(500);
  expect(server.writes()).toHaveLength(1);
});

test("typing reads the whole note out only to save it", async () => {
  const note = server.seed("# Long\n");
  const session = await started();
  await session.open(note.id);
  const reads: (number | undefined)[] = [];
  for (let tick = 1; tick <= 5; tick++) {
    const text = `# Long read\n\n${"word ".repeat(tick)}`;
    session.edit((blocks) => {
      reads.push(blocks);
      return text;
    });
  }
  expect(reads.every((blocks) => blocks !== undefined)).toBe(true);
  expect(session.items.find((item) => item.id === note.id)?.title).toBe("Long read");
  await settle(1300);
  expect(reads.filter((blocks) => blocks === undefined)).toHaveLength(1);
  expect(server.notes.get(note.id)?.markdown).toBe(`# Long read\n\n${"word ".repeat(5)}`);
});

test("leaving a note saves typing that was never read out", async () => {
  const session = await started();
  const note = server.seed("# Quick\n");
  await session.open(note.id);
  session.edit(() => "# Quick\n\nlast words");
  expect(await session.close()).toBe(true);
  expect(server.notes.get(note.id)?.markdown).toBe("# Quick\n\nlast words");
});

test("a save keeps the list's order unless the note has moved in it", async () => {
  server.seed("# Older\n");
  server.seed("# Newer\n");
  const session = await started();
  expect(session.items.map((item) => item.title)).toEqual(["Newer", "Older"]);
  const newer = session.items[0]!;
  await session.open(newer.id);
  session.edit("# Newer\n\nmore");
  await settle(1300);
  expect(session.items.map((item) => item.title)).toEqual(["Newer", "Older"]);
  expect(session.items[0]!.revision).not.toBe(newer.revision);
  await session.open(session.items[1]!.id);
  session.edit("# Older\n\nrevived");
  await settle(1300);
  expect(session.items.map((item) => item.title)).toEqual(["Older", "Newer"]);
});

test("the newest external refresh wins even when the first reply arrives first", async () => {
  const session = await started();
  const note = server.seed("# First\n");
  await session.open(note.id);
  const releases: Array<() => void> = [];
  host.call = async (profile, call) => {
    const reply = await server.call(profile, call);
    if (call.kind === "get") await new Promise<void>((done) => releases.push(done));
    return reply;
  };
  server.editOnDisk(note.id, "# Second\n");
  await settle(10);
  server.editOnDisk(note.id, "# Third\n");
  await settle(10);
  expect(releases).toHaveLength(2);
  releases[0]!();
  await settle(10);
  releases[1]!();
  await settle(10);
  expect(session.note?.source).toBe("# Third\n");
});
