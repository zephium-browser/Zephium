import { describe, expect, test } from "vitest";
import type { WorkServerRowV1 } from "$shared/ipc/bindings";
import {
  draftOf,
  emptyForm,
  formFault,
  formOf,
  joinCommand,
  serverId,
  splitCommand,
  type ServerForm,
} from "../lib/connections";

describe("the server form", () => {
  test("pasted Windows commands keep path separators", () => {
    expect(
      splitCommand(
        String.raw`"C:\Program Files\Tools\server.exe" --config C:\Users\me\config.json`,
      ),
    ).toEqual([
      String.raw`C:\Program Files\Tools\server.exe`,
      "--config",
      String.raw`C:\Users\me\config.json`,
    ]);
    const words = [
      String.raw`C:\Tools\server.exe`,
      String.raw`C:\a b\config.json`,
      String.raw`C:\it's\server.exe`,
    ];
    expect(splitCommand(joinCommand(words))).toEqual(words);
    expect(splitCommand(String.raw`\\server\share\server.exe`)).toEqual([
      String.raw`\\server\share\server.exe`,
    ]);
  });

  test("a quoted path keeps its separators even without a drive letter", () => {
    expect(splitCommand(String.raw`"bin\tools\server.exe" --headless`)).toEqual([
      String.raw`bin\tools\server.exe`,
      "--headless",
    ]);
    expect(splitCommand(String.raw`"\$HOME"`)).toEqual(["$HOME"]);
    expect(splitCommand(String.raw`"a\ b"`)).toEqual([String.raw`a\ b`]);
    expect(splitCommand(String.raw`"a\"b"`)).toEqual([`a"b`]);
    expect(splitCommand(String.raw`"a\\b"`)).toEqual([String.raw`a\b`]);
  });

  test("command lines split and join the way a shell reads them", () => {
    expect(splitCommand(`npx -y "@scope/server" ~/My\\ Files 'a b'`)).toEqual([
      "npx",
      "-y",
      "@scope/server",
      "~/My Files",
      "a b",
    ]);
    expect(splitCommand(`npx "open`)).toBeNull();
    expect(joinCommand(["npx", "-y", "a b", "it's"])).toBe(`npx -y 'a b' 'it'\\''s'`);
  });

  test("ids are short, unique and stable across edits", () => {
    expect(serverId("Linear (work)", [])).toBe("linear-work");
    expect(serverId("Linear", ["linear"])).toBe("linear-2");
    expect(serverId("✨", [])).toBe("server");
  });

  test("secrets leave the server and go beside it", () => {
    const form = {
      ...emptyForm(),
      name: "Notion",
      kind: "stdio" as const,
      command: "npx -y @notionhq/notion-mcp-server",
      env: [
        { name: "NOTION_TOKEN", value: "secret", secret: true, held: false },
        { name: "LOG_LEVEL", value: "info", secret: false, held: false },
      ],
    };
    expect(formFault(form, null)).toBeNull();
    const draft = draftOf(form, null, ["notion"]);
    expect(draft.server.id).toBe("notion-2");
    expect(draft.server.transport).toEqual({
      kind: "stdio",
      command: "npx",
      args: ["-y", "@notionhq/notion-mcp-server"],
      env: [
        { name: "NOTION_TOKEN", secret: true, value: null },
        { name: "LOG_LEVEL", secret: false, value: "info" },
      ],
    });
    expect(draft.secrets).toEqual([{ account: "env.NOTION_TOKEN", value: "secret" }]);
  });

  test("an edit keeps what the Keychain holds and names the old id when renamed", () => {
    const row: WorkServerRowV1 = {
      server: {
        id: "tracker",
        name: "Tracker",
        transport: { kind: "http", url: "https://mcp.linear.app/mcp", auth: "bearer" },
        enabled: false,
      },
      secrets: ["bearer"],
      signed_in: false,
    };
    const form = formOf(row);
    expect(formFault(form, row)).toBeNull();
    expect(draftOf(form, row, ["tracker"])).toMatchObject({ secrets: [], previous: null });
    const renamed = draftOf({ ...form, name: "Linear" }, row, ["tracker"]);
    expect(renamed).toMatchObject({
      previous: "tracker",
      server: { id: "linear", enabled: false },
    });
    expect(formFault({ ...form, url: "http://example.com" }, row)).toBe("url");
    expect(formFault({ ...form, name: "" }, row)).toBe("name");
  });

  test("the form refuses what native refuses, in native's own measures", () => {
    const stdio = (patch: Partial<ServerForm> = {}): ServerForm => ({
      ...emptyForm(),
      name: "Tool",
      kind: "stdio",
      command: "npx server",
      ...patch,
    });
    const http = (patch: Partial<ServerForm> = {}): ServerForm => ({
      ...emptyForm(),
      name: "Tool",
      kind: "http",
      url: "https://example.com/mcp",
      ...patch,
    });
    // A control character is not part of a word native admits.
    expect(formFault(stdio({ name: "a\u0001b" }), null)).toBe("name");
    expect(formFault(stdio({ command: "npx\u0001 server" }), null)).toBe("command");
    expect(formFault(stdio({ command: "npx a\u0001" }), null)).toBe("command");
    expect(formFault(http({ url: "https://exa\tmple.com/" }), null)).toBe("url");
    // The name and the command count characters; an argument counts bytes.
    expect(formFault(stdio({ name: "\u00e9".repeat(40) }), null)).toBeNull();
    expect(formFault(stdio({ name: "\u00e9".repeat(41) }), null)).toBe("name");
    expect(formFault(stdio({ command: `${"a".repeat(512)} ok` }), null)).toBeNull();
    expect(formFault(stdio({ command: `${"a".repeat(513)} ok` }), null)).toBe("command");
    expect(formFault(stdio({ command: `npx ${"\u00e9".repeat(512)}` }), null)).toBeNull();
    expect(formFault(stdio({ command: `npx ${"\u00e9".repeat(513)}` }), null)).toBe("command");
    // Values: 4096 bytes plain, 8192 bytes a secret, and at most 32 variables.
    const variable = (name: string, value: string, secret = false) => ({
      name,
      value,
      secret,
      held: false,
    });
    expect(formFault(stdio({ env: [variable("A", "\u00e9".repeat(2048))] }), null)).toBeNull();
    expect(formFault(stdio({ env: [variable("A", "\u00e9".repeat(2049))] }), null)).toBe("env");
    expect(formFault(stdio({ env: [variable("A", "a\0b")] }), null)).toBe("env");
    expect(formFault(stdio({ env: [variable("A", "a".repeat(8192), true)] }), null)).toBeNull();
    expect(formFault(stdio({ env: [variable("A", "a".repeat(8193), true)] }), null)).toBe("env");
    const many = (count: number) =>
      Array.from({ length: count }, (_, at) => variable(`V${at}`, "x"));
    expect(formFault(stdio({ env: many(32) }), null)).toBeNull();
    expect(formFault(stdio({ env: many(33) }), null)).toBe("env");
    // The URL is one word of at most 2048 characters, and a bearer token 8192 bytes.
    expect(formFault(http({ url: `https://example.com/${"a".repeat(2028)}` }), null)).toBeNull();
    expect(formFault(http({ url: `https://example.com/${"a".repeat(2029)}` }), null)).toBe("url");
    expect(formFault(http({ auth: "bearer", token: "a".repeat(8192) }), null)).toBeNull();
    expect(formFault(http({ auth: "bearer", token: "a".repeat(8193) }), null)).toBe("token");
  });
});
