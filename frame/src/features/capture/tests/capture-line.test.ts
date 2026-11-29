import { beforeEach, expect, test, vi } from "vitest";
import type { CaptureParseV1, ResourceCall_Deserialize } from "$shared/ipc/bindings";
import { resourceTestServer } from "$shared/testing/resources/server";

const host = vi.hoisted(() => ({
  resource: null as null | ((profile: string, call: ResourceCall_Deserialize) => Promise<unknown>),
  parse: null as null | ((profile: string, input: CaptureParseV1) => Promise<unknown>),
  settle: vi.fn(),
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    resourceCall: (profile, call) => host.resource!(profile, call) as never,
    captureParse: (profile, input) => host.parse!(profile, input) as never,
  });
});
vi.mock("$domain/operations", () => ({ settle: host.settle }));
vi.mock("$shared/lib/close", () => ({ registerCloseTask: () => () => {} }));

const { CaptureLine } = await import("../lib/capture-line.svelte");

const profile = "01J9ZQ3V6Q4M8Y2K7T5R1N0B3P";
const TODAY = "2026-11-29";
const flush = () => new Promise((resolve) => setTimeout(resolve, 0));
const read = (text: string, spans: { start_utf16: number; end_utf16: number; kind: string }[]) => ({
  status: "ok",
  data: {
    title: text,
    notes: "",
    area: null,
    project: null,
    owner: "you",
    agent: null,
    priority: "none",
    date: spans.length ? "2026-11-30" : null,
    time: null,
    repeat: null,
    spans,
    ambiguities: [],
  },
});
let server: ReturnType<typeof resourceTestServer>;
let sent: CaptureParseV1[];

beforeEach(() => {
  server = resourceTestServer(profile);
  host.resource = (owner, call) => server.call(owner, call);
  sent = [];
  host.parse = async (_owner, input) => {
    sent.push(input);
    const at = input.text.indexOf("tomorrow");
    return read(input.text, at < 0 ? [] : [{ start_utf16: at, end_utf16: at + 8, kind: "date" }]);
  };
});

test("every edit is read; tokens before an edit stay drawn until the next reading", async () => {
  const line = new CaptureLine({ today: () => TODAY });
  line.begin(profile);
  line.set("Call tomorrow");
  await flush();
  expect(line.spans).toEqual([{ start_utf16: 5, end_utf16: 13, kind: "date" }]);
  expect(sent.at(-1)).toMatchObject({ text: "Call tomorrow", today: TODAY });

  let release!: () => void;
  host.parse = (_owner, input) =>
    new Promise((resolve) => (release = () => resolve(read(input.text, []))));
  line.set("Call tomorrow!");
  // The token ends before the edit, so it is still right.
  expect(line.spans).toHaveLength(1);
  line.set("Call tomorro");
  expect(line.spans).toHaveLength(0);
  await flush();
  release();
  await flush();
  expect(line.current).toBe(true);
});

test("Backspace after a token keeps its words as words", async () => {
  const line = new CaptureLine({ today: () => TODAY });
  line.begin(profile);
  line.set("Call tomorrow");
  await flush();
  expect(line.tokenAt(13)).toBe(true);
  expect(line.untoken(13)).toBe(15);
  expect(line.text).toBe('Call "tomorrow"');
  expect(line.untoken(3)).toBeNull();
});

test("a saved line clears and says where it went; a refusal keeps the words", async () => {
  const line = new CaptureLine({ today: () => TODAY });
  line.begin(profile);
  line.set("Call tomorrow");
  line.openNotes();
  line.setNotes("bring the papers");
  await flush();
  expect(sent.at(-1)?.text).toBe("Call tomorrow\nbring the papers");
  const saving = line.commit();
  expect(line.saving).toBe(true);
  expect(await saving).toBe(true);
  expect(line.status.kind).toBe("saved");
  expect(line.text).toBe("");
  expect(line.notes).toBe("");

  host.resource = async () => ({ profile, response: { kind: "error", error: "tasks_off" } });
  line.set("Again");
  expect(await line.commit()).toBe(false);
  expect(line.status).toEqual({ kind: "failed", error: "tasks_off" });
  expect(line.text).toBe("Again");
});

test("nothing is saved without a profile, words, or while a save is on its way", async () => {
  const line = new CaptureLine({ today: () => TODAY });
  line.begin(null);
  line.set("Call");
  expect(await line.commit()).toBe(false);
  line.begin(profile);
  line.set("   ");
  expect(await line.commit()).toBe(false);
  line.set("Call");
  const first = line.commit();
  expect(await line.commit()).toBe(false);
  expect(await first).toBe(true);
});

test("a new presentation drops a save still on its way from the last", async () => {
  let answer!: () => void;
  host.resource = (owner, call) =>
    new Promise((resolve) => (answer = () => resolve(server.call(owner, call))));
  const line = new CaptureLine({ today: () => TODAY });
  line.begin(profile);
  line.set("Call");
  const saving = line.commit();
  await flush();
  line.begin(profile, {
    title: "From a page",
    context: {
      area: null,
      project: null,
      page: { url: "https://example.com/", title: "Example" },
      selection: "Words",
    },
  });
  answer();
  expect(await saving).toBe(false);
  expect(line.text).toBe("From a page");
  expect(line.context.selection).toBe("Words");
  line.dropSource();
  expect(line.context.page).toBeNull();
});

test("an overlong line is refused before Rust is asked", async () => {
  const line = new CaptureLine({ today: () => TODAY });
  line.begin(profile);
  sent = [];
  line.set("é".repeat(1001));
  await flush();
  expect(line.tooLong).toBe(true);
  expect(line.readError).toBe("invalid");
  expect(sent).toHaveLength(0);
});

test("undo takes a saved task back where the host can, and returns the words", async () => {
  const undo = vi.fn(async () => true);
  const line = new CaptureLine({ today: () => TODAY, undo });
  line.begin(profile);
  line.set("Call");
  await line.commit();
  expect(line.undoable).toBe(true);
  expect(await line.undo()).toBe(true);
  expect(undo).toHaveBeenCalledOnce();
  expect(line.text).toBe("Call");
  expect(line.status.kind).toBe("undone");
  const plain = new CaptureLine({ today: () => TODAY });
  plain.begin(profile);
  plain.set("Call");
  await plain.commit();
  expect(plain.undoable).toBe(false);
});
