import { describe, expect, it, vi } from "vitest";

const admitFolder = vi.fn();
const pickFolder = vi.fn();
const revealPath = vi.fn();
vi.mock("$shared/ipc/bindings", () => ({
  commands: {
    workAdmitFolder: admitFolder,
    workPickFolder: pickFolder,
    workRevealPath: revealPath,
  },
}));

const { appendDroppedFile, CanvasPlacing } = await import("../lib/workspace/placing.svelte");

function setup() {
  const snapshot = {
    id: "env",
    elements: [] as { id: string; reference: unknown }[],
    relations: [],
    view: { placements: [] as unknown[] },
  };
  const edits: unknown[] = [];
  const session = {
    profile: "p",
    snapshot,
    loading: false,
    captureWork: () => () => true,
    flushView: async () => true,
    edit: async (change: { kind: string; reference: unknown }) => {
      edits.push(change);
      if (change.kind === "add")
        snapshot.elements.push({
          id: `e${snapshot.elements.length + 1}`,
          reference: change.reference,
        });
      return true;
    },
    checkpoint: () => {},
  };
  const placing = new CanvasPlacing({
    session: () => session as never,
    busy: () => false,
    spot: () => ({ x: 100, y: 100 }),
    at: () => null,
  });
  return { edits, placing, session };
}

describe("appendDroppedFile", () => {
  const path = "/Users/reader/Tax docs/支払い [2026].pdf";

  it("recognizes the whole path between words, including after a partial match", () => {
    for (const draft of [
      path,
      `${path}\tthen another`,
      `Read\n${path}`,
      `${path}.bak ${path} next`,
    ])
      expect(appendDroppedFile(draft, path)).toBe(draft);
  });

  it("keeps a longer path and the same name in another folder distinct", () => {
    for (const draft of [
      `${path}.bak`,
      `/archive${path}`,
      "/Users/other/Tax docs/支払い [2026].pdf",
    ])
      expect(appendDroppedFile(draft, path)).toBe(`${draft} ${path}`);
  });

  it("preserves the separator and ignores an empty drop", () => {
    expect(appendDroppedFile("", path)).toBe(path);
    expect(appendDroppedFile("Read:\n", path)).toBe(`Read:\n${path}`);
    expect(appendDroppedFile("Read:\n", "  ")).toBe("Read:\n");
  });
});

describe("CanvasPlacing", () => {
  it("reads a host and port as an address, not as a scheme", async () => {
    for (const raw of ["example.com:8080", "localhost:3000"]) {
      const { edits, placing } = setup();
      expect(await placing.addLink(raw)).toBe(true);
      expect(edits).toEqual([
        {
          kind: "add",
          reference: { kind: "link", url: `https://${raw}/`, title: raw },
          area: null,
        },
      ]);
    }
  });

  it("pastes on WebViews without URL.parse and leaves malformed links alone", async () => {
    class WebViewURL extends URL {}
    Object.defineProperty(WebViewURL, "parse", { value: undefined });
    vi.stubGlobal("URL", WebViewURL);
    try {
      const { edits, placing } = setup();
      const preventDefault = vi.fn();
      for (const text of [
        "https://[",
        "https://not%20a%20host",
        `https://${"example.".repeat(65)}org/`,
        `https://example.test/${"\u00e9".repeat(740)}`,
        "https://example.test/guide",
      ]) {
        await placing.pasteLink({
          clipboardData: { files: [], getData: () => text },
          preventDefault,
        } as unknown as ClipboardEvent);
      }
      expect(preventDefault).toHaveBeenCalledOnce();
      expect(edits).toEqual([
        {
          kind: "add",
          reference: { kind: "link", url: "https://example.test/guide", title: "example.test" },
          area: null,
        },
      ]);
    } finally {
      vi.unstubAllGlobals();
    }
  });

  it("does not report a rejected paste on the canvas loading next", async () => {
    const { edits, placing, session } = setup();
    const paste = placing.pasteLink({
      clipboardData: { files: [], getData: () => "https://example.com/" },
      preventDefault: vi.fn(),
    } as unknown as ClipboardEvent);
    session.loading = true;
    await paste;
    expect(edits).toEqual([]);
    expect(placing.refused).toBeNull();
  });

  it("still refuses a scheme that is not http", async () => {
    const { edits, placing } = setup();
    expect(await placing.addLink("mailto:someone@example.com")).toBe(false);
    expect(await placing.addLink("tel:1234")).toBe(false);
    expect(edits).toEqual([]);
  });

  it("checks the serialized address and title before submitting an edit", async () => {
    const { edits, placing } = setup();
    for (const raw of [
      "http://example.com",
      "https://user@example.com/",
      "https://example.com/#",
      "https://example.com/#topic",
      `https://${"a".repeat(513)}/`,
      `https://example.com/${"é".repeat(700)}`,
    ])
      expect(await placing.addLink(raw)).toBe(false);
    expect(edits).toEqual([]);
  });

  it("keeps an encoded hash at the exact URL limit", async () => {
    const { edits, placing } = setup();
    const url = "https://www.example.com/a%23b?".padEnd(4096, "a");
    expect(await placing.addLink(url + "a")).toBe(false);
    expect(await placing.addLink(url)).toBe(true);
    expect(edits).toEqual([
      { kind: "add", reference: { kind: "link", url, title: "example.com" }, area: null },
    ]);
  });
});
