import { afterEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page, userEvent } from "vitest/browser";
import MemoryPage from "../components/sections/MemoryPage.svelte";
import SkillsPage from "../components/sections/SkillsPage.svelte";

const PROFILE = "00000000000000000000000001";
const native = vi.hoisted(() => ({ memory: vi.fn(), skill: vi.fn() }));
vi.mock("$domain/tabs", () => ({
  tabs: { profile: () => ({ id: "00000000000000000000000001", kind: "regular" }) },
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  const { memories, skills, skillText } = await import("./work-context-fixtures");
  const memory = (profile: string) => ({
    version: 1,
    profile,
    memories,
    refused: null,
    error: null,
  });
  const listed = (profile: string, text: string | null = null) => ({
    version: 1,
    profile,
    skills,
    text,
    fault: null,
    error: null,
  });
  native.memory.mockImplementation(async (profile: string) => memory(profile));
  native.skill.mockImplementation(async (profile: string) => listed(profile));
  return mockBindings({
    workMemories: vi.fn(async (profile: string) => memory(profile)),
    workChangeMemory: native.memory,
    workSkills: vi.fn(async (profile: string) => listed(profile)),
    workSkillText: vi.fn(async (profile: string, name: string) => listed(profile, skillText(name))),
    workChangeSkill: native.skill,
  });
});

test.each([{ isComposing: true }, { keyCode: 229 }])(
  "Escape during IME composition keeps the edited memory draft (%o)",
  async (composition) => {
    await page.viewport(1000, 900);
    native.memory.mockClear();
    const screen = await render(MemoryPage);
    await screen.getByRole("button", { name: /Prefers aisle seats/u }).click();
    const field = screen.getByRole("textbox", { name: "Edit" });
    const draft = "Prefers window seats on long flights";
    await field.fill(draft);
    field.element().dispatchEvent(
      new KeyboardEvent("keydown", {
        key: "Escape",
        bubbles: true,
        cancelable: true,
        ...composition,
      }),
    );
    await expect.element(field).toBeVisible();
    await expect.element(field).toHaveValue(draft);
    expect(native.memory).not.toHaveBeenCalled();

    await userEvent.keyboard("{Escape}");
    await expect.element(field).not.toBeInTheDocument();
    expect(native.memory).not.toHaveBeenCalled();
  },
);

function holdNext(change: typeof native.memory, reply = change.getMockImplementation()!) {
  let finish!: () => void;
  const waiting = new Promise<void>((done) => {
    finish = done;
  });
  change.mockImplementationOnce(async (...args) => {
    await waiting;
    return reply(...args);
  });
  return finish;
}

test("a refused edit cannot reopen over the next memory", async () => {
  const { memories } = await import("./work-context-fixtures");
  const screen = await render(MemoryPage);
  const finish = holdNext(native.memory, async () => ({
    version: 1,
    profile: PROFILE,
    memories,
    refused: "lines",
    error: null,
  }));
  await screen.getByRole("button", { name: /Prefers aisle seats/u }).click();
  const field = screen.getByRole("textbox", { name: "Edit" });
  await field.fill("Changed preference");
  await userEvent.keyboard("{Enter}");
  await screen.getByRole("button", { name: /Anna Kowalska/u }).click();
  await expect.element(field).toBeDisabled();
  finish();
  await expect.element(field).toBeEnabled();
  expect(field.element()).toHaveValue(memories[1]!.text);
});

test("adding a memory keeps the next fact typed while the first is saving", async () => {
  const screen = await render(MemoryPage);
  const field = screen.getByRole("textbox", { name: "Something for the agent to remember" });
  await field.fill("First fact");
  const finish = holdNext(native.memory);
  await screen.getByRole("button", { name: "Add", exact: true }).click();
  const forget = screen.getByRole("button", { name: "Forget", exact: true }).first();
  await expect.element(forget).toBeDisabled();
  await field.fill("Next fact");
  finish();
  await expect.element(forget).toBeEnabled();
  expect(field.element()).toHaveValue("Next fact");
});

test.each(["save", "delete"])("a late %s cannot close a new skill", async (action) => {
  const screen = await render(SkillsPage);
  const finish = holdNext(native.skill);
  await screen.getByRole("button", { name: /Weekly review/u }).click();
  await screen
    .getByRole("button", { name: action === "save" ? "Save" : "Delete", exact: true })
    .click();
  const toggle = screen.getByRole("switch", { name: "Use Trip planning" });
  await expect.element(toggle).toBeDisabled();
  await screen.getByRole("button", { name: "New skill" }).click();
  const field = screen.getByRole("textbox", { name: "Name", exact: true });
  await field.fill("My next skill");
  finish();
  await expect.element(toggle).toBeEnabled();
  expect(field.element()).toHaveValue("My next skill");
});

test("changes typed during deletion can be saved as a new skill", async () => {
  const screen = await render(SkillsPage);
  const finish = holdNext(native.skill);
  await screen.getByRole("button", { name: /Weekly review/u }).click();
  await screen.getByRole("button", { name: "Delete", exact: true }).click();
  const field = screen.getByRole("textbox", { name: "Instructions" });
  await field.fill("Read this week's meeting notes");
  finish();
  const save = screen.getByRole("button", { name: "Save", exact: true });
  await expect.element(save).toBeEnabled();
  expect(field.element()).toHaveValue("Read this week's meeting notes");
  await save.click();
  expect(native.skill).toHaveBeenLastCalledWith(PROFILE, {
    kind: "save",
    previous: null,
    text: expect.stringContaining("Read this week's meeting notes"),
  });
});

test("a refused rename keeps the original name for the retry", async () => {
  const screen = await render(SkillsPage);
  const { skills } = await import("./work-context-fixtures");
  native.skill.mockResolvedValueOnce({
    version: 1,
    profile: PROFILE,
    skills,
    text: null,
    fault: "taken",
    error: null,
  });
  await screen.getByRole("button", { name: /Weekly review/u }).click();
  const field = screen.getByRole("textbox", { name: "Name", exact: true });
  const save = screen.getByRole("button", { name: "Save", exact: true });
  await field.fill("Trip planning");
  await save.click();
  await expect
    .element(screen.getByRole("alert"))
    .toHaveTextContent("You already have a skill with this name.");
  await field.fill("Monthly review");
  await save.click();
  expect(native.skill).toHaveBeenLastCalledWith(PROFILE, {
    kind: "save",
    previous: "weekly-review",
    text: expect.stringContaining("name: monthly-review\n"),
  });
});

test("a second rename uses the last saved name without losing newer edits", async () => {
  const screen = await render(SkillsPage);
  const finish = holdNext(native.skill);
  await screen.getByRole("button", { name: /Weekly review/u }).click();
  const field = screen.getByRole("textbox", { name: "Name", exact: true });
  const save = screen.getByRole("button", { name: "Save", exact: true });
  await field.fill("Friday review");
  await save.click();
  const toggle = screen.getByRole("switch", { name: "Use Trip planning" });
  await expect.element(toggle).toBeDisabled();
  await field.fill("Monday review");
  finish();
  await expect.element(toggle).toBeEnabled();
  expect(field.element()).toHaveValue("Monday review");
  await save.click();
  expect(native.skill).toHaveBeenLastCalledWith(PROFILE, {
    kind: "save",
    previous: "friday-review",
    text: expect.stringContaining("name: monday-review\n"),
  });
});

test("a fact is edited in place, added, forgotten, and everything can be forgotten after a confirm", async () => {
  await page.viewport(1000, 900);
  const screen = await render(MemoryPage);
  await screen.getByRole("button", { name: /Prefers aisle seats/u }).click();
  const field = screen.getByRole("textbox", { name: "Edit" });
  await field.fill("Prefers window seats on long flights");
  await userEvent.keyboard("{Enter}");
  expect(native.memory).toHaveBeenLastCalledWith(
    PROFILE,
    { query: null, work: null },
    {
      kind: "edit",
      id: "01M3F2YJTVB6S1M73MERQER7NA",
      text: "Prefers window seats on long flights",
      memory: "preference",
    },
  );
  expect(
    native.memory.mock.calls.filter((call) => (call[2] as { kind: string }).kind === "edit"),
  ).toHaveLength(1);
  await screen
    .getByRole("textbox", { name: "Something for the agent to remember" })
    .fill("Lives in Warsaw");
  await screen.getByRole("button", { name: "Add", exact: true }).click();
  expect(native.memory).toHaveBeenLastCalledWith(
    PROFILE,
    { query: null, work: null },
    { kind: "add", text: "Lives in Warsaw", memory: "fact" },
  );
  await screen.getByRole("button", { name: "Forget", exact: true }).first().click();
  expect(native.memory).toHaveBeenLastCalledWith(
    PROFILE,
    { query: null, work: null },
    { kind: "forget", id: "01M3F2YJTVB6S1M73MERQER7NA" },
  );
  await screen.getByRole("button", { name: "Forget everything…" }).click();
  await screen.getByRole("button", { name: "Forget everything", exact: true }).click();
  expect(native.memory).toHaveBeenLastCalledWith(
    PROFILE,
    { query: null, work: null },
    { kind: "forget_all" },
  );
});

test("skills turn off, a person's skill is saved from its fields, and a customised one goes back", async () => {
  await page.viewport(1000, 1400);
  const screen = await render(SkillsPage);
  await screen.getByRole("switch", { name: "Use Trip planning" }).click();
  expect(native.skill).toHaveBeenLastCalledWith(PROFILE, {
    kind: "set_enabled",
    name: "trip-planning",
    enabled: false,
  });
  await screen.getByRole("button", { name: /Weekly review/u }).click();
  await screen.getByRole("textbox", { name: "Name" }).fill("Friday review");
  await screen.getByRole("button", { name: "Save", exact: true }).click();
  const saved = native.skill.mock.lastCall![1] as { kind: string; previous: string; text: string };
  expect(saved.kind).toBe("save");
  expect(saved.previous).toBe("weekly-review");
  expect(saved.text).toContain("name: friday-review\n");
  expect(saved.text).toContain("role: light\n");
  expect(saved.text).toContain("## Result");
  await screen.getByRole("button", { name: /Job search/u }).click();
  await screen.getByRole("button", { name: "Use the built-in" }).click();
  expect(native.skill).toHaveBeenLastCalledWith(PROFILE, { kind: "delete", name: "job-search" });
});

afterEach(() => {
  native.memory.mockClear();
  native.skill.mockClear();
  vi.restoreAllMocks();
  delete document.documentElement.dataset.reduceMotion;
});

test.each([
  [false, false],
  [true, false],
  [false, true],
  [true, true],
])("skill reveal honors OS reduced motion %s and app reduced motion %s", async (os, app) => {
  const matchMedia = window.matchMedia.bind(window);
  vi.spyOn(window, "matchMedia").mockImplementation((query) =>
    query === "(prefers-reduced-motion: reduce)"
      ? { ...matchMedia(query), matches: os }
      : matchMedia(query),
  );
  document.documentElement.dataset.reduceMotion = String(app);
  const scroll = vi.spyOn(HTMLElement.prototype, "scrollIntoView").mockImplementation(() => {});
  const screen = await render(SkillsPage);
  await screen.getByRole("button", { name: /Weekly review/u }).click();
  expect(scroll).toHaveBeenCalledWith({
    block: "nearest",
    behavior: os || app ? "instant" : "smooth",
  });
});
