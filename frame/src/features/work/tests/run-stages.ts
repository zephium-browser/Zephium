import type { BoardScene } from "./board-fixtures";

/**
 * The first run caught at its `at`-th read: parts with steps still ahead are
 * running, the step itself is live, and only what was made so far is shown.
 */
export function midRun(loaded: BoardScene, at: number, only = 1): BoardScene {
  const objectives = new Map(
    [...loaded.objectives].map(([id, projection]) => {
      const copy = structuredClone(projection);
      copy.executions = copy.executions.slice(0, only);
      const execution = copy.executions.at(-1);
      const steps = execution?.steps ?? [];
      const reads = steps.flatMap((step, index) => (step.kind.kind === "read" ? [index] : []));
      const cut = reads[Math.min(at, reads.length - 1)];
      if (execution && cut !== undefined) {
        const ahead = new Set(steps.slice(cut).flatMap((step) => (step.part ? [step.part] : [])));
        execution.status = "running";
        execution.steps = steps.slice(0, cut + 1);
        execution.steps[cut] = { ...execution.steps[cut]!, status: "running" };
        const lastSearch = execution.steps.findLastIndex((step) => step.kind.kind === "search");
        if (lastSearch >= 0 && execution.steps[lastSearch]!.part !== execution.steps[cut]!.part)
          execution.steps[lastSearch] = { ...execution.steps[lastSearch]!, status: "running" };
        execution.parts = (execution.parts ?? []).map((part) =>
          ahead.has(part.id) || !part.ended_ms
            ? { ...part, state: "running", summary: null, ended_ms: null }
            : part,
        );
        execution.artifacts = execution.artifacts.filter((artifact) =>
          execution.steps!.some((step) => step.artifacts?.includes(artifact.id)),
        );
      }
      return [id, copy] as const;
    }),
  );
  return { ...loaded, objectives };
}

/** The first run as it starts: the lead thinking, no parts yet, the answer on its way. */
export function thinking(loaded: BoardScene): BoardScene {
  const objectives = new Map(
    [...loaded.objectives].map(([id, projection]) => {
      const copy = structuredClone(projection);
      copy.executions = copy.executions.slice(0, 1);
      const execution = copy.executions[0]!;
      execution.status = "running";
      execution.steps = (execution.steps ?? []).slice(0, 1).map((step) => ({
        ...step,
        status: "running" as const,
      }));
      execution.parts = [];
      execution.artifacts = [];
      return [id, copy] as const;
    }),
  );
  return { ...loaded, objectives };
}
