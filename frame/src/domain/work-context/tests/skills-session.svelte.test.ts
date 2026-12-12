import { afterEach, expect, test, vi } from "vitest";
import type { WorkSkillRowV1, WorkSkillsResponseV1 } from "$shared/ipc/bindings";

const host = vi.hoisted(() => ({
  skills: null as null | (() => Promise<WorkSkillsResponseV1>),
  text: null as null | (() => Promise<WorkSkillsResponseV1>),
  change: null as null | (() => Promise<WorkSkillsResponseV1>),
}));

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    workSkills: () => host.skills!(),
    workSkillText: () => host.text!(),
    workChangeSkill: () => host.change!(),
  });
});

const { WorkSkillsSession } = await import("../skills.svelte");

const profile = "01J9ZQ3V6Q4M8Y2K7T5R1N0B3P";
const row = (name: string, enabled: boolean): WorkSkillRowV1 => ({
  name,
  description: `${name} skill`,
  builtin: false,
  customized: false,
  enabled,
  tools: [],
  role: null,
});
const answer = (skills: WorkSkillRowV1[], text: string | null = null): WorkSkillsResponseV1 => ({
  version: 1,
  profile,
  skills,
  text,
  fault: null,
  error: null,
});
function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((done) => {
    resolve = done;
  });
  return { promise, resolve };
}

afterEach(() => {
  host.skills = null;
  host.text = null;
  host.change = null;
});

test("a list read that started before a change cannot replace the change's answer", async () => {
  const listing = deferred<WorkSkillsResponseV1>();
  host.skills = () => listing.promise;
  const writing = deferred<WorkSkillsResponseV1>();
  host.change = () => writing.promise;
  const session = new WorkSkillsSession(profile);
  const starting = session.start();
  const changing = session.change({ kind: "set_enabled", name: "alpha", enabled: true });
  writing.resolve(answer([row("alpha", true)]));
  await expect(changing).resolves.toBe(true);
  listing.resolve(answer([row("alpha", false)]));
  await starting;
  expect(session.skills.map((skill) => skill.enabled)).toEqual([true]);
  session.dispose();
});

test("a skill read asked during a change waits for it and reads what it left", async () => {
  const listing = deferred<WorkSkillsResponseV1>();
  host.skills = () => listing.promise;
  const writing = deferred<WorkSkillsResponseV1>();
  host.change = () => writing.promise;
  const reading = deferred<WorkSkillsResponseV1>();
  const text = vi.fn(() => reading.promise);
  host.text = text;
  const session = new WorkSkillsSession(profile);
  const starting = session.start();
  const changing = session.change({ kind: "set_enabled", name: "alpha", enabled: true });
  const opening = session.text("beta");
  // A tick passes: a read asked immediately would have gone out; a held one has not.
  await new Promise((done) => setTimeout(done, 0));
  expect(text).not.toHaveBeenCalled();
  writing.resolve(answer([row("alpha", true)]));
  await expect(changing).resolves.toBe(true);
  await vi.waitFor(() => expect(text).toHaveBeenCalledTimes(1));
  reading.resolve(answer([row("alpha", true)], "beta text"));
  await expect(opening).resolves.toBe("beta text");
  listing.resolve(answer([row("alpha", false)]));
  await starting;
  expect(session.skills.map((skill) => skill.enabled)).toEqual([true]);
  session.dispose();
});

test("a skill read superseded by a change returns no stale text", async () => {
  const reading = deferred<WorkSkillsResponseV1>();
  host.text = () => reading.promise;
  host.change = async () => answer([row("alpha", true)]);
  const session = new WorkSkillsSession(profile);
  const opening = session.text("alpha");
  await session.change({ kind: "set_enabled", name: "alpha", enabled: true });
  reading.resolve(answer([row("alpha", false)], "old text"));
  await expect(opening).resolves.toBeNull();
  expect(session.skills[0]?.enabled).toBe(true);
  session.dispose();
});
