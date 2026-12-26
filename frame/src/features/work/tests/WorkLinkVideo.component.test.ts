import "$styles/global.css";
import { expect, test, vi } from "vitest";
import { tick } from "svelte";
import { render } from "vitest-browser-svelte";
import { page, userEvent } from "vitest/browser";
import { WorkEnvironmentSession } from "$domain/work-environment";
import type { WorkCallV1, WorkEnvironmentSnapshot } from "$shared/ipc/bindings";
import WorkEnvironmentWorkspace from "../components/WorkEnvironmentWorkspace.svelte";

const native = vi.hoisted(() => ({
  call: vi.fn(),
  admit: vi.fn(),
  resource: vi.fn(),
  paneShow: vi.fn(),
  settle: vi.fn(),
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockComposerBindings } = await import("./composer-fixtures");
  return mockComposerBindings({
    faviconProbe: async () => true,
    workCall: native.call,
    mediaAdmitRemote: native.admit,
    linkDescribe: async () => ({ status: "ok" as const, data: true }),
    resourceCall: native.resource,
    workPaneShow: native.paneShow,
    workPaneHide: vi.fn(),
    workPaneSetRect: vi.fn(),
  });
});
vi.mock("$domain/operations", () => ({ settle: native.settle }));
// The admitted thumbnail as a picture the test page can draw.
const PIXEL =
  "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII=";
vi.mock("$domain/resources", async (original) => ({
  ...(await original<typeof import("$domain/resources")>()),
  mediaUrl: (_profile: string, digest: string) => `${PIXEL}#${digest}`,
}));

const profile = "00000000000000000000000001";
const video = "https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=42";

/** The admitted thumbnail's record, as the resource store answers for it. */
const thumbnailRecord = {
  kind: "record",
  record: {
    id: "thumbnail",
    revision: "1",
    created_at: "0",
    updated_at: "0",
    trashed: false,
    draft: {
      title: "hqdefault.jpg",
      pinned: false,
      related: [],
      content: {
        kind: "media",
        asset: {
          version: 1,
          kind: "image",
          mime: "image/jpeg",
          bytes: 4096,
          digest: "e".repeat(64),
          name: "hqdefault.jpg",
          origin: {
            kind: "fetched",
            url: "https://i.ytimg.com/vi/dQw4w9WgXcQ/hqdefault.jpg",
            observed_at: "2026-09-24",
          },
        },
      },
    },
  },
};

async function workspace(pictured: boolean, library: { id: string; title: string }[] = []) {
  await page.viewport(1200, 800);
  const snapshot: WorkEnvironmentSnapshot = {
    version: 1,
    profile,
    id: "00000000000000000000000003",
    space: "00000000000000000000000002",
    title: "Videos",
    revision: "1",
    lifecycle: "active",
    areas: [],
    view: {
      revision: "1",
      x: 0,
      y: 0,
      zoom_milli: 1000,
      placements: [{ element: "link", x: 80, y: 80, width: 248, height: 120 }],
    },
    elements: [
      { id: "link", area: null, reference: { kind: "link", url: video, title: "youtube.com" } },
      ...(pictured
        ? [
            {
              id: "picture",
              area: null,
              reference: { kind: "resource" as const, resource: "thumbnail" },
            },
          ]
        : []),
    ],
    ...(pictured
      ? {
          relations: [
            {
              id: "uses",
              from: "link",
              to: "picture",
              kind: "uses" as const,
              origin: { kind: "user" as const },
            },
          ],
        }
      : {}),
  };
  const environment = new WorkEnvironmentSession(profile, snapshot.space);
  environment.snapshot = snapshot;
  environment.selected = snapshot.id;
  native.call.mockImplementation(async (_profile: string, _call: WorkCallV1) => ({
    version: 1,
    profile,
    reply: { kind: "environment", reply: { kind: "snapshot", snapshot: environment.snapshot! } },
  }));
  native.resource.mockImplementation(async (_profile: string, call: { kind: string }) => ({
    profile,
    response: call.kind === "get" ? thumbnailRecord : { kind: "page", items: library, next: null },
  }));
  native.admit.mockImplementation(
    async (_profile: string, _environment: string, element: string) => {
      const current = environment.snapshot!;
      environment.snapshot = {
        ...current,
        revision: String(BigInt(current.revision) + 1n),
        elements: [
          ...current.elements,
          { id: "picture", area: null, reference: { kind: "resource", resource: "thumbnail" } },
        ],
        relations: [
          { id: "uses", from: element, to: "picture", kind: "uses", origin: { kind: "user" } },
        ],
      };
      return { status: "ok", data: { kind: "admitted", element: "picture" } };
    },
  );
  native.paneShow.mockResolvedValue({ accepted: true, operation_id: "0000000000000001" });
  native.settle.mockResolvedValue({ outcome: "applied", disposition: null });
  const screen = await render(WorkEnvironmentWorkspace, {
    session: environment,
    tabs: [],
    spaceName: "Personal",
    aiEnabled: false,
    onopen: vi.fn(),
    onnewtab: vi.fn(),
  });
  const root = screen.container.querySelector(".environment") as HTMLElement;
  root.style.height = "720px";
  root.style.width = "1100px";
  return { screen, environment };
}

// The thumbnail is the video's poster, never a media card of its own.
// The picture waits on a notes lookup before its media read.
const posterOf = (container: HTMLElement) =>
  container.querySelector<HTMLImageElement>(".media.video img")?.getAttribute("src") ?? "";

function paste(target: HTMLElement, text: string, file?: File) {
  const clipboardData = new DataTransfer();
  if (file) clipboardData.items.add(file);
  clipboardData.setData("text/plain", text);
  const event = new ClipboardEvent("paste", { bubbles: true, cancelable: true, clipboardData });
  target.dispatchEvent(event);
  return event.defaultPrevented;
}

test("reconciling a pasted link removes the warning when the card arrives", async () => {
  const { screen, environment } = await workspace(true);
  try {
    await expect.poll(() => posterOf(screen.container), { timeout: 5000 }).not.toBe("");
    vi.spyOn(environment, "flushView").mockResolvedValue(true);
    const commands: string[] = [];
    const other = native.call.getMockImplementation()!;
    native.call.mockImplementation(async (id: string, call: WorkCallV1) => {
      if (call.kind !== "environment" || call.request.kind !== "command") return other(id, call);
      const { command, intent } = call.request;
      if (intent.kind !== "edit" || intent.edit.kind !== "add") return other(id, call);
      commands.push(command);
      if (commands.length === 1) throw new Error("reply lost");
      const current = environment.snapshot!;
      return {
        version: 1,
        profile,
        reply: {
          kind: "environment",
          reply: {
            kind: "applied",
            command,
            replayed: true,
            applied_revision: "2",
            applied_view_revision: current.view.revision,
            snapshot: {
              ...current,
              revision: "2",
              elements: [
                ...current.elements,
                { id: "read", area: null, reference: intent.edit.reference },
              ],
            },
          },
        },
      };
    });
    const canvas = screen.container.querySelector<HTMLElement>(".work-canvas")!;
    canvas.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true }));
    expect(paste(document.body, "https://example.test/guide")).toBe(true);
    await expect.poll(() => commands.length).toBe(1);
    await screen.getByRole("button", { name: "Refresh current state" }).click();
    await expect.poll(() => environment.snapshot?.elements.at(-1)?.id).toBe("read");
    expect(commands).toHaveLength(2);
    expect(commands[1]).toBe(commands[0]);
    const refused = screen.getByText("That link could not be added.");
    expect(refused.query()).toBeNull();
    const current = environment.snapshot!;
    environment.snapshot = {
      ...current,
      elements: current.elements.filter((item) => item.id !== "read"),
    };
    await tick();
    expect(refused.query()).toBeNull();
  } finally {
    await screen.unmount();
    environment.dispose();
  }
});

test("only a single link pasted onto the active canvas asks Work to add a card", async () => {
  const { screen, environment } = await workspace(true);
  try {
    await expect.poll(() => posterOf(screen.container), { timeout: 5000 }).not.toBe("");
    const canvas = screen.container.querySelector<HTMLElement>(".work-canvas")!;
    vi.spyOn(environment, "flushView").mockResolvedValue(true);
    const edit = vi.spyOn(environment, "edit").mockResolvedValue(false);
    const url = "https://youtu.be/FgzyLoSkL5k";
    expect(paste(document.body, url)).toBe(false);
    canvas.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true }));
    const editor = document.createElement("textarea");
    canvas.append(editor);
    editor.focus();
    expect(paste(editor, url)).toBe(false);
    expect(paste(document.body, url)).toBe(false);
    editor.remove();
    expect(paste(document.body, url, new File(["text"], "note.txt"))).toBe(false);
    for (const other of [
      "plain text",
      "file:///example",
      "https://",
      "https://user@example.com/",
      `${url}#fragment`,
      `${url}\n${url}`,
      `${url}/${"a".repeat(4096)}`,
      `https://${"example.".repeat(65)}org/`,
    ]) {
      expect(paste(document.body, other)).toBe(false);
    }
    expect(edit).not.toHaveBeenCalled();
    expect(paste(document.body, ` ${url}\n`)).toBe(true);
    await expect
      .poll(() => edit.mock.calls)
      .toEqual([
        [{ kind: "add", area: null, reference: { kind: "link", url, title: "youtu.be" } }],
      ]);
    const refused = screen.getByText("That link could not be added.");
    await expect.element(refused).toBeVisible();
    expect(screen.container.querySelectorAll(".media.video")).toHaveLength(1);
    environment.snapshot = { ...environment.snapshot!, id: "00000000000000000000000005" };
    await expect.poll(() => refused.query()).toBeNull();
  } finally {
    await screen.unmount();
    environment.dispose();
  }
});

test("a video link draws its admitted thumbnail as its poster and opens its page", async () => {
  native.admit.mockClear();
  const { screen, environment } = await workspace(true);
  await expect
    .poll(() => posterOf(screen.container), { timeout: 5000 })
    .toBe(`${PIXEL}#${"e".repeat(64)}`);
  expect(screen.container.textContent).not.toContain("hqdefault.jpg");
  // One picture is enough: a pictured link asks for nothing more.
  expect(native.admit).not.toHaveBeenCalled();
  // A click opens its page like any link: nothing plays in the canvas.
  (screen.container.querySelector(".media.video button") as HTMLElement).click();
  await expect.poll(() => native.paneShow.mock.calls.length).toBeGreaterThan(0);
  expect(screen.container.querySelector("iframe")).toBeNull();
  await screen.unmount();
  environment.dispose();
});

test("a pasted video link asks for the poster its video host serves, once, and draws it", async () => {
  native.admit.mockClear();
  const { screen, environment } = await workspace(false);
  await expect.poll(() => native.admit.mock.calls.length, { timeout: 5000 }).toBe(1);
  expect(native.admit.mock.calls[0]!.slice(1)).toEqual([
    "00000000000000000000000003",
    "link",
    "https://i.ytimg.com/vi/dQw4w9WgXcQ/hqdefault.jpg",
  ]);
  await expect
    .poll(() => posterOf(screen.container), { timeout: 5000 })
    .toBe(`${PIXEL}#${"e".repeat(64)}`);
  // A pasted link is stored with its host for a name: the card says what it is instead.
  expect(screen.container.querySelector(".media.video figcaption")?.textContent).toContain(
    "YouTube video",
  );
  await new Promise((settled) => setTimeout(settled, 300));
  expect(native.admit).toHaveBeenCalledTimes(1);
  await screen.unmount();
  environment.dispose();
});

test("a refused picture stays selected for another attempt", async () => {
  const { screen, environment } = await workspace(true, [{ id: "cover", title: "cover.png" }]);
  try {
    const edit = vi
      .spyOn(environment, "edit")
      .mockResolvedValueOnce(false)
      .mockResolvedValueOnce(true);
    const add = screen.getByRole("button", { name: "Add to canvas", exact: true }).first();
    await add.click();
    await page.getByRole("button", { name: "Images", exact: true }).click();
    const image = page.getByRole("checkbox", { name: /cover\.png/u });
    await image.click();
    const confirm = page.getByRole("button", { name: "Add to Work (1)" });
    await confirm.click();
    await expect.poll(() => edit.mock.calls.length).toBe(1);
    expect(add.element().getAttribute("aria-expanded")).toBe("true");
    await expect.element(image).toBeChecked();
    await confirm.click();
    await expect.element(add).toHaveAttribute("aria-expanded", "false");
    expect(edit).toHaveBeenCalledTimes(2);
  } finally {
    await screen.unmount();
    environment.dispose();
  }
});

test.each([
  ["docs.example.test/notes", "https://docs.example.test/notes", "Enter"],
  ["localhost:3000", "https://localhost:3000/", "Add"],
  ["example.test/with spaces", "https://example.test/with%20spaces", "Enter"],
] as const)("the link form submits %s with %s via %s", async (input, url, action) => {
  const { screen, environment } = await workspace(true);
  try {
    vi.spyOn(environment, "flushView").mockResolvedValue(true);
    const edit = vi.spyOn(environment, "edit").mockResolvedValue(false);
    await screen.getByRole("button", { name: "Add to canvas", exact: true }).first().click();
    await page.getByRole("button", { name: "Links", exact: true }).click();
    const field = page.getByPlaceholder("Paste a link");
    await field.fill(input);
    if (action === "Enter") await userEvent.keyboard("{Enter}");
    else await page.getByRole("button", { name: "Add", exact: true }).click();
    await expect.poll(() => edit.mock.calls.length).toBe(1);
    expect(edit.mock.calls[0]![0]).toMatchObject({ kind: "add", reference: { kind: "link", url } });
    // The address stays editable if the canvas refuses the card.
    await expect.element(field).toHaveValue(input);
    await expect.element(page.getByText("That link could not be added.")).toBeVisible();
  } finally {
    await screen.unmount();
    environment.dispose();
  }
});

test("the link form reports invalid input before sending a canvas edit", async () => {
  const { screen, environment } = await workspace(true);
  try {
    vi.spyOn(environment, "flushView").mockResolvedValue(true);
    const edit = vi.spyOn(environment, "edit").mockResolvedValue(false);
    await screen.getByRole("button", { name: "Add to canvas", exact: true }).first().click();
    await page.getByRole("button", { name: "Links", exact: true }).click();
    const field = page.getByPlaceholder("Paste a link");
    const error = page.getByText("That link could not be added.");
    const limit = "https://example.com/".padEnd(4096, "a");
    for (const input of [
      "not a url",
      "https://not%20a%20url",
      "example.com:90000",
      "mailto:reader@example.com",
      "http://example.com/",
      "https://example.com/#section",
      limit + "a",
    ]) {
      await field.fill(input);
      await expect.element(error).not.toBeInTheDocument();
      await userEvent.keyboard("{Enter}");
      await expect.element(error).toBeVisible();
      await expect.element(field).toHaveValue(input);
      expect(edit).not.toHaveBeenCalled();
    }
    await field.fill(limit);
    await userEvent.keyboard("{Enter}");
    await expect.poll(() => edit.mock.calls.length).toBe(1);
    expect(edit.mock.calls[0]![0]).toMatchObject({ reference: { url: limit } });
  } finally {
    await screen.unmount();
    environment.dispose();
  }
});

test.each(["unchanged", "folders", "reopened", "toolbar"])(
  "a link finishing closes only its own form (%s)",
  async (next) => {
    const { screen, environment } = await workspace(true);
    try {
      let finish!: (placed: boolean) => void;
      vi.spyOn(environment, "flushView").mockResolvedValue(true);
      const edit = vi
        .spyOn(environment, "edit")
        .mockImplementationOnce(() => new Promise<boolean>((resolve) => (finish = resolve)));
      const add = screen.getByRole("button", { name: "Add to canvas", exact: true }).first();
      await add.click();
      await page.getByRole("button", { name: "Links", exact: true }).click();
      const link = page.getByPlaceholder("Paste a link");
      await link.fill("https://example.com/notes");
      await page.getByRole("button", { name: "Add", exact: true }).click();
      await expect.poll(() => edit.mock.calls.length).toBe(1);
      const folder = page.getByPlaceholder("Paste a folder path");
      if (next === "folders") {
        await page.getByRole("button", { name: "Folders", exact: true }).click();
        await folder.fill("Project notes");
      } else if (next === "toolbar") {
        const previous = link.element();
        await screen.rerender({ aiEnabled: true });
        await expect.poll(() => previous.isConnected).toBe(false);
      } else if (next === "reopened") {
        await add.click();
        await expect.element(link).not.toBeInTheDocument();
        await add.click();
      }
      const newLink = next === "reopened" || next === "toolbar";
      if (newLink) await link.fill("https://example.com/next");
      finish(true);
      await new Promise((done) => requestAnimationFrame(done));
      expect(add.element().getAttribute("aria-expanded")).toBe(String(next !== "unchanged"));
      if (next === "folders") await expect.element(folder).toHaveValue("Project notes");
      if (newLink) await expect.element(link).toHaveValue("https://example.com/next");
    } finally {
      await screen.unmount();
      environment.dispose();
    }
  },
);
