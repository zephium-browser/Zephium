import { beforeEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { tick } from "svelte";
import SkillsPage from "../components/sections/SkillsPage.svelte";

const host = vi.hoisted(() => ({
  reads: [] as { name: string; answer: (text: string | null) => void }[],
}));

vi.mock("$domain/tabs", () => ({
  tabs: { profile: () => ({ id: "profile-1", kind: "regular" }) },
}));

vi.mock("$domain/work-context", () => ({
  WorkSkillsSession: class {
    skills = [
      {
        name: "alpha",
        description: "First skill",
        builtin: false,
        customized: false,
        enabled: true,
      },
      {
        name: "beta",
        description: "Second skill",
        builtin: false,
        customized: false,
        enabled: true,
      },
    ];
    loaded = true;
    unavailable = false;
    busy = false;
    fault = null;
    async start() {}
    dispose() {}
    async change() {
      return true;
    }
    text(name: string) {
      return new Promise<string | null>((answer) => host.reads.push({ name, answer }));
    }
  },
}));

const skillText = (name: string) =>
  `---\nname: ${name}\ndescription: The ${name} skill\n---\n\n${name} instructions\n`;

beforeEach(() => {
  host.reads = [];
});

test("the editor opens the skill chosen last when an older read answers late", async () => {
  const screen = await render(SkillsPage);
  await screen.getByRole("button", { name: /Alpha/u }).click();
  await screen.getByRole("button", { name: /Beta/u }).click();
  await vi.waitFor(() => expect(host.reads).toHaveLength(2));
  host.reads[1]!.answer(skillText("beta"));
  await expect
    .element(screen.getByRole("textbox", { name: "Name", exact: true }))
    .toHaveValue("Beta");
  host.reads[0]!.answer(skillText("alpha"));
  await tick();
  await tick();
  await expect
    .element(screen.getByRole("textbox", { name: "Name", exact: true }))
    .toHaveValue("Beta");
});

test.each(["Cancel", "Alpha"])("closing with %s supersedes an unfinished read", async (close) => {
  const screen = await render(SkillsPage);
  await screen.getByRole("button", { name: /Alpha/u }).click();
  await vi.waitFor(() => expect(host.reads).toHaveLength(1));
  host.reads[0]!.answer(skillText("alpha"));
  const field = screen.getByRole("textbox", { name: "Name", exact: true });
  await expect.element(field).toHaveValue("Alpha");
  await screen.getByRole("button", { name: /Beta/u }).click();
  await vi.waitFor(() => expect(host.reads).toHaveLength(2));
  await screen.getByRole("button", { name: close === "Cancel" ? "Cancel" : /Alpha/u }).click();
  expect(field.query()).toBeNull();
  host.reads[1]!.answer(skillText("beta"));
  await tick();
  await tick();
  expect(field.query()).toBeNull();
});

test("a new skill stays open when a read started before it answers late", async () => {
  const screen = await render(SkillsPage);
  await screen.getByRole("button", { name: /Alpha/u }).click();
  await vi.waitFor(() => expect(host.reads).toHaveLength(1));
  await screen.getByRole("button", { name: "New skill" }).click();
  host.reads[0]!.answer(skillText("alpha"));
  await tick();
  await tick();
  await expect.element(screen.getByRole("textbox", { name: "Name", exact: true })).toHaveValue("");
});
