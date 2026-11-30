import { afterEach, expect, test, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import "$styles/global.css";
import type { AgentProviderV1 } from "$shared/ipc/bindings";
import AgentPicker from "../components/AgentPicker.svelte";
import { rememberAgent, rememberedAgent } from "../lib/field-agent";

const native = vi.hoisted(() => ({
  outcome: { kind: "settled", value: [] } as
    { kind: "settled"; value: AgentProviderV1[] } | { kind: "refused"; reason: string },
}));
vi.mock("$domain/agent-sessions", () => ({
  agentIntent: async () => native.outcome,
}));

const provider = (
  kind: "claude" | "codex",
  label: string,
  path: string | null = `/bin/${kind}`,
): AgentProviderV1 => ({
  provider: { kind, label, acp_agent: null },
  path,
  version: "1.0.0",
  signed_in: { kind: "yes", value: null },
  below_floor: false,
});

afterEach(() => {
  document.body.replaceChildren();
  localStorage.removeItem("zephium.field.agent");
});

test("Zephium and the installed coding agents are offered, the choice checked", async () => {
  native.outcome = {
    kind: "settled",
    value: [
      provider("claude", "Claude Code"),
      provider("codex", "Codex"),
      provider("codex", "Codex again"),
      provider("codex", "Not installed", null),
    ],
  };
  const onchoose = vi.fn();
  await render(AgentPicker, { profile: "p", space: "s", chosen: "zephium", onchoose });
  const trigger = page.getByRole("button", { name: "Agent: Zephium" });
  await trigger.click();
  const items = page.getByRole("menuitemcheckbox");
  await expect.element(items.first()).toHaveAccessibleName("Zephium");
  expect(items.elements().map((one) => one.textContent?.trim())).toEqual([
    "Zephium",
    "Claude Code",
    "Codex",
  ]);
  await expect.element(items.first()).toHaveAttribute("aria-checked", "true");
  await page.getByRole("menuitemcheckbox", { name: "Claude Code" }).click();
  expect(onchoose).toHaveBeenCalledExactlyOnceWith("claude_code");
});

test("a remembered agent that is gone falls back to Zephium; none heard keeps the choice", async () => {
  native.outcome = { kind: "settled", value: [provider("codex", "Codex")] };
  const onchoose = vi.fn();
  await render(AgentPicker, { profile: "p", space: "s", chosen: "claude_code", onchoose });
  await expect.poll(() => onchoose.mock.calls).toEqual([["zephium"]]);

  document.body.replaceChildren();
  native.outcome = { kind: "refused", reason: "unavailable" };
  const kept = vi.fn();
  await render(AgentPicker, { profile: "p", space: "s", chosen: "codex", onchoose: kept });
  await expect.element(page.getByRole("button", { name: /^Agent:/ })).toBeVisible();
  expect(kept).not.toHaveBeenCalled();
});

test("the choice is remembered, and anything else stored reads as Zephium", () => {
  expect(rememberedAgent()).toBe("zephium");
  rememberAgent("codex");
  expect(rememberedAgent()).toBe("codex");
  localStorage.setItem("zephium.field.agent", "rm -rf");
  expect(rememberedAgent()).toBe("zephium");
});
