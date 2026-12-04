import { expect, test } from "vitest";
import { agentLive } from "$features/work";
import { setAgentLive } from "../lib/agent-live.svelte";

test("the island reads the docked line's state, and an unchanged state keeps its object", () => {
  expect(agentLive.current).toBeNull();
  setAgentLive({ working: true, waiting: false, line: "Reading apple.com" });
  const first = agentLive.current;
  expect(first).toEqual({ working: true, waiting: false, line: "Reading apple.com" });
  setAgentLive({ working: true, waiting: false, line: "Reading apple.com" });
  expect(agentLive.current).toBe(first);
  setAgentLive({ working: false, waiting: true, line: "Needs you: one approval" });
  expect(agentLive.current?.waiting).toBe(true);
  setAgentLive(null);
  expect(agentLive.current).toBeNull();
});
