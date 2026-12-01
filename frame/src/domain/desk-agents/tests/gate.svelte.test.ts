import { afterEach, expect, it } from "vitest";
import { agentScene } from "$shared/testing/desk-agents";
import { deskAgents } from "../gate.svelte";

import "../desk-agents.svelte";

const DESK = "01JDESKLISBON0000000000001";

afterEach(async () => {
  await deskAgents.connect(null);
  deskAgents.follow(null, null);
});

it("offers no controller until native connects a port on a desk, and drops it when it goes", async () => {
  expect(deskAgents.available).toBe(false);
  expect(deskAgents.current).toBeNull();
  const scene = agentScene({ desk: DESK, step: 10 });
  scene.set("desks");
  await deskAgents.connect(scene.port);
  expect(deskAgents.available).toBe(false);
  await deskAgents.follow("profile/space", DESK);
  expect(deskAgents.available).toBe(true);
  await deskAgents.current!.refresh();
  expect(deskAgents.current!.requests.map((one) => one.id)).toEqual(["a-desks"]);
  deskAgents.follow("profile/space", null);
  expect(deskAgents.current).toBeNull();
  deskAgents.follow("profile/space", DESK);
  await deskAgents.connect(null);
  expect(deskAgents.available).toBe(false);
});

it("keeps the newest connection when an older one settles after it", async () => {
  const scene = agentScene({ desk: DESK, step: 10 });
  deskAgents.follow("profile/space", DESK);
  const first = deskAgents.connect(scene.port);
  await deskAgents.connect(null);
  await first;
  expect(deskAgents.current).toBeNull();
});
