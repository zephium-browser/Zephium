import "$styles/global.css";
import { afterEach, assert, beforeAll, beforeEach, expect, test, vi } from "vitest";
import { SvelteMap } from "svelte/reactivity";
import { render } from "vitest-browser-svelte";
import { page, userEvent } from "vitest/browser";
import type {
  DeskAgentIntentV1_Deserialize,
  DeskAgentRequestV1_Serialize as AgentRequest,
  DeskAgentResponseV1_Serialize,
  DeskIntentV1,
  DeskResponseV1,
  HomeDeskV1,
  ItemsState,
  NoteCall,
  NoteReply,
  NoteSummary,
  ResourceCall_Deserialize,
  ResourceRecord_Serialize,
  SidebarNodeView,
  TabView,
  WorkArtifactDataV1_Deserialize as ObjectData,
} from "$shared/ipc/bindings";
import { emitNativeEvent } from "$shared/testing/native-events";
import { revision, spaceFixture, tabFixture } from "$shared/testing/fixtures";
import { deskAgents } from "$domain/desk-agents";
import {
  desks,
  deskThingKey,
  type DeskElement,
  type DeskElementKind,
  type DeskPlacement,
} from "$domain/desks";
import { favicons } from "$domain/favicons";
import { preferences } from "$domain/preferences";
import { surface } from "$domain/surface";
import { tabs } from "$domain/tabs";
import { uiCommands } from "$domain/ui-commands";
import { homeDesk } from "$features/home";
import { init as showing } from "$session/home-show.svelte";
import * as motion from "$session/motion.svelte";
import * as fixture from "$shared/testing/home-scenes";
import { deskScene } from "$shared/testing/desk-scenes";
import { picturedWire } from "$shared/testing/home-pictures";
import { cart } from "$shared/testing/desk-agents";
import Shell from "../Shell.svelte";

const native = vi.hoisted(() => ({
  searches: [] as unknown[],
  desk: null as HomeDeskV1 | null,
  agentCall:
    vi.fn<(intent: DeskAgentIntentV1_Deserialize) => Promise<DeskAgentResponseV1_Serialize>>(),
  deskCall: vi.fn<(intent: DeskIntentV1) => Promise<DeskResponseV1>>(),
  resourceCall: vi.fn<(profile: string, call: ResourceCall_Deserialize) => Promise<unknown>>(),
  noteCall: vi.fn<(profile: string, call: NoteCall) => Promise<unknown>>(),
}));

vi.mock("$shared/platform", () => ({ IS_MAC: true, IS_WINDOWS: false }));
vi.mock("$domain/home/model", async (original) => ({
  ...(await original<Record<string, unknown>>()),
  fitPicture: (value: unknown) =>
    typeof value === "string" && value.startsWith("data:image/jpeg;base64,") ? value : null,
}));
vi.mock("../WorkWorkspace.svelte", async () => await import("./StageStub.svelte"));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  const { snapshot } = await import("$shared/testing/home-wire");
  const accepted = async () => ({ accepted: true, operation_id: null }) as never;
  return mockBindings({
    pagePermissionCardHost: async () => {},
    tabsBootstrap: async () => {},
    tabsActivate: accepted,
    sidebarSetHidden: async () => {},
    sidebarPeek: async () => {},
    sidebarSetWidth: async () => {},
    sidebarResize: async () => false,
    sidebarResizeGuide: async () => true,
    settingGet: async () => null,
    settingSet: accepted,
    timeCall: async () => ({ kind: "focus_days" as const, days: [] }),
    blockerStats: async () => ({
      status: "ok" as const,
      data: { today: 0, last7Days: 0, days: [0, 0, 0, 0, 0, 0, 0] },
    }),
    deskCall: native.deskCall,
    deskAgentCall: native.agentCall,
    resourceCall: native.resourceCall as never,
    noteCall: native.noteCall as never,
    runCommand: accepted,
    chromeModal: async () => {},
    homeSnapshot: async () => ({ ...snapshot(native.searches as never), desk: native.desk }),
    homeOpenTarget: accepted,
    homeOpenResults: accepted,
    homeFocusSearch: accepted,
    homeForgetSearch: accepted,
    newtabSearchContext: async () => ({
      window_id: "window",
      profile_id: "profile-a",
      space_id: "space-a",
      session_id: "newtab:home:1",
      request_id: "",
    }),
    newtabSearch: async () => true,
    newtabRun: accepted,
    newtabCancel: async () => true,
  });
});

const PROFILE = "profile-a";
const TABS: TabView[] = [
  tabFixture({ id: "home", title: "New Tab", url: null, home: true }),
  tabFixture({ id: "mail", title: "Mail", url: "https://mail.example/" }),
  tabFixture({ id: "calendar", title: "Calendar", url: "https://calendar.example/" }),
  tabFixture({ id: "github", title: "GitHub", url: "https://github.example/" }),
];

/** What native keeps of the person's objects and notes, and of the desk's things. */
const held = {
  records: new Map<string, ResourceRecord_Serialize>(),
  notes: new Map<string, string>(),
  things: new SvelteMap<string, DeskElement>(),
  placed: new SvelteMap<string, DeskPlacement>(),
};
let made = 0;

const record = (id: string, title: string, data: ObjectData): ResourceRecord_Serialize => ({
  id,
  revision: "1",
  created_at: "1",
  updated_at: "1",
  trashed: false,
  draft: {
    title,
    pinned: false,
    related: [],
    content: { kind: "object", object: { version: 1, data, evidence: [] } },
  } as never,
});
const summary = (id: string, markdown: string): NoteSummary => ({
  id,
  revision: `r${markdown.length}`,
  title: markdown.match(/^# (.*)$/mu)?.[1] ?? "",
  preview: "",
  pinned: false,
  trashed: false,
  editable: true,
  created_at: "1",
  modified_at: "1",
  path: `${id}.md`,
});

function resources(call: ResourceCall_Deserialize): unknown {
  if (call.kind === "get") {
    const found = held.records.get(call.id);
    return found ? { kind: "record", record: found } : { kind: "error", error: "not_found" };
  }
  if (call.kind === "mutate") {
    const { intent, request_id } = call.command;
    if (intent.kind === "create") {
      const id = `object-${++made}`;
      const content = intent.draft.content as { kind: "object"; object: { data: ObjectData } };
      held.records.set(id, record(id, intent.draft.title, content.object.data));
      return { kind: "applied", request_id, applied_revision: "1", record: held.records.get(id) };
    }
    if (intent.kind === "replace") {
      const id = intent.id;
      const content = intent.draft.content as { kind: "object"; object: { data: ObjectData } };
      held.records.set(id, record(id, intent.draft.title, content.object.data));
      return { kind: "applied", request_id, applied_revision: "2", record: held.records.get(id) };
    }
  }
  return { kind: "acknowledged" };
}

function notes(call: NoteCall): NoteReply["response"] {
  if (call.kind === "list")
    return {
      kind: "page",
      items: [...held.notes].map(([id, text]) => summary(id, text)),
      next: null,
    };
  if (call.kind === "get") {
    const markdown = held.notes.get(call.id);
    return markdown === undefined
      ? { kind: "error", error: "not_found" }
      : { kind: "record", record: { summary: summary(call.id, markdown), markdown } };
  }
  if (call.kind === "create") {
    const id = `note-${++made}`;
    held.notes.set(id, call.markdown);
    return { kind: "applied", request_id: call.request_id, summary: summary(id, call.markdown) };
  }
  if (call.kind === "write") {
    held.notes.set(call.id, call.markdown);
    return {
      kind: "applied",
      request_id: call.request_id,
      summary: summary(call.id, call.markdown),
    };
  }
  return { kind: "done" };
}

const port = {
  add: vi.fn(async (kind: DeskElementKind, resource: string, at: DeskPlacement) => {
    const element = `el-${++made}`;
    held.things.set(element, { element, kind, resource, title: "", placement: null });
    held.placed.set(deskThingKey({ element }), at);
    return { ok: true } as const;
  }),
  remove: vi.fn(async (element: string) => {
    held.things.delete(element);
    held.placed.delete(deskThingKey({ element }));
    return { ok: true } as const;
  }),
};

const titleOf = (one: DeskElement) =>
  one.kind === "note"
    ? summary(one.resource, held.notes.get(one.resource) ?? "").title
    : (held.records.get(one.resource)?.draft.title ?? "");

function connect() {
  desks.connectPlacement(() => ({
    placement: (thing) => held.placed.get(deskThingKey(thing)),
    things: () =>
      [...held.things.values()].map((one) => ({
        ...one,
        title: titleOf(one),
        placement: held.placed.get(deskThingKey({ element: one.element })) ?? null,
      })),
    async place(changes) {
      for (const { thing, x, y } of changes) held.placed.set(deskThingKey(thing), { x, y });
      return { ok: true };
    },
    async tidy(list) {
      for (const thing of list) held.placed.delete(deskThingKey(thing));
      return { ok: true };
    },
    add: port.add,
    remove: port.remove,
  }));
}

/** A note, a checklist and a table the person already keeps on this desk. */
function put(kind: DeskElementKind, resource: string, at: DeskPlacement | null) {
  const element = `el-${kind}`;
  if (at) held.placed.set(deskThingKey({ element }), at);
  held.things.set(element, { element, kind, resource, title: "", placement: null });
}

function seed() {
  held.notes.set(
    "note-trip",
    "# Lisbon, first week of March\n\nFly in Thursday evening. Alfama for the first two nights, then Príncipe Real.\n\nAsk Marta about the fado place near Largo do Chafariz.",
  );
  held.records.set(
    "object-list",
    record("object-list", "Before we leave", {
      kind: "list",
      style: "todo",
      items: [
        { title: "Renew the passport", done: true },
        { title: "Book the airport transfer" },
        { title: "Order euros for the first day" },
      ],
    } as ObjectData),
  );
  held.records.set(
    "object-sheet",
    record("object-sheet", "Where to stay", {
      kind: "sheet",
      columns: [
        { label: "Place", kind: "text" },
        { label: "Area", kind: "text" },
        { label: "Per night", kind: "text" },
      ],
      rows: [
        { cells: ["Memmo Alfama", "Alfama", "€240"] },
        { cells: ["The Lumiares", "Bairro Alto", "€210"] },
        { cells: ["Casa do Príncipe", "Príncipe Real", "€165"] },
      ],
    } as ObjectData),
  );
}

const SEEDED = [
  ["note", "note-trip", { width: 320, height: 200 }],
  ["checklist", "object-list", { width: 304, height: 206 }],
  ["table", "object-sheet", { width: 448, height: 232 }],
] as const;

/** Each one put down as the tools would: in free room in view, one after another. */
async function lay() {
  for (const [kind, resource, size] of SEEDED) {
    put(kind, resource, homeDesk.spot(size));
    await expect.poll(() => stop(`e:el-${kind}`), { timeout: 10_000 }).not.toBeNull();
    if (kind === "note")
      await expect.poll(() => card("el-note")?.textContent ?? "").toContain("Alfama");
    await new Promise((done) => setTimeout(done, 700));
  }
}

function offerAgent(requests: AgentRequest[]) {
  native.agentCall.mockImplementation(async (intent) =>
    intent.kind === "read"
      ? {
          kind: "snapshot",
          snapshot: {
            desk: intent.desk,
            requests,
            elsewhere: [],
            running: 0,
            omitted: 0,
            unreadable: 0,
          },
        }
      : { kind: "applied" },
  );
}

beforeAll(async () => {
  motion.dispose();
  await showing();
});
beforeEach(async () => {
  native.searches = [];
  held.records.clear();
  held.notes.clear();
  held.things.clear();
  held.placed.clear();
  port.add.mockClear();
  port.remove.mockClear();
  native.resourceCall
    .mockReset()
    .mockImplementation(async (profile, call) => ({ profile, response: resources(call) }));
  native.noteCall
    .mockReset()
    .mockImplementation(async (profile, call) => ({ profile, response: notes(call) }));
  native.agentCall.mockReset().mockResolvedValue({ kind: "refused", refusal: "model" });
  const scene = deskScene(undefined, undefined, { space: "space-a" });
  native.deskCall.mockReset().mockImplementation(scene.call);
  const listed = await scene.call({ kind: "list", after: null, limit: 32 });
  assert(listed.kind === "listed" && listed.desks[0]);
  const summary = listed.desks[0];
  native.desk = {
    id: summary.id,
    summary,
    pages: [],
    pictures_dropped: false,
    held: 0,
    unreadable: 0,
    assets: [],
  };
  connect();
  document.documentElement.dataset.reduceMotion = "true";
});
afterEach(async () => {
  await deskAgents.connect(null);
  deskAgents.follow(null, null);
  desks.connectPlacement(null);
  homeDesk.setMode("move");
  preferences.dispose();
  delete document.documentElement.dataset.reduceMotion;
  uiCommands.dispose();
  favicons.dispose();
  surface.dispose();
  tabs.dispose();
  document.documentElement.dataset.theme = "dark";
});

let projection = 900;
function publishItems() {
  projection += 1;
  const all = TABS.map((tab) => ({ ...tab, projection_revision: revision(projection) }));
  const nodes: SidebarNodeView[] = all.map((tab) => ({
    id: tab.id,
    parent_id: null,
    section: tab.id === "home" ? "today" : "favorites",
    kind: { type: "tab", tab_id: tab.id },
  }));
  const items: ItemsState = {
    projection_revision: revision(projection),
    profile: { id: PROFILE, name: "Personal", kind: "default" },
    spaces: [spaceFixture("space-a", "Personal")],
    active_space_id: "space-a",
    nodes,
    tabs: all,
    active: "home",
    split_group: null,
    home: true,
  };
  emitNativeEvent("itemsChanged", items);
}

async function open() {
  await surface.init();
  await uiCommands.init();
  await tabs.init();
  await favicons.init();
  publishItems();
  return render(Shell);
}

const shots = "../../../../../target/desk-tools";
const settle = () => new Promise((done) => setTimeout(done, 900));
const snap = (name: string, theme: string, width: number) =>
  page.screenshot({ path: `${shots}/${name}-${theme}-${width}.png` });
const bar = () => page.getByRole("toolbar", { name: "Desk tools" });
const stop = (id: string) =>
  document.querySelector<HTMLElement>(`[data-canvas-stop="${CSS.escape(id)}"]`);
const card = (element: string) =>
  document.querySelector<HTMLElement>(`[data-element="${CSS.escape(element)}"]`);
const pick = (id: string, add = false) =>
  stop(id)!.dispatchEvent(new MouseEvent("click", { bubbles: true, shiftKey: add, detail: 1 }));
const picked = () =>
  [...document.querySelectorAll<HTMLElement>(".desk-picked")].map((node) => node.dataset.id);

const SIZES = [
  [1440, 900],
  [900, 700],
] as const;

for (const theme of ["dark", "light"])
  for (const [width, height] of SIZES)
    test(`the desk's tools, ${theme}, ${width}`, async () => {
      document.documentElement.dataset.theme = theme;
      document.documentElement.dataset.material = "none";
      await page.viewport(width, height);

      let screen = await open();
      await expect.element(bar()).toBeVisible();
      await settle();
      await snap("empty", theme, width);
      screen.unmount();

      native.searches = picturedWire(fixture.todayWire()).wires;
      offerAgent([cart()]);
      seed();
      screen = await open();
      await expect
        .poll(() => document.querySelectorAll(".home-canvas [data-canvas-stop]").length, {
          timeout: 10_000,
        })
        .toBeGreaterThan(2);
      const tools = () =>
        Array.from(bar().element().querySelectorAll("button[aria-keyshortcuts]"))
          .slice(0, 6)
          .map((button) => button.getBoundingClientRect().x);
      const before = tools();
      await lay();
      await settle();
      expect(tools()).toEqual(before);
      await snap("full", theme, width);

      homeDesk.setMode("select");
      pick("e:el-table");
      await expect.poll(picked).toEqual(["e:el-table"]);
      await expect.element(bar().getByText("1 selected")).toBeVisible();
      await settle();
      expect(tools()).toEqual(before);
      await snap("one", theme, width);

      const others = ["e:el-checklist", "e:el-note"].filter((id) => stop(id));
      if (!others.length)
        others.push(
          document.querySelector<HTMLElement>("[data-canvas-stop^='s:']")!.dataset.canvasStop!,
        );
      for (const id of others) pick(id, true);
      await expect.poll(() => picked().length).toBe(1 + others.length);
      await settle();
      await snap("several", theme, width);
      screen.unmount();
    });

const inView = (element: string) => {
  const box = card(element)?.getBoundingClientRect();
  const canvas = document.querySelector(".home-canvas")?.getBoundingClientRect();
  return (
    !!box &&
    !!canvas &&
    box.left >= canvas.left &&
    box.right <= canvas.right &&
    box.top >= canvas.top &&
    box.bottom <= canvas.bottom
  );
};

test.each(["loaded", "refused"] as const)(
  "the restart shows the table above the trail before and after its body is %s",
  async (outcome) => {
    await page.viewport(900, 700);
    native.searches = picturedWire(fixture.todayWire()).wires;
    seed();
    const desk = native.desk?.id;
    assert(desk);
    const call = native.deskCall.getMockImplementation();
    assert(call);
    const saved = await call({ kind: "contents", desk });
    assert(saved.kind === "contents");
    const placement = { x: 168, y: -248 };
    saved.contents.things = [
      {
        element: "restored-note",
        resource: "note-trip",
        kind: "note",
        title: "Lisbon",
        placement: { x: 0, y: 0 },
      },
      {
        element: "restored-table",
        resource: "object-sheet",
        kind: "table",
        title: "Where to stay",
        placement,
      },
    ];
    let publish = () => {};
    const contents = new Promise<typeof saved>((resolve) => {
      publish = () => resolve(saved);
    });
    native.deskCall.mockImplementation((intent) =>
      intent.kind === "contents" ? contents : call(intent),
    );
    let settleBody = () => {};
    const bodyReady = new Promise<void>((resolve) => {
      settleBody = resolve;
    });
    native.resourceCall.mockImplementation(async (profile, intent) => {
      if (intent.kind !== "get" || intent.id !== "object-sheet")
        return { profile, response: resources(intent) };
      await bodyReady;
      return {
        profile,
        response: outcome === "loaded" ? resources(intent) : { kind: "error", error: "not_found" },
      };
    });
    let loadNote = () => {};
    const noteReady = new Promise<void>((resolve) => {
      loadNote = resolve;
    });
    native.noteCall.mockImplementation(async (profile, intent) => {
      if (intent.kind === "get" && intent.id === "note-trip") await noteReady;
      return { profile, response: notes(intent) };
    });
    desks.connectPlacement(undefined);

    await open();
    await expect
      .poll(() => document.querySelectorAll(".home-canvas [data-canvas-stop]").length)
      .toBeGreaterThan(2);
    publish();
    const table = page.getByRole("article", { name: "Where to stay" });
    const tableTop = () => card("restored-table")?.getBoundingClientRect().top ?? -Infinity;
    const trailTop = () => stop("s:q-payments")?.getBoundingClientRect().top ?? -Infinity;
    const checkPlacement = async () => {
      await expect.poll(() => inView("restored-table")).toBe(true);
      const canvas = document.querySelector(".home-canvas");
      const node = card("restored-table")?.closest(".svelte-flow__node");
      assert(canvas && node);
      expect(tableTop() - canvas.getBoundingClientRect().top).toBeGreaterThanOrEqual(72);
      expect(tableTop()).toBeLessThan(trailTop());
      const position = new DOMMatrix(getComputedStyle(node).transform);
      expect({ x: position.m41, y: position.m42 }).toEqual(placement);
    };
    await expect.element(table).toBeVisible();
    await expect
      .poll(() => native.resourceCall)
      .toHaveBeenCalledWith(PROFILE, { kind: "get", id: "object-sheet" });
    await expect.element(table.getByRole("grid")).not.toBeInTheDocument();
    await expect.element(table.getByText("This couldn’t be shown.")).not.toBeInTheDocument();
    await checkPlacement();

    const beforeTable = tableTop();
    const beforeTrail = trailTop();
    loadNote();
    await expect.poll(trailTop).toBeGreaterThan(beforeTrail);
    expect(tableTop()).toBeCloseTo(beforeTable);
    await checkPlacement();

    settleBody();
    if (outcome === "loaded")
      await expect.element(table.getByRole("columnheader", { name: "Place" })).toBeVisible();
    else await expect.element(table.getByText("This couldn’t be shown.")).toBeVisible();
    await checkPlacement();
  },
);

test("on an empty desk the first note lands in view with its title ready to type", async () => {
  await page.viewport(1440, 900);
  await open();
  await expect.element(bar()).toBeVisible();
  await bar().getByRole("button", { name: "New note" }).click();
  await expect.poll(() => port.add.mock.calls.length).toBe(1);
  const [kind, resource] = port.add.mock.calls[0]!;
  expect(kind).toBe("note");
  expect(held.notes.get(resource)).toBe("# Untitled\n");
  const element = [...held.things.keys()][0]!;
  await expect.poll(() => inView(element), { timeout: 10_000 }).toBe(true);
  await expect
    .poll(() => card(element)?.contains(document.activeElement) ?? false, { timeout: 10_000 })
    .toBe(true);
  await userEvent.keyboard("{Escape}");
  await bar().getByRole("button", { name: "New table" }).click();
  await expect.poll(() => port.add.mock.calls.length).toBe(2);
  const table = [...held.things.values()].find((one) => one.kind === "table")!;
  await expect
    .poll(() => document.activeElement?.closest("[data-element]")?.getAttribute("data-element"))
    .toBe(table.element);
  expect(document.activeElement?.hasAttribute("data-cell")).toBe(true);
  await settle();
  await snap("first-note", "dark", 1440);
});

test("each new thing lands in free room in view, ready to type, and can be taken off again", async () => {
  await page.viewport(1440, 900);
  native.searches = picturedWire(fixture.todayWire()).wires;
  await open();
  await expect
    .poll(() => document.querySelectorAll(".home-canvas [data-canvas-stop]").length, {
      timeout: 10_000,
    })
    .toBeGreaterThan(2);

  await bar().getByRole("button", { name: "New checklist" }).click();
  await expect.poll(() => port.add.mock.calls.length).toBe(1);
  const [kind, resource, at] = port.add.mock.calls[0]!;
  expect(kind).toBe("checklist");
  expect(held.records.get(resource)?.draft.title).toBe("Checklist");
  expect(Number.isSafeInteger(at.x) && Number.isSafeInteger(at.y)).toBe(true);
  const element = [...held.things.keys()][0]!;
  await expect.poll(() => inView(element), { timeout: 10_000 }).toBe(true);
  await expect
    .poll(() => card(element)?.contains(document.activeElement) ?? false, { timeout: 10_000 })
    .toBe(true);
  await userEvent.keyboard("Renew the passport");
  await userEvent.keyboard("{Escape}");
  await settle();

  await bar().getByRole("button", { name: "New note" }).click();
  await expect.poll(() => port.add.mock.calls.length).toBe(2);
  const [, , second] = port.add.mock.calls[1]!;
  expect(second).not.toEqual(at);
  const note = [...held.things.values()].find((one) => one.kind === "note")!;
  await expect.poll(() => inView(note.element), { timeout: 10_000 }).toBe(true);
  await expect.poll(() => card(note.element)?.contains(document.activeElement) ?? false).toBe(true);
  await userEvent.keyboard("{Escape}");
  await settle();
  await snap("added", "dark", 1440);

  homeDesk.setMode("select");
  pick(`e:${note.element}`);
  await bar().getByRole("button", { name: "Take off the desk" }).click();
  await expect.poll(() => port.remove.mock.calls).toEqual([[note.element]]);
  await expect.poll(() => card(note.element)).toBeNull();
  expect(held.notes.has(note.resource)).toBe(true);
  expect(held.records.has(resource)).toBe(true);
  expect(port.add).toHaveBeenCalledTimes(2);
});
