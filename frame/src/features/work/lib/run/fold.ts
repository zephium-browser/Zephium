import type { WorkEnvironmentSnapshot, WorkRuntimeProjection } from "$shared/ipc/bindings";
import { isLive } from "../agent-steps";
import { threadOf } from "../project-environment-thread";
import { ulidTime } from "../ulid-time";

/**
 * The requests a desk draws folded: every finished run under a request asked
 * since `since`, as a newer search folds the maps under it, unless the person
 * opened it again. A desk opened anew shows its runs as they were left.
 */
export function deskFolds(
  snapshot: WorkEnvironmentSnapshot,
  objectives: ReadonlyMap<string, WorkRuntimeProjection>,
  since: number,
  opened: ReadonlySet<string> = new Set(),
): Set<string> {
  const settled: { card: string; at: number }[] = [];
  let newest = -Infinity;
  for (const element of snapshot.elements) {
    if (element.reference.kind !== "objective") continue;
    const projection = objectives.get(element.reference.objective);
    if (!projection) continue;
    for (const draft of threadOf(element.id, projection)) {
      const first = draft.executions[0];
      if (!first) continue;
      const asked = ulidTime(first)?.getTime() ?? -Infinity;
      if (asked >= since) newest = Math.max(newest, asked);
      const live = projection.executions.some(
        (run) => draft.executions.includes(run.id) && isLive(projection, run),
      );
      if (!live) settled.push({ card: draft.card, at: asked });
    }
  }
  return new Set(
    settled.flatMap(({ card, at }) => (at < newest && !opened.has(card) ? [card] : [])),
  );
}
