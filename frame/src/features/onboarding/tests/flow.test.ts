import { expect, it } from "vitest";
import { offered } from "../lib/agents";
import { neighbour, position, stepsFor } from "../lib/flow";

it("keeps Essentials after Import and walks Agents only when offered", () => {
  expect(stepsFor(false)).toEqual(["welcome", "import", "essentials", "basics", "desk", "ready"]);
  expect(stepsFor(true)).toEqual([
    "welcome",
    "import",
    "essentials",
    "basics",
    "desk",
    "agents",
    "ready",
  ]);
  expect(position("essentials", false)).toEqual({ at: 1, of: 4 });
  expect(position("import", false)).toEqual({ at: 1, of: 4 });
  expect(position("ready", false)).toEqual({ at: 4, of: 4 });
  expect(position("agents", true)).toEqual({ at: 4, of: 5 });
  expect(position("ready", true)).toEqual({ at: 5, of: 5 });
});

it("returns from Basics to Import and keeps Welcome out of Back navigation", () => {
  expect(neighbour("import", -1, false)).toBeUndefined();
  expect(neighbour("basics", -1, false)).toBe("import");
  expect(neighbour("desk", 1, true)).toBe("agents");
  expect(neighbour("ready", -1, false)).toBe("desk");
  expect(neighbour("ready", 1, true)).toBeUndefined();
});

it("offers the detected agents only while AI is enabled", () => {
  expect(offered(["claude_code"], true)).toEqual(["claude_code"]);
  expect(offered(["claude_code"], false)).toEqual([]);
  expect(offered([], true)).toEqual([]);
});
