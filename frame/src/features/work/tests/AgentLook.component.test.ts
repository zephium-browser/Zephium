import "$styles/global.css";
import { test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page } from "vitest/browser";
import type { WorkRuntimeProjection } from "$shared/ipc/bindings";
import BoardCanvas from "./BoardCanvas.svelte";
import { runScene, tripScene } from "./board-fixtures";
import { midRun, thinking } from "./run-stages";

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ faviconProbe: async () => true });
});

// Projections the signed probe left, copied read-only into node_modules/.agent-look;
// without them only the fixture renders.
const LOOK = "/node_modules/.agent-look";
const shots = "../../../../../target/agent-look";
const only = (import.meta.env.VITE_LOOK as string | undefined)?.split(",");
const SIZES = (
  [
    [1200, 800],
    [1680, 1000],
  ] as const
).filter(([width]) => !import.meta.env.VITE_WIDTH || String(width) === import.meta.env.VITE_WIDTH);

async function projection(name: string): Promise<WorkRuntimeProjection | null> {
  const response = await fetch(`${LOOK}/${name}.json`);
  return response.ok ? ((await response.json()) as WorkRuntimeProjection) : null;
}

const NAMES = ["rtx", "ideal", "trip", "s1", "s2", "s3", "s4", "s5", "s6"];
const STAGES = ["done", "live", "thinking"] as const;

test.each(
  NAMES.flatMap((name) =>
    STAGES.flatMap((stage) =>
      SIZES.map(([width, height]) => [name, stage, width, height] as const),
    ),
  ),
)("%s %s %i", async (name, stage, width, height) => {
  if (only && !only.some((one) => one === name || one === `${name}@${stage}`)) return;
  const real = name === "trip" ? null : await projection(name);
  if (name !== "trip" && !real) return;
  const base = real ? runScene(name, real) : tripScene();
  const scene = stage === "live" ? midRun(base, 2) : stage === "thinking" ? thinking(base) : base;
  await page.viewport(width, height);
  const screen = await render(BoardCanvas, { scene });
  screen.container.style.width = `${width}px`;
  screen.container.style.height = `${height}px`;
  for (const theme of ["light", "dark"]) {
    document.documentElement.dataset.theme = theme;
    await new Promise((done) => setTimeout(done, 900));
    await page.screenshot({ path: `${shots}/${name}-${stage}-${width}-${theme}.png` });
  }
  document.documentElement.dataset.theme = "dark";
  await screen.unmount();
  // Each render's box is left in the page: drop it, so the next stands at the top.
  screen.container.remove();
});
