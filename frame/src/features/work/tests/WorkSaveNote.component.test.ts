import "$styles/global.css";
import { expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page, userEvent } from "vitest/browser";
import { noteSession } from "$domain/notes";
import { WorkEnvironmentSession } from "$domain/work-environment";
import * as tools from "$session/tools.svelte";
import type { NoteCall, WorkCallV1, WorkRuntimeProjection } from "$shared/ipc/bindings";
import WorkEnvironmentWorkspace from "../components/WorkEnvironmentWorkspace.svelte";
import { documentMarkdown, WorkNotes } from "../lib/work-notes";

const native = vi.hoisted(() => ({
  work: vi.fn(),
  note: vi.fn(),
  resource: vi.fn(),
  modal: vi.fn(),
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockComposerBindings } = await import("./composer-fixtures");
  return mockComposerBindings({
    workCall: native.work,
    chromeModal: native.modal,
    noteCall: native.note,
    resourceCall: native.resource,
    sidebarSetHidden: async () => {},
    sidebarPeek: async () => {},
    sidebarSetWidth: async () => {},
  });
});

async function workspace(edit?: (state: WorkRuntimeProjection) => void) {
  await page.viewport(1200, 800);
  const { workSession } = await import("$domain/work");
  const { projection, snapshot } = await import("./environment-fixtures");
  const { notesTestServer } = await import("$shared/testing/notes/server");
  const { resourceTestServer } = await import("$shared/testing/resources/server");
  const notes = notesTestServer(snapshot.profile);
  native.modal.mockClear().mockResolvedValue(undefined);
  native.note.mockImplementation(notes.call);
  native.resource.mockImplementation(resourceTestServer(snapshot.profile).call);
  const state = structuredClone(projection);
  edit?.(state);
  native.work.mockImplementation(async (_profile: string, call: WorkCallV1) => {
    if (call.kind === "query" && call.request.query.kind === "projection")
      return {
        version: 1,
        profile: snapshot.profile,
        reply: { kind: "projection", projection: structuredClone(state) },
      };
    if (call.kind === "environment" && call.request.kind === "checkpoint") {
      const request = call.request;
      return {
        version: 1,
        profile: snapshot.profile,
        reply: {
          kind: "environment",
          reply: {
            kind: "checkpointed",
            expected: request.expected,
            applied_view_revision: String(BigInt(request.expected) + 1n),
            replayed: false,
            snapshot: {
              ...environment.snapshot!,
              view: { ...request.view, revision: String(BigInt(request.expected) + 1n) },
            },
          },
        },
      };
    }
    return { version: 1, profile: snapshot.profile, reply: { kind: "error", error: "not_found" } };
  });
  const environment = new WorkEnvironmentSession(snapshot.profile, snapshot.space);
  environment.snapshot = structuredClone(snapshot);
  environment.selected = snapshot.id;
  const objective = workSession(snapshot.profile)!;
  vi.spyOn(objective, "start").mockResolvedValue();
  vi.spyOn(objective, "open").mockImplementation(async (id: string) => {
    objective.projection = structuredClone(state);
    objective.selected = id;
    return true;
  });
  const screen = await render(WorkEnvironmentWorkspace, {
    session: environment,
    tabs: [],
    spaceName: "Personal",
    aiEnabled: true,
    onopen: vi.fn(),
    onnewtab: vi.fn(),
  });
  const root = screen.container.querySelector(".environment") as HTMLElement;
  root.style.height = "720px";
  root.style.width = "1100px";
  return {
    screen,
    environment,
    editor: noteSession(snapshot.profile, `environment:${snapshot.space}`)!,
    notes,
    async close() {
      await screen.unmount();
      environment.dispose();
      objective.dispose();
    },
  };
}

async function newNoteButton(screen: Awaited<ReturnType<typeof workspace>>["screen"]) {
  await screen.getByRole("button", { name: "Blocks", exact: true }).click();
  await page.getByRole("button", { name: /^Note/u }).click();
  const button = screen.getByRole("button", { name: "New note", exact: true });
  await expect.element(button).toBeEnabled();
  return button.element() as HTMLButtonElement;
}

function refuseOneWrite(notes: Awaited<ReturnType<typeof workspace>>["notes"]) {
  let refuse = true;
  native.note.mockImplementation((profile: string, call: NoteCall) => {
    if (refuse && call.kind === "write") {
      refuse = false;
      return Promise.resolve({ profile, response: { kind: "error", error: "unavailable" } });
    }
    return notes.call(profile, call);
  });
}

test.each(["Blocks", "Notes"])(
  "Back keeps %s open when a new note finishes saving",
  async (view) => {
    const { screen, environment, editor, notes, close } = await workspace();
    let release!: () => void;
    const pending = new Promise<void>((resolve) => {
      release = resolve;
    });
    try {
      const add = vi.spyOn(environment, "edit").mockResolvedValue(false);
      const button = await newNoteButton(screen);
      native.note.mockImplementation(async (profile: string, call: NoteCall) => {
        const result = await notes.call(profile, call);
        if (call.kind === "create") await pending;
        return result;
      });
      button.click();
      await expect.poll(() => notes.notes.size).toBe(1);
      screen.container.querySelector<HTMLButtonElement>(".note-panel .back")!.click();
      const note = page.getByRole("button", { name: /^Note/u });
      await expect.element(note).toBeVisible();
      if (view === "Notes") await note.click();

      release();
      expect(await editor.flush()).toBe(true);
      await new Promise(requestAnimationFrame);
      expect(editor.note?.id).toBeTruthy();
      expect(add).not.toHaveBeenCalled();
      const current =
        view === "Blocks" ? note : screen.getByRole("button", { name: "New note", exact: true });
      await expect.element(current).toBeEnabled();
    } finally {
      release();
      await close();
    }
  },
);

function picture() {
  const bytes = Uint8Array.from(
    atob(
      "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAAAAAA6fptVAAAACklEQVR4nGNgBAAAAwACS/Xd6gAAAABJRU5ErkJggg==",
    ),
    (c) => c.charCodeAt(0),
  );
  return new File([bytes], "private-name.png", { type: "image/png" });
}

function pasteFiles(target: HTMLElement, ...files: File[]) {
  const data = new DataTransfer();
  for (const file of files) data.items.add(file);
  data.setData("text/plain", "https://example.test/clipboard");
  const event = new Event("paste", { bubbles: true, cancelable: true });
  Object.defineProperty(event, "clipboardData", { value: data });
  target.dispatchEvent(event);
  return event.defaultPrevented;
}

async function focusCanvas(screen: Awaited<ReturnType<typeof workspace>>["screen"]) {
  const canvas = () => screen.container.querySelector<HTMLElement>(".work-canvas");
  await expect.poll(canvas, { timeout: 5000 }).not.toBeNull();
  canvas()!.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true }));
}

const pictureDialog = () =>
  page.getByRole("dialog", { name: "Save this picture in Notes and add it to this canvas?" });

test("an editor inside the canvas keeps a paste delivered to the window", async () => {
  const { screen, close } = await workspace();
  try {
    await focusCanvas(screen);
    const input = document.createElement("textarea");
    screen.container.querySelector(".work-canvas")!.append(input);
    input.focus();
    expect(document.activeElement).toBe(input);
    expect(pasteFiles(document.body, picture())).toBe(false);
    await expect.element(pictureDialog()).not.toBeInTheDocument();
  } finally {
    await close();
  }
});

test("pasting a picture waits for confirmation on the active canvas", async () => {
  const { screen, environment, notes, close } = await workspace();
  try {
    const add = vi.spyOn(environment, "edit").mockResolvedValue(false);
    const file = picture();
    expect(pasteFiles(document.body, file)).toBe(false);
    await focusCanvas(screen);
    const input = document.createElement("textarea");
    screen.container.append(input);
    expect(pasteFiles(input, file)).toBe(false);
    input.remove();
    expect(pasteFiles(document.body, file, picture())).toBe(false);
    expect(pasteFiles(document.body, new File(["text"], "plain.txt"))).toBe(false);
    expect(pasteFiles(document.body, file)).toBe(true);
    const preview = pictureDialog().getByRole("img", { name: "Image" });
    await expect.element(preview).toBeVisible();
    expect(preview.element().getAttribute("src")).toMatch(/^data:image\/png;base64,/u);
    expect(notes.notes.size).toBe(0);
    await userEvent.keyboard("{Escape}");
    await expect.element(pictureDialog()).not.toBeInTheDocument();
    await expect.poll(() => native.modal.mock.calls).toEqual([[true], [false]]);
    expect(notes.notes.size).toBe(0);
    expect(add).not.toHaveBeenCalled();
  } finally {
    await close();
  }
});

test("a rejected picture creates neither a file nor a link", async () => {
  const { screen, environment, notes, close } = await workspace();
  try {
    const add = vi.spyOn(environment, "edit").mockResolvedValue(false);
    await focusCanvas(screen);
    expect(pasteFiles(document.body, new File(["broken"], "bad.png", { type: "image/png" }))).toBe(
      true,
    );
    await expect.element(pictureDialog().getByRole("alert")).toBeVisible();
    await pictureDialog().getByRole("button", { name: "Close" }).click();
    expect(notes.notes.size).toBe(0);
    expect(add).not.toHaveBeenCalled();
  } finally {
    await close();
  }
});

test("a picture retry reuses the saved file after a lost reply", async () => {
  const { screen, environment, notes, close } = await workspace();
  try {
    vi.spyOn(environment, "flushView").mockResolvedValue(true);
    const add = vi.spyOn(environment, "edit").mockResolvedValue(true);
    let lost = false;
    native.note.mockImplementation(async (profile: string, call: NoteCall) => {
      const result = await notes.call(profile, call);
      if (call.kind !== "create" || lost) return result;
      lost = true;
      return { profile, response: { kind: "error", error: "outcome_unknown" } };
    });
    await focusCanvas(screen);
    expect(pasteFiles(document.body, picture())).toBe(true);
    const save = pictureDialog().getByRole("button", { name: "Save as note" });
    await expect.element(save).toBeVisible();
    (save.element() as HTMLButtonElement).click();
    (save.element() as HTMLButtonElement).click();
    await expect.element(pictureDialog().getByRole("alert")).toHaveTextContent("Check Notes");
    expect(notes.notes.size).toBe(1);
    expect(add).not.toHaveBeenCalled();
    const [id] = notes.notes.keys();
    await save.click();
    await expect.element(pictureDialog()).not.toBeInTheDocument();
    expect(notes.notes.size).toBe(1);
    expect(add).toHaveBeenCalledTimes(1);
    expect(add.mock.calls[0]?.[0]).toMatchObject({
      kind: "add",
      reference: { kind: "resource", resource: id },
    });
  } finally {
    await close();
  }
});

test("a picture whose placement failed can be added without writing the note again", async () => {
  const { screen, environment, notes, close } = await workspace();
  try {
    vi.spyOn(environment, "flushView").mockResolvedValue(true);
    const add = vi.spyOn(environment, "edit").mockResolvedValueOnce(false).mockResolvedValue(true);
    await focusCanvas(screen);
    expect(pasteFiles(document.body, picture())).toBe(true);
    await pictureDialog().getByRole("button", { name: "Save as note" }).click();
    await expect.element(pictureDialog().getByRole("alert")).toHaveTextContent("Saved in Notes");
    const [saved] = [...notes.notes.values()];
    expect(saved?.markdown).toMatch(
      /^# Image\n\n!\[\]\(data:image\/png;base64,[A-Za-z0-9+/=]+\)\n$/u,
    );
    await pictureDialog().getByRole("button", { name: "Add to canvas" }).click();
    await expect.element(pictureDialog()).not.toBeInTheDocument();
    expect(notes.notes.size).toBe(1);
    expect(add).toHaveBeenCalledTimes(2);
    for (const [command] of add.mock.calls)
      expect(command).toMatchObject({
        kind: "add",
        reference: { kind: "resource", resource: saved?.summary.id },
      });
  } finally {
    await close();
  }
});

test("a picture saved after leaving the canvas cannot place a card in another Work", async () => {
  const { screen, environment, notes, editor, close } = await workspace();
  let release!: () => void;
  const pending = new Promise<void>((resolve) => {
    release = resolve;
  });
  try {
    const add = vi.spyOn(environment, "edit").mockResolvedValue(false);
    native.note.mockImplementation(async (profile: string, call: NoteCall) => {
      const result = await notes.call(profile, call);
      if (call.kind === "create") await pending;
      return result;
    });
    await focusCanvas(screen);
    expect(pasteFiles(document.body, picture())).toBe(true);
    await pictureDialog().getByRole("button", { name: "Save as note" }).click();
    await expect.poll(() => notes.notes.size).toBe(1);
    environment.snapshot = null;
    await expect.element(pictureDialog()).not.toBeInTheDocument();
    release();
    expect(await editor.flush()).toBe(true);
    await new Promise(requestAnimationFrame);
    expect(add).not.toHaveBeenCalled();
  } finally {
    release();
    await close();
  }
});

test("New note cannot place an older note when leaving its editor needs a retry", async () => {
  const { screen, environment, editor, notes, close } = await workspace();
  try {
    const previous = notes.seed("# Previous");
    await editor.open(previous.id);
    const add = vi.spyOn(environment, "edit").mockResolvedValue(false);
    const button = await newNoteButton(screen);
    refuseOneWrite(notes);
    editor.edit("# Previous\n\nStill mine.");
    button.click();
    await expect
      .element(screen.getByText("Couldn’t confirm the save. Check Notes before trying again."))
      .toBeVisible();
    expect(add).not.toHaveBeenCalled();
    expect(editor.note?.id).toBe(previous.id);
    expect(notes.writes()).toHaveLength(0);

    expect(await editor.flush()).toBe(true);
    expect(notes.notes.get(previous.id)?.markdown).toContain("Still mine.");
    button.click();
    await expect.poll(() => add.mock.calls.length).toBe(1);
    expect(editor.note?.id).toBeTruthy();
    expect(editor.note?.id).not.toBe(previous.id);
    expect(add.mock.calls[0]?.[0]).toMatchObject({
      kind: "add",
      reference: { kind: "resource", resource: editor.note!.id },
    });
  } finally {
    await close();
  }
});

test("a retried New note places the original file if the first reply went missing", async () => {
  const { screen, environment, editor, notes, close } = await workspace();
  try {
    const add = vi.spyOn(environment, "edit").mockResolvedValue(false);
    const button = await newNoteButton(screen);
    let lost = false;
    native.note.mockImplementation(async (profile: string, call: NoteCall) => {
      const result = await notes.call(profile, call);
      if (call.kind !== "create" || lost) return result;
      lost = true;
      return { profile, response: { kind: "error", error: "outcome_unknown" } };
    });
    button.click();
    button.click();
    await expect
      .element(screen.getByText("Couldn’t confirm the save. Check Notes before trying again."))
      .toBeVisible();
    expect(add).not.toHaveBeenCalled();
    // A background retry gets the receipt before the user tries again.
    expect(await editor.flush()).toBe(true);
    const id = editor.note?.id;
    expect(id).toBeTruthy();
    button.click();
    await expect.poll(() => add.mock.calls.length).toBe(1);
    expect(add.mock.calls[0]?.[0]).toMatchObject({
      kind: "add",
      reference: { kind: "resource", resource: id },
    });
    expect(notes.notes.size).toBe(1);
  } finally {
    await close();
  }
});

test("Save as note cannot claim an existing editor with the same text after a refused write", async () => {
  const { editor, notes, close } = await workspace();
  try {
    const existing = notes.seed("# Earlier");
    await editor.open(existing.id);
    const markdown = "# New result\n";
    editor.edit(markdown);
    refuseOneWrite(notes);
    const results = new WorkNotes();
    expect(await results.save("answer", markdown, editor)).toBeNull();
    expect(results.failed).toBe(true);
    expect(results.note("answer")).toBeUndefined();
    const id = await results.save("answer", markdown, editor);
    expect(id).toBeTruthy();
    expect(id).not.toBe(existing.id);
    expect(notes.writes().filter((call) => call.kind === "create")).toHaveLength(1);
  } finally {
    await close();
  }
});

test("a document result is saved as a note only when asked, and then opens it", async () => {
  const { screen, notes, close } = await workspace();
  const cover = () => screen.container.querySelector<HTMLElement>('[data-card-id="result-card"]');
  await expect.poll(cover, { timeout: 5000 }).not.toBeNull();
  // The line offers the same action beside the agent's follow-ups, for a document.
  const next = screen.getByRole("button", { name: "Next", exact: true });
  await expect.element(next).toBeVisible();
  expect(notes.calls.some((call) => call.kind === "create")).toBe(false);
  // A reviewed plan's result opens in the lift, where it is read and kept.
  cover()!.dispatchEvent(new MouseEvent("click", { bubbles: true }));
  cover()!.dispatchEvent(new MouseEvent("click", { bubbles: true }));
  const lift = screen.getByRole("dialog", { name: "Dependency findings" });
  await expect.element(lift).toBeVisible();
  await screen.getByRole("button", { name: "Save as note", exact: true }).click();
  await expect
    .element(screen.getByRole("button", { name: "Open note", exact: true }))
    .toBeVisible();
  const created = notes.calls.filter((call) => call.kind === "create");
  expect(created).toHaveLength(1);
  expect(created[0]).toMatchObject({
    kind: "create",
    markdown: "# Dependency findings\n\nReviewed findings\n",
  });
  // Written up, the line's offer is gone.
  await expect.element(next).not.toBeInTheDocument();
  await screen.getByRole("button", { name: "Open note", exact: true }).click();
  await expect.element(lift).not.toBeInTheDocument();
  // The note opens in the sidebar's Notes, beside the canvas.
  expect(tools.activeTool()).toBe("notes");
  tools.close();
  await close();
});

test("the line writes a document up from its row, and offers nothing for any other result", async () => {
  const first = await workspace();
  await first.screen.getByRole("button", { name: "Next", exact: true }).click();
  const row = first.screen.getByRole("button", { name: "Write this up as a note", exact: true });
  await expect.element(row).toBeVisible();
  await row.click();
  await expect
    .poll(() => first.notes.calls.filter((call) => call.kind === "create").length)
    .toBe(1);
  await expect
    .element(first.screen.getByRole("button", { name: "Next", exact: true }))
    .not.toBeInTheDocument();
  await first.close();

  const table = await workspace((state) => {
    const run = state.executions[0]!;
    run.user_artifacts = [];
    run.artifacts[0]!.data = { kind: "table", columns: ["Name"], rows: [["One"]] };
  });
  await expect.poll(() => table.screen.container.querySelector(".agent-line")).not.toBeNull();
  expect(table.screen.container.textContent).not.toContain("Next");
  expect(table.screen.container.textContent).not.toContain("Write this up as a note");
  await table.close();
});

test("an answer lifts as a reading page and is saved as its own Markdown under its title", async () => {
  const markdown = "Pin the lockfile first.\n\n## Why\n\n- `cargo update` moves every crate\n";
  const { screen, notes, close } = await workspace((state) => {
    state.executions[0]!.artifacts[0]!.data = { kind: "answer", markdown };
    state.executions[0]!.user_artifacts = [];
  });
  const cover = () => screen.container.querySelector<HTMLElement>('[data-card-id="result-card"]');
  await expect.poll(cover, { timeout: 5000 }).not.toBeNull();
  // A reviewed plan's result opens in the lift, where it is read and kept.
  cover()!.dispatchEvent(new MouseEvent("click", { bubbles: true }));
  cover()!.dispatchEvent(new MouseEvent("click", { bubbles: true }));
  const lift = screen.getByRole("dialog", { name: "Dependency findings" });
  await expect.element(lift).toBeVisible();
  // The header says what it is and what it answers; the page reads whole.
  await expect.poll(() => lift.element().querySelector(".lift-header")).not.toBeNull();
  const header = lift.element().querySelector(".lift-header")!;
  expect(header.querySelector(".kind")?.textContent).toBe("Answer");
  expect(header.querySelector(".meta")).toBeNull();
  expect(header.querySelector(".glyph")).toBeNull();
  const reading = lift.element().querySelector<HTMLElement>(".reading .answer.page")!;
  await expect.poll(() => reading.querySelector("h3")?.textContent).toBe("Why");
  expect(reading.querySelector("code")?.textContent).toBe("cargo update");
  expect(getComputedStyle(reading.parentElement!).maxInlineSize).toBe("640px");
  const copy = vi.spyOn(navigator.clipboard, "writeText").mockResolvedValue();
  await screen.getByRole("button", { name: "Copy", exact: true }).click();
  expect(copy).toHaveBeenCalledExactlyOnceWith(markdown);
  copy.mockRestore();
  await screen.getByRole("button", { name: "Save as note", exact: true }).click();
  await expect
    .element(screen.getByRole("button", { name: "Open note", exact: true }))
    .toBeVisible();
  const created = notes.calls.filter((call) => call.kind === "create");
  expect(created).toHaveLength(1);
  expect(created[0]).toMatchObject({
    kind: "create",
    markdown: `# Dependency findings\n\n${markdown.trim()}\n`,
  });
  await close();
});

test("a formatted document becomes Markdown under its title", () => {
  const markdown = documentMarkdown({
    key: "k",
    title: "Weekend in Lisbon",
    reviewLabel: "",
    evidence: [],
    content: {
      kind: "document",
      paragraphs: [],
      formatted: {
        version: 1,
        document: {
          type: "doc",
          content: [
            {
              type: "heading",
              attrs: { level: 1 },
              content: [{ type: "text", text: "Weekend in Lisbon" }],
            },
            {
              type: "paragraph",
              content: [
                { type: "text", text: "Stay in " },
                { type: "text", text: "Alfama", marks: [{ type: "bold" }] },
                { type: "text", text: ", see " },
                {
                  type: "text",
                  text: "the tram",
                  marks: [{ type: "link", attrs: { href: "https://carris.pt/28" } }],
                },
              ],
            },
            {
              type: "orderedList",
              attrs: { start: 1 },
              content: [
                {
                  type: "listItem",
                  content: [
                    { type: "paragraph", content: [{ type: "text", text: "Book *early*" }] },
                  ],
                },
                {
                  type: "listItem",
                  content: [{ type: "paragraph", content: [{ type: "text", text: "Walk" }] }],
                },
              ],
            },
          ],
        },
      },
    },
  });
  expect(markdown).toBe(
    "# Weekend in Lisbon\n\nStay in **Alfama**, see [the tram](https://carris.pt/28)\n\n1. Book \\*early\\*\n2. Walk\n",
  );
});
