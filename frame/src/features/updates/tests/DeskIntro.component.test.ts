import "$styles/global.css";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import { preferences } from "$domain/preferences";
import type { InstalledAgentV1 } from "$shared/ipc/bindings";
import { emitNativeEvent } from "$shared/testing/native-events";
import * as intro from "../lib/intro.svelte";
import DeskIntro from "../components/DeskIntro.svelte";

const native = vi.hoisted(() => ({
  find: vi.fn<() => Promise<InstalledAgentV1[]>>(),
  write: vi.fn(),
}));

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    agentsInstalled: native.find,
    settingGet: async () => null,
    settingSet: native.write,
    searchShortcutDefaults: async () => [],
  });
});

beforeEach(async () => {
  native.find.mockResolvedValue([]);
  native.write.mockResolvedValue({ accepted: true, operation_id: null });
  await preferences.init();
  document.documentElement.dataset.reduceMotion = "true";
  await page.viewport(1000, 780);
});
afterEach(() => {
  intro.dispose();
  preferences.dispose();
  vi.resetAllMocks();
  delete document.documentElement.dataset.reduceMotion;
});

test("arrows and Enter move between the moments, and Escape skips without writing during replay", async () => {
  intro.replay();
  const screen = await render(DeskIntro, { props: { top: 60 } });
  const next = screen.getByRole("button", { name: /Next/ });
  await expect.element(next).toHaveFocus();
  await userEvent.keyboard("{Enter}");
  await expect
    .element(screen.getByRole("heading", { name: "New tabs open your desk." }))
    .toHaveFocus();
  await userEvent.keyboard("{ArrowRight}");
  await expect
    .element(screen.getByRole("heading", { name: "Keep the desk, or go plain." }))
    .toHaveFocus();
  await userEvent.keyboard("{ArrowLeft}");
  await expect
    .element(screen.getByRole("heading", { name: "New tabs open your desk." }))
    .toHaveFocus();
  await userEvent.keyboard("{Escape}");
  expect(intro.active()).toBe(false);
  expect(native.write).not.toHaveBeenCalled();
});

test("keeps focus in the field when the intro mounts", async () => {
  const field = document.createElement("input");
  document.body.append(field);
  field.focus();
  try {
    intro.replay();
    const screen = await render(DeskIntro, { props: { top: 60 } });
    await expect
      .element(screen.getByRole("heading", { name: "Your browser, as you left it." }))
      .toBeVisible();
    await expect.poll(() => document.activeElement).toBe(field);
    await userEvent.keyboard("{ArrowRight}");
    expect(intro.moment()).toBe(0);
  } finally {
    field.remove();
  }
});

test("uses the agents found by the time the second moment opens", async () => {
  native.find.mockResolvedValue(["claude_code", "codex"]);
  intro.replay();
  const screen = await render(DeskIntro, { props: { top: 60 } });
  await expect.element(screen.getByRole("button", { name: /Next/ })).toHaveFocus();
  await screen.getByRole("button", { name: /Next/ }).click();
  await expect
    .element(screen.getByText("Claude Code and Codex can work here. Start one from Add."))
    .toBeVisible();
});

test("the controls stay at the same height through all moments and Back", async () => {
  native.find.mockResolvedValue(["claude_code", "codex", "gemini"]);
  intro.replay();
  const screen = await render(DeskIntro, { props: { top: 60 } });
  const next = screen.getByRole("button", { name: /Next/ });
  const skip = screen.getByRole("button", { name: "Skip", exact: true });
  await expect.element(next).toHaveFocus();
  const top = skip.element().getBoundingClientRect().top;
  await next.click();
  await expect.element(screen.getByText(/can work here/)).toBeVisible();
  expect(skip.element().getBoundingClientRect().top).toBe(top);
  await next.click();
  await expect.element(screen.getByRole("button", { name: /Done/ })).toBeVisible();
  expect(skip.element().getBoundingClientRect().top).toBe(top);
  await screen.getByRole("button", { name: "Back", exact: true }).click();
  await expect.element(next).toBeVisible();
  expect(skip.element().getBoundingClientRect().top).toBe(top);
});

test("does not add the agent line to a moment already on screen", async () => {
  let found!: (agents: InstalledAgentV1[]) => void;
  native.find.mockImplementation(() => new Promise((resolve) => (found = resolve)));
  intro.replay();
  const screen = await render(DeskIntro, { props: { top: 60 } });
  await screen.getByRole("button", { name: /Next/ }).click();
  found(["claude_code"]);
  await expect
    .element(screen.getByRole("heading", { name: "New tabs open your desk." }))
    .toBeVisible();
  expect(screen.getByText(/can work here/).query()).toBeNull();
});

test("shows a refused plain-tab choice and settles a later retry", async () => {
  native.write.mockResolvedValueOnce({ accepted: false, operation_id: null });
  intro.replay();
  const screen = await render(DeskIntro, { props: { top: 60 } });
  await screen.getByRole("button", { name: /Next/ }).click();
  await screen.getByRole("button", { name: /Next/ }).click();
  await screen.getByRole("radio", { name: "Plain new tab" }).click();
  const done = screen.getByRole("button", { name: /Done/ });
  await done.click();
  await expect
    .element(screen.getByRole("alert"))
    .toHaveTextContent("Couldn't change the new tab. Try again.");
  await done.click();
  await expect.element(done).toHaveAttribute("aria-busy", "true");
  emitNativeEvent("uiCommand", "preference.home.mode=classic");
  await expect.poll(intro.active).toBe(false);
});
