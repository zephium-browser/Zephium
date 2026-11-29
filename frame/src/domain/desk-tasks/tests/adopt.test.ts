import { expect, it, vi } from "vitest";
import {
  commands,
  type WorkEnvironmentSnapshot,
  type ResourceRecord_Serialize as ResourceRecord,
  type NoteRecord,
} from "$shared/ipc/bindings";
import { emptyLegacy } from "../read";
import { adopt } from "../adopt";
import { DeskTasks } from "../index";
import { environmentSession } from "$domain/work-environment";

it("only removes owned blocks after matching live native contents, preserving unreadable blocks", async () => {
  const ids = [
    "empty",
    "generic",
    "wrong",
    "filled",
    "malformed",
    "foreign",
    "note",
    "other-note",
    "trashed-note",
  ];
  const snapshot: WorkEnvironmentSnapshot = {
    version: 1,
    id: "d",
    profile: "p",
    space: "s",
    title: "",
    lifecycle: "active",
    revision: "1",
    areas: [],
    elements: ids.map((id) => ({
      id,
      area: null,
      reference:
        id === "generic"
          ? { kind: "resource", resource: id }
          : {
              kind: "desk_resource",
              resource: id,
              resource_kind: id.endsWith("note") ? "note" : "checklist",
            },
    })),
    view: { revision: "1", x: 0, y: 0, zoom_milli: 1000, placements: [] },
  };
  vi.spyOn(commands, "resourceCall").mockImplementation(async (_profile, call) => {
    if (call.kind !== "get") throw new Error("unexpected write");
    const id = call.id;
    const record = {
      id: id === "wrong" ? "other" : id,
      trashed: false,
      draft: {
        content: {
          kind: "object",
          object: {
            data: {
              kind: "list",
              style: "todo",
              items: id === "malformed" ? null : id === "filled" ? [{ title: "Keep" }] : [],
            },
          },
        },
      },
    } as unknown as ResourceRecord;
    return { profile: id === "foreign" ? "other" : "p", response: { kind: "record", record } };
  });
  vi.spyOn(commands, "noteCall").mockImplementation(async (_profile, call) => {
    if (call.kind !== "get") throw new Error("unexpected note edit");
    const record = {
      summary: { id: call.id, trashed: call.id === "trashed-note" },
      markdown: call.id === "other-note" ? "# Keep" : "## \n",
    } as NoteRecord;
    return { profile: "p", response: { kind: "record", record } };
  });
  const plan = adopt(snapshot, await emptyLegacy(snapshot, new AbortController().signal));
  expect(plan.remove).toEqual(["empty", "generic", "note"]);
  expect(plan.groups[0]?.elements).toEqual([
    "wrong",
    "filled",
    "malformed",
    "foreign",
    "other-note",
    "trashed-note",
  ]);
});

it("resumes a partially assigned legacy group using the original native creation receipt", async () => {
  const scope = { profile: "profile", space: "space", desk: "legacy-desk" };
  const env = environmentSession(scope.profile, scope.space, scope.desk)!;
  env.snapshot = {
    version: 1,
    id: scope.desk,
    space: scope.space,
    profile: scope.profile,
    title: "Desk",
    lifecycle: "active",
    revision: "1",
    areas: [],
    elements: ["first", "second"].map((id) => ({
      id,
      area: null,
      reference: { kind: "link", url: "https://example.com/" + id, title: id },
    })),
    view: { revision: "1", x: 0, y: 0, zoom_milli: 1000, placements: [] },
  };
  let publish = () => {};
  vi.spyOn(env, "observeDesk").mockImplementation((read) => {
    publish = () => read(env.snapshot!);
    publish();
    return () => {};
  });
  let interrupted = false;
  const edit = vi.spyOn(env, "edit").mockImplementation(async (change) => {
    const current = env.snapshot!;
    if (change.kind === "create_area")
      current.areas.push({ id: "area", task: change.task, title: change.title });
    else if (change.kind === "assign_area") {
      if (change.element === "second" && !interrupted) {
        interrupted = true;
        return false;
      }
      current.elements.find((e) => e.id === change.element)!.area = change.area;
    } else throw new Error("unexpected edit");
    env.snapshot = { ...current, revision: String(Number(current.revision) + 1) };
    publish();
    return true;
  });
  const writes: string[] = [];
  const acknowledged: string[] = [];
  const record: ResourceRecord = {
    id: "task",
    revision: "1",
    created_at: "1",
    updated_at: "1",
    trashed: false,
    draft: {
      title: "Earlier on this desk",
      pinned: false,
      related: [],
      content: {
        kind: "task",
        status: "open",
        details: {},
        description: "",
        completed: false,
        due_date: null,
        origin: "user",
        assignee: "user",
      },
    },
  };
  vi.spyOn(commands, "resourceCall").mockImplementation(async (profile, call) => {
    if (call.kind === "get") return { profile, response: { kind: "record", record } };
    if (call.kind === "acknowledge") {
      acknowledged.push(call.request_id);
      return { profile, response: { kind: "acknowledged" } };
    }
    if (call.kind !== "mutate" || call.command.intent.kind !== "create")
      throw new Error("unexpected mutation");
    writes.push(call.command.request_id);
    return {
      profile,
      response: {
        kind: "applied",
        record,
        request_id: call.command.request_id,
        applied_revision: "1",
      },
    };
  });
  const store = new DeskTasks();
  try {
    store.follow(scope);
    await vi.waitFor(() => expect(interrupted).toBe(true));
    expect(acknowledged).toEqual([]);
    store.stop();
    store.follow(scope);
    await vi.waitFor(() => expect(acknowledged).toEqual(["desk-adopt-legacy-desk-earlier"]));
    expect(writes).toEqual([acknowledged[0], acknowledged[0]]);
    expect(edit.mock.calls.filter(([e]) => e.kind === "create_area")).toHaveLength(1);
    expect(env.snapshot!.elements.map((e) => e.area)).toEqual(["area", "area"]);
  } finally {
    store.stop();
    env.snapshot = null;
  }
});
