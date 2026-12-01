const WITHOUT_AGENTS = ["welcome", "import", "essentials", "basics", "desk", "ready"] as const;
const WITH_AGENTS = [
  "welcome",
  "import",
  "essentials",
  "basics",
  "desk",
  "agents",
  "ready",
] as const;

export type Step = (typeof WITH_AGENTS)[number];

export function stepsFor(agents: boolean): readonly Step[] {
  return agents ? WITH_AGENTS : WITHOUT_AGENTS;
}

export function countedSteps(agents: boolean): readonly Step[] {
  return stepsFor(agents).filter((step) => step !== "welcome" && step !== "essentials");
}

export function position(step: Step, agents: boolean) {
  const counted = countedSteps(agents);
  return { at: counted.indexOf(step === "essentials" ? "import" : step) + 1, of: counted.length };
}

export function neighbour(step: Step, by: 1 | -1, agents: boolean): Step | undefined {
  if (by === -1 && step === "basics") return "import";
  const steps = stepsFor(agents);
  const next = steps[steps.indexOf(step) + by];
  return next === "welcome" ? undefined : next;
}
