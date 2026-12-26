import { expect, test } from "vitest";
import { handleNativeSection, highlighted, section } from "../lib/settings-state.svelte";

test("every settings page a menu or command names is the one that opens", () => {
  for (const id of [
    "general",
    "about",
    "shortcuts",
    "account",
    "profiles",
    "newtab",
    "ai",
    "sites",
    "focus",
    "appearance",
    "tabs",
    "performance",
    "work",
    "skills",
    "memory",
    "mcp",
    "features",
    "search",
    "privacy",
  ]) {
    handleNativeSection(`settings.section.${id}`);
    expect(section()).toBe(id);
  }
  handleNativeSection("settings.section.unknown");
  expect(section()).toBe("privacy");
});

test("Search opens at Search whichever page Settings was last left on", () => {
  handleNativeSection("settings.section.appearance");
  handleNativeSection("settings.section.search");
  expect(section()).toBe("search");
});

test("a connection link decodes its service and a malformed link still opens Connections", () => {
  handleNativeSection("settings.section.connections.L%69near");
  expect(section()).toBe("mcp");
  expect(highlighted()).toBe("connection.linear");
  handleNativeSection("settings.section.connections.%E0%A4%A");
  expect(section()).toBe("mcp");
  expect(highlighted()).toBeNull();
});
