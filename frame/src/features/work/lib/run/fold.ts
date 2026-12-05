import type { WorkEnvironmentSnapshot, WorkRuntimeProjection } from "$shared/ipc/bindings";
import { isLive } from "../agent-steps";
import { threadOf } from "../project-environment-thread";
import { ulidTime } from "../ulid-time";

type Asked = { work: string; at: number; order: number };
/** Whether `a` was asked after `b`: by time, else by its place in the same work's thread. */
const later = (a: Asked, b: Asked) =>
  a.at > b.at || (a.at === b.at && a.work === b.work && a.order > b.order);

/**
 * The requests a desk draws folded: every finished run asked before another,
 * as a newer search folds the maps under it, unless the person opened it again.
 * A desk opened again shows its newest work and folds what came before. A
 * run whose id tells no time is as old as its work, in the order it was asked.
 */
export function deskFolds(
  snapshot: WorkEnvironmentSnapshot,
  objectives: ReadonlyMap<string, WorkRuntimeProjection>,
  opened: ReadonlySet<string> = new Set(),
): Set<string> {
  const asked: Asked[] = [];
  const settled: { card: string; asked: Asked }[] = [];
  for (const element of snapshot.elements) {
    if (element.reference.kind !== "objective") continue;
    const work = element.reference.objective;
    const projection = objectives.get(work);
    if (!projection) continue;
    for (const [order, draft] of threadOf(element.id, projection).entries()) {
      const first = draft.executions[0];
      if (!first) continue;
      const at = (ulidTime(first) ?? ulidTime(work))?.getTime() ?? -Infinity;
      const one = { work, at, order };
      asked.push(one);
      const live = projection.executions.some(
        (run) => draft.executions.includes(run.id) && isLive(projection, run),
      );
      if (!live) settled.push({ card: draft.card, asked: one });
    }
  }
  return new Set(
    settled.flatMap(({ card, asked: one }) =>
      !opened.has(card) && asked.some((other) => later(other, one)) ? [card] : [],
    ),
  );
}
