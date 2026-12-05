import "$styles/global.css";
import { expect, test, vi } from "vitest";
import { commands, page } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import type { WorkPageV1, WorkRuntimeProjection } from "$shared/ipc/bindings";
import BoardCanvas from "./BoardCanvas.svelte";
import { runScene, type BoardScene } from "./board-fixtures";
import { midRun } from "./run-stages";

/**
 * What a live run costs the interface: the WebKit processes' footprint while
 * the founder's stored run is replayed read by read, its live page sending a
 * new frame every 250 ms, then at rest on the answer. Frames are 640×400 PNGs
 * like the native ones, served from node_modules/.run-cost (frame0..3.png).
 *
 *   VITE_RUN_COST=label pnpm vitest run --project component RunCost
 */
declare module "vitest/browser" {
  interface BrowserCommands {
    webkitFootprint: () => Promise<import("$shared/testing/webkit-footprint").WebKitFootprint>;
  }
}

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ faviconProbe: async () => true, workReleaseMemory: async () => true });
});
vi.mock("$domain/resources", async (original) => ({
  ...(await original<typeof import("$domain/resources")>()),
  pageFrameUrl: (_attempt: string, step: string, generation: number) =>
    `/node_modules/.run-cost/frame${generation % 4}.png?step=${step}&g=${generation}`,
}));

const label = String(import.meta.env.VITE_RUN_COST ?? "");
/** "still" keeps every frame at its first look, to tell frames from the rest. */
const still = import.meta.env.VITE_RUN_FRAMES === "still";
const rest = (ms: number) => new Promise((done) => setTimeout(done, ms));
/** This run's page process: the first WebContent started after this run's browser (other runs may start theirs later). */
async function content(): Promise<number> {
  const { processes } = await commands.webkitFootprint();
  return (
    processes.filter((one) => one.name === "WebContent").sort((a, b) => a.pid - b.pid)[0]?.mb ?? 0
  );
}

function framed(scene: BoardScene, generation: number): BoardScene {
  const execution = [...scene.objectives.values()][0]!.executions[0]!;
  const steps = execution.steps ?? [];
  const live = steps.findLast((step) => step.kind.kind === "read" && step.status === "running");
  const pages: WorkPageV1[] = steps.flatMap((step) =>
    step.kind.kind === "read" && (step.status === "succeeded" || step === live)
      ? [
          {
            execution: execution.id,
            attempt: "attempt",
            step: step.id,
            url: step.kind.url,
            live: step === live,
            frame: {
              generation: step === live && !still ? generation : 1,
              width: 640,
              height: 400,
            },
          },
        ]
      : [],
  );
  return { ...scene, pages };
}

test.skipIf(!label)(
  `what a live run costs (${label || "off"})`,
  async () => {
    const response = await fetch("/node_modules/.agent-look/rtx.json");
    expect(response.ok).toBe(true);
    const base = runScene("rtx", (await response.json()) as WorkRuntimeProjection);
    const reads = (base.objectives.values().next().value!.executions[0]!.steps ?? []).filter(
      (step) => step.kind.kind === "read",
    ).length;
    document.documentElement.dataset.theme = "dark";
    await page.viewport(1512, 945);
    await rest(1000);
    const before = await content();
    const screen = await render(BoardCanvas, { scene: framed(midRun(base, 0), 1) });
    screen.container.style.cssText = "position:relative;inline-size:1512px;block-size:945px";
    const samples: number[] = [];
    let generation = 1;
    for (let at = 0; at < reads; at++) {
      const stage = midRun(base, at);
      for (let tick = 0; tick < 12; tick++) {
        generation += 1;
        await screen.rerender({ scene: framed(stage, generation) });
        await rest(250);
      }
      samples.push(await content());
    }
    await screen.rerender({ scene: framed(base, generation) });
    await rest(1500);
    const done = await content();
    await rest(25_000);
    const after = await content();
    const result = {
      label,
      reads,
      frames: generation,
      before,
      peak: Math.max(...samples),
      samples,
      done,
      rest: after,
    };
    await commands.writeFile(
      `./node_modules/.cache/run-cost-${label}.json`,
      JSON.stringify(result, null, 2),
    );
    await screen.unmount();
  },
  240_000,
);
