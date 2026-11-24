import { expect, it, vi } from "vitest";
import { deskAgents } from "../gate.svelte";
import type { AgentPort } from "$shared/ipc/desk-agent-wire";

const loaded = vi.hoisted(() => vi.fn());
vi.mock("../desk-agents.svelte", () => {
  loaded();
  return {
    DeskAgents: class {
      available = true;
      follow = vi.fn();
      connect = vi.fn();
    },
  };
});

it("imports the controller only when a desk is followed and a port connects", async () => {
  const port: AgentPort = { read: vi.fn(), watch: vi.fn(), call: vi.fn() };
  deskAgents.follow("profile/space", "desk-1");
  await deskAgents.connect(null);
  expect(deskAgents.current).toBeNull();
  expect(loaded).not.toHaveBeenCalled();

  deskAgents.follow(null, null);
  await deskAgents.connect(port);
  expect(deskAgents.current).toBeNull();
  expect(loaded).not.toHaveBeenCalled();

  await deskAgents.follow("profile/space", "desk-1");
  expect(loaded).toHaveBeenCalledOnce();
  expect(deskAgents.current?.follow).toHaveBeenCalledWith("profile/space", "desk-1");
  expect(deskAgents.current?.connect).toHaveBeenCalledWith(port);

  await deskAgents.connect(null);
  deskAgents.follow(null, null);
});
