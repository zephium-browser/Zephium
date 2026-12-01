import "$styles/global.css";
import { expect, test } from "vitest";
import { render } from "vitest-browser-svelte";
import AgentStack from "../index";

const agents = [
  { id: "1", agent: "zephium", seed: "run", lit: true, asking: false },
  { id: "2", agent: "claude_code", lit: false, asking: true },
  { id: "3", agent: "codex", lit: false, asking: false },
  { id: "4", agent: "gemini", lit: false, asking: false },
  { id: "5", agent: "acp", lit: false, asking: false },
] as const;

test.each(["dark", "light"])(
  "draws three agents in start order and counts overflow in %s",
  async (theme) => {
    const screen = await render(AgentStack, { agents });
    screen.container.dataset.theme = theme;
    const discs = [...screen.container.querySelectorAll<HTMLElement>(".disc")];
    expect(discs.map((disc) => disc.getAttribute("aria-label"))).toEqual([
      "Zephium agent, New",
      "Claude Code, Needs you",
      "Codex",
    ]);
    expect(discs[0]?.querySelector(".dot")).toBeTruthy();
    expect(discs[1]?.querySelector(".dot")).toBeNull();
    expect(screen.container.querySelectorAll(".provider-mark")).toHaveLength(2);
    await expect.element(screen.getByText("+2")).toBeVisible();
    const probe = document.createElement("span");
    screen.container.append(probe);
    for (const [i, token] of ["--color-product-plate", "--color-state-needs-soft"].entries()) {
      probe.style.backgroundColor = `var(${token})`;
      expect(getComputedStyle(discs[i]!).backgroundColor).toBe(
        getComputedStyle(probe).backgroundColor,
      );
    }
    for (const dir of ["ltr", "rtl"]) {
      screen.container.dir = dir;
      const [first, second] = discs.map((disc) => disc.getBoundingClientRect());
      expect(first!.width).toBe(20);
      expect(second!.x - first!.x).toBe(dir === "rtl" ? -14 : 14);
    }
    await screen.rerender({ agents: agents.slice(3) });
    await expect.element(screen.getByRole("img", { name: "Gemini CLI" })).toBeVisible();
    await expect.element(screen.getByRole("img", { name: "ACP" })).toBeVisible();
    expect(screen.container.querySelector(".more")).toBeNull();
    await screen.rerender({ agents: [] });
    expect(screen.container.querySelector('[role="group"]')).toBeNull();
  },
);

test("lit and asking agents stay still under reduced motion", async () => {
  const root = document.documentElement;
  const previous = root.dataset.reduceMotion;
  root.dataset.reduceMotion = "true";
  try {
    const screen = await render(AgentStack, { agents });
    expect(screen.container.querySelectorAll(".dot")).toHaveLength(1);
    expect(screen.container.getAnimations({ subtree: true })).toHaveLength(0);
  } finally {
    if (previous === undefined) delete root.dataset.reduceMotion;
    else root.dataset.reduceMotion = previous;
  }
});
