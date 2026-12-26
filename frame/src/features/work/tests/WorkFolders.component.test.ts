import "$styles/global.css";
import { expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page } from "vitest/browser";
import { WorkEnvironmentSession } from "$domain/work-environment";
import type { WorkCallV1, WorkEnvironmentSnapshot } from "$shared/ipc/bindings";
import WorkEnvironmentWorkspace from "../components/WorkEnvironmentWorkspace.svelte";
import { CanvasPlacing } from "../lib/workspace/placing.svelte";
const native = vi.hoisted(() => ({
  call: vi.fn(),
  admitFolder: vi.fn(),
  pickFolder: vi.fn(),
  reveal: vi.fn(),
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockComposerBindings } = await import("./composer-fixtures");
  return mockComposerBindings({
    workCall: native.call,
    workAdmitFolder: native.admitFolder,
    workPickFolder: native.pickFolder,
    workRevealPath: native.reveal,
  });
});

const profile = "00000000000000000000000001";
const space = "00000000000000000000000002";
function emptyWork(id = "00000000000000000000000003"): WorkEnvironmentSnapshot {
  return {
    version: 1,
    id,
    profile,
    space,
    title: "Files",
    lifecycle: "active",
    revision: "1",
    elements: [],
    areas: [],
    view: { revision: "1", x: 0, y: 0, zoom_milli: 1000, placements: [] },
  };
}

test("a Finder drop admits its folders, keeps quiet about the files beside them, and the card reveals where it lives", async () => {
  await page.viewport(1200, 800);
  let snapshot = emptyWork();
  native.admitFolder.mockClear();
  native.call.mockImplementation(async (_profile: string, call: WorkCallV1) => {
    if (call.kind !== "environment") throw new Error("Folders never start execution");
    const request = call.request;
    if (request.kind === "checkpoint") {
      snapshot = {
        ...snapshot,
        view: { ...request.view, revision: String(BigInt(request.expected) + 1n) },
      };
      return {
        version: 1,
        profile,
        reply: {
          kind: "environment",
          reply: {
            kind: "checkpointed",
            expected: request.expected,
            applied_view_revision: snapshot.view.revision,
            replayed: false,
            snapshot,
          },
        },
      };
    }
    if (request.kind === "command") {
      if (request.intent.kind === "edit" && request.intent.edit.kind === "add")
        snapshot = {
          ...snapshot,
          revision: String(snapshot.elements.length + 2),
          elements: [
            ...snapshot.elements,
            {
              id: `element-${snapshot.elements.length}`,
              area: null,
              reference: request.intent.edit.reference,
            },
          ],
        };
      return {
        version: 1,
        profile,
        reply: {
          kind: "environment",
          reply: {
            kind: "applied",
            command: request.command,
            applied_revision: snapshot.revision,
            applied_view_revision: snapshot.view.revision,
            replayed: false,
            snapshot,
          },
        },
      };
    }
    return {
      version: 1,
      profile,
      reply: { kind: "environment", reply: { kind: "snapshot", snapshot } },
    };
  });
  native.admitFolder.mockImplementation(async (_profile: string, path: string) =>
    path.endsWith(".pdf")
      ? { status: "ok", data: { kind: "refused", not_a_folder: true } }
      : { status: "ok", data: { kind: "admitted", path, name: "Papers" } },
  );
  native.reveal.mockResolvedValue({ status: "ok", data: true });
  const session = new WorkEnvironmentSession(profile, space);
  session.snapshot = snapshot;
  session.selected = snapshot.id;
  const screen = await render(WorkEnvironmentWorkspace, {
    session,
    tabs: [],
    spaceName: "Personal",
    aiEnabled: false,
    onopen: vi.fn(),
    onnewtab: vi.fn(),
  });
  const root = screen.container.querySelector(".environment") as HTMLElement;
  root.style.height = "720px";
  root.style.width = "1100px";
  window.dispatchEvent(
    new CustomEvent("zephium:work-paths-dropped", {
      detail: { paths: ["/Users/reader/Papers", "/Users/reader/Papers/notes.pdf"], x: 420, y: 300 },
    }),
  );
  await expect
    .poll(() => session.snapshot?.elements.map((element) => element.reference))
    .toEqual([{ kind: "folder", path: "/Users/reader/Papers", name: "Papers" }]);
  expect(native.admitFolder).toHaveBeenCalledTimes(2);
  // A file among the dropped paths is not a refusal: its path joins the request being written.
  expect(screen.container.textContent).not.toContain("This folder can’t be used");
  await expect.poll(() => session.composer).toBe("/Users/reader/Papers/notes.pdf");
  await expect
    .poll(() => screen.container.querySelectorAll(".work-drag-handle").length, {
      timeout: 5000,
    })
    .toBe(1);
  await screen.container.querySelector<HTMLElement>(".work-drag-handle")!.click();
  await screen.getByRole("button", { name: "Open", exact: true }).click();
  await screen.getByRole("button", { name: "Show in Folder", exact: true }).click();
  await expect.poll(() => native.reveal.mock.calls).toEqual([[profile, "/Users/reader/Papers"]]);
  await screen.unmount();
  session.dispose();
});

function canvas() {
  const session = new WorkEnvironmentSession(profile, space);
  session.snapshot = emptyWork();
  session.selected = session.snapshot.id;
  const edit = vi.spyOn(session, "edit").mockResolvedValue(true);
  const file = vi.fn();
  const placing = new CanvasPlacing({
    session: () => session,
    busy: () => false,
    at: () => null,
    spot: () => null,
    file,
  });
  const switchWork = () => {
    session.snapshot = emptyWork("00000000000000000000000004");
    session.selected = session.snapshot.id;
  };
  return { session, placing, file, edit, switchWork };
}

test("dropping the same file with spaces twice preserves the draft and adds one path", async () => {
  const { session } = canvas();
  const path = String.raw`C:\Users\Reader\Trip notes\itinerary (1).pdf`;
  const last = String.raw`C:\Users\Reader\more.pdf`;
  session.composer = "Review these files:\n";
  native.admitFolder.mockClear().mockResolvedValue({
    status: "ok",
    data: { kind: "refused", not_a_folder: true },
  });
  const screen = await render(WorkEnvironmentWorkspace, {
    session,
    tabs: [],
    spaceName: "Personal",
    aiEnabled: true,
    onopen: vi.fn(),
    onnewtab: vi.fn(),
  });
  try {
    window.dispatchEvent(
      new CustomEvent("zephium:work-paths-dropped", { detail: { paths: [path, path, last] } }),
    );
    await expect.poll(() => session.composer.endsWith(last)).toBe(true);
    expect(session.composer).toBe(`Review these files:\n${path} ${last}`);
  } finally {
    await screen.unmount();
    session.dispose();
  }
});

test("a folder chosen for a previous Work cannot become a card in the next one", async () => {
  const { session, placing, edit, switchWork } = canvas();
  const chosen = { status: "ok", data: { kind: "admitted", path: "/Papers", name: "Papers" } };
  native.pickFolder.mockResolvedValue(chosen);
  const first = placing.chooseFolder();
  switchWork();
  expect(await first).toBe(false);
  expect(edit).not.toHaveBeenCalled();
  // A fresh revision of the same Work is fine. The picker is usable again.
  const second = placing.chooseFolder();
  session.snapshot = { ...session.snapshot!, revision: "2" };
  expect(await second).toBe(true);
  expect(edit).toHaveBeenCalledTimes(1);
  session.dispose();
});

test("switching Work while flushing the canvas cancels a placement before the edit", async () => {
  const { session, placing, edit, switchWork } = canvas();
  const link = placing.addLink("https://example.com");
  switchWork();
  expect(await link).toBe(false);
  expect(edit).not.toHaveBeenCalled();
  session.dispose();
});

test.each(["switching projects", "unmounting"])(
  "%s ends a file drop, including the remaining paths",
  async (action) => {
    const { session, placing, file, switchWork } = canvas();
    native.admitFolder.mockClear().mockResolvedValue({
      status: "ok",
      data: { kind: "refused", not_a_folder: true },
    });
    const stop = placing.listen();
    try {
      window.dispatchEvent(
        new CustomEvent("zephium:work-paths-dropped", {
          detail: { paths: ["/a.pdf", "/b.pdf"] },
        }),
      );
      expect(placing.folderPending).toBe(true);
      if (action === "switching projects") switchWork();
      else stop();
      await expect.poll(() => placing.folderPending).toBe(false);
      expect(file).not.toHaveBeenCalled();
      expect(native.admitFolder.mock.calls).toEqual([[profile, "/a.pdf"]]);
    } finally {
      stop();
      session.dispose();
    }
  },
);
