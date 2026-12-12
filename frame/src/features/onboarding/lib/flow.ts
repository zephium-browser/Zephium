export type Step = "welcome" | "import" | "essentials" | "launcher" | "work" | "ai" | "ready";

export const STEPS: readonly Step[] = [
  "welcome",
  "import",
  "essentials",
  "launcher",
  "work",
  "ai",
  "ready",
];

/** Which feature switches are on, as a run is offered them. */
export type Offered = { work: boolean; ai: boolean };

const BOTH: Offered = { work: true, ai: true };

/** The steps a run walks: Work's step follows Work, and its models follow AI. */
export const stepsFor = ({ work, ai }: Offered): readonly Step[] =>
  STEPS.filter((step) => (step === "work" ? work : step === "ai" ? ai : true));

/** Where a step stands among the ones that count, welcome being the door
 *  rather than a step: 1-based, with the total. */
export function position(step: Step, offered: Offered = BOTH): { at: number; of: number } {
  const counted: Step[] = stepsFor(offered).filter((candidate) => candidate !== "welcome");
  return { at: counted.indexOf(step) + 1, of: counted.length };
}

export function neighbour(step: Step, by: 1 | -1, offered: Offered = BOTH): Step | undefined {
  const steps = stepsFor(offered);
  const next = steps[steps.indexOf(step) + by];
  return next === "welcome" ? undefined : next;
}
