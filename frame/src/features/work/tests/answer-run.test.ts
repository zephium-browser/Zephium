import { describe, expect, it } from "vitest";
import type { WorkExecutionFact, WorkStepFact } from "$shared/ipc/bindings";
import { partialEnding } from "../lib/run/ending";
import { requestLinks } from "../lib/run/request-links";
import { ssdPartialScene, ssdScene } from "./answer-fixtures";

const runOf = (scene: ReturnType<typeof ssdScene>) =>
  [...scene.objectives.values()][0]!.executions[0]!;
const finish = (
  execution: WorkExecutionFact,
  kind: Partial<{ answered: boolean; budget_ended: boolean }>,
) => ({
  ...execution,
  parts: [],
  steps: [
    ...(execution.steps ?? []).filter(
      (step) => step.kind.kind !== "finish" && step.kind.kind !== "read",
    ),
    { id: "f", turn: 9, kind: { kind: "finish", ...kind }, status: "succeeded" } as WorkStepFact,
  ],
});

describe("partialEnding", () => {
  it("carries the run's own gap sentence and adds one way on to the site it named", () => {
    const ending = partialEnding(runOf(ssdPartialScene()));
    expect(ending).toEqual({
      said: "Still missing rating. This site requires a person to pass a check. Open allegro.pl to check.",
      site: "Allegro",
      offer: {
        label: "Open on Allegro",
        url: "https://allegro.pl/kategoria/dyski-zewnetrzne-ssd-257398",
        host: "allegro.pl",
      },
    });
  });

  it("words an older run's ending from its failed reads, in the site's own name", () => {
    const run = runOf(ssdPartialScene());
    const older = {
      ...run,
      steps: (run.steps ?? []).map((step) =>
        step.kind.kind === "finish" ? { ...step, note: null, local: null } : step,
      ),
    } as WorkExecutionFact;
    const ending = partialEnding(older);
    expect(ending?.replace).toBe(true);
    expect(ending?.site).toBe("Allegro");
    expect(ending?.said).toBe(
      "Allegro blocks automated reading, so I couldn't check everything there. What's here is what I could verify.",
    );
    expect(ending?.offer).toEqual({
      label: "Open on Allegro",
      url: "https://allegro.pl",
      host: "allegro.pl",
    });
  });

  it("offers nothing when the named site is not one the run could open", () => {
    const run = runOf(ssdPartialScene());
    const named = {
      ...run,
      steps: (run.steps ?? [])
        .filter((step) => step.kind.kind !== "read")
        .map((step) =>
          step.kind.kind === "finish"
            ? {
                ...step,
                local: {
                  continuation: { kind: "open_site", site: "Allegro", reason: "challenge" },
                },
              }
            : step,
        ),
    } as WorkExecutionFact;
    const ending = partialEnding(named);
    expect(ending?.site).toBe("Allegro");
    expect(ending?.offer).toBeUndefined();
    expect(ending?.said).toMatch(/^Still missing rating/u);
  });

  it("says nothing for a run that answered", () => {
    expect(partialEnding(runOf(ssdScene()))).toBeNull();
  });

  it("says why a run with no wall stopped, offering nothing", () => {
    const run = runOf(ssdPartialScene());
    expect(
      partialEnding(finish(run, { answered: false, budget_ended: true }))?.offer,
    ).toBeUndefined();
    expect(partialEnding(finish(run, { answered: false }))?.said).toBeTruthy();
    expect(partialEnding(finish(run, {}))).toBeNull();
  });
});

describe("requestLinks", () => {
  const WD = "https://allegro.pl/oferta/wd-my-passport-ssd-500gb-usb-c-1050-mb-s-15622093318";

  it("lifts pasted links out of the words as the listings the run read", () => {
    const scene = ssdScene();
    const run = runOf(scene);
    const found = requestLinks(run.spec.request!, [run], scene.pages);
    expect(found?.words).toBe(
      "Which of these is the better buy? Or is there something better under 400 zł?",
    );
    expect(found?.links.map((link) => [link.title, link.host, link.price])).toEqual([
      ["WD My Passport SSD 500GB", "allegro.pl", "359,00 zł"],
      ["ADATA SC610 500GB", "allegro.pl", "342,42 zł"],
    ]);
  });

  it("reads a link the run never opened as its address's words, never as a raw URL", () => {
    const found = requestLinks(`Compare 1) ${WD} 2) https://example.com/`, [], []);
    expect(found?.words).toBe("Compare");
    expect(found?.links.map((link) => link.title)).toEqual([
      "Wd my passport ssd 500gb usb c 1050 mb s",
      "example.com",
    ]);
  });

  it("drops the site from a page's title and keeps at most four listings", () => {
    const read = {
      id: "r",
      turn: 1,
      kind: { kind: "read", url: WD },
      status: "succeeded",
      local: { page_title: "WD My Passport SSD 500GB USB-C - Allegro" },
    } as WorkStepFact;
    const run = { ...runOf(ssdScene()), artifacts: [], steps: [read] };
    expect(requestLinks(WD, [run], [])?.links[0]!.title).toBe("WD My Passport SSD 500GB USB-C");
    const many = Array.from(
      { length: 6 },
      (_, index) => `https://example.com/item-${index}-thing`,
    ).join(" ");
    expect(requestLinks(many, [], [])?.links).toHaveLength(4);
    expect(requestLinks("No links here", [], [])).toBeNull();
  });
});
