import { afterEach, expect, it } from "vitest";
import { fromSnapshot } from "$domain/home";
import { snapshot } from "$shared/testing/home-wire";
import { HOME_TABS, NOW, raycast, stripe } from "$shared/testing/home-scenes";
import { deskThreads, join, threadCommands } from "../threads";

const model = (searches: Parameters<typeof snapshot>[0]) =>
  fromSnapshot(snapshot(searches), { tabs: HOME_TABS }, NOW);
afterEach(() => void deskThreads(model([])));

it("gives every search its own thread, oldest first, until a follow-up joins one", () => {
  const home = model([stripe(), raycast()]);
  const alone = deskThreads(home).threads;
  expect(alone.map((thread) => thread.moments.map((one) => one.id))).toEqual([
    ["q-raycast"],
    ["q-payments"],
  ]);
  join("q-payments", { moment: "q-raycast", node: "s:q-raycast" });
  const [thread] = deskThreads(home).threads;
  expect(thread!.title).toBe(alone[0]!.title);
  expect(thread!.moments.map((one) => [one.id, one.from])).toEqual([
    ["q-raycast", null],
    ["q-payments", { moment: "q-raycast", node: "s:q-raycast" }],
  ]);
});

it("forgets a join once its moment has left the desk", () => {
  join("q-payments", { moment: "q-raycast", node: "s:q-raycast" });
  deskThreads(model([raycast()]));
  expect(deskThreads(model([stripe(), raycast()])).threads).toHaveLength(2);
});

it("records the engine and every host read without cookies, hosts only", async () => {
  const home = model([stripe()]);
  const [moment] = deskThreads(home).threads[0]!.moments;
  const ledger = await threadCommands.momentLedger(moment!.id);
  expect(ledger.ok).toBe(true);
  if (!ledger.ok) return;
  const hosts = ledger.value.map((row) => row.host);
  expect(ledger.value[0]?.kind).toBe("engine");
  expect(hosts).toContain("stripe.com");
  expect(new Set(hosts.filter((_, index) => ledger.value[index]!.kind === "cookieless")).size).toBe(
    hosts.filter((_, index) => ledger.value[index]!.kind === "cookieless").length,
  );
  expect(hosts.every((host) => !host.includes("/"))).toBe(true);
  expect(moment!.contacted).toBe(new Set(hosts).size);
});

it("refuses what native has not answered yet", async () => {
  expect(await threadCommands.momentLedger("q-unknown")).toEqual({
    ok: false,
    refusal: "unavailable",
  });
  expect(await threadCommands.threadSplit("q-raycast")).toEqual({
    ok: false,
    refusal: "unavailable",
  });
});
