import type {
  WorkEnvironmentSnapshot,
  WorkPageV1,
  WorkRuntimeProjection,
} from "$shared/ipc/bindings";
import type { DeskRunView } from "$shared/canvas";
import { isLive } from "../agent-steps";
import { threadOf } from "../project-environment-thread";
import { ulidTime } from "../ulid-time";
import { runLight } from "./light";

/**
 * Every agent request on a desk, oldest first, as its stack shows it when it
 * is not the open run. A run whose id tells no time is as old as its work,
 * its follow-ups a moment later each, in the order they were asked.
 */
export function deskRuns(
  snapshot: WorkEnvironmentSnapshot,
  objectives: ReadonlyMap<string, WorkRuntimeProjection>,
  recorded: (work: string) => readonly WorkPageV1[] = () => [],
): DeskRunView[] {
  const runs: DeskRunView[] = [];
  for (const element of snapshot.elements) {
    if (element.reference.kind !== "objective") continue;
    const work = element.reference.objective;
    const projection = objectives.get(work);
    if (!projection) continue;
    const since = ulidTime(work)?.getTime() ?? 0;
    for (const [step, draft] of threadOf(element.id, projection).entries()) {
      const executions = projection.executions.filter((run) => draft.executions.includes(run.id));
      const first = executions[0];
      const last = executions.at(-1);
      const pages = recorded(work);
      const light = last ? runLight(last, pages) : null;
      // A follow-up that found no picture keeps the one its run found before it.
      const picture =
        light?.picture ??
        executions
          .slice(0, -1)
          .reverse()
          .map((run) => runLight(run, pages).picture)
          .find(Boolean) ??
        null;
      runs.push({
        card: draft.card,
        work,
        element: element.id,
        at: (first && ulidTime(first.id)?.getTime()) || since + step,
        request: draft.request,
        headline: light?.headline ?? null,
        picture,
        live: executions.some((run) => isLive(projection, run)),
      });
    }
  }
  // A stable sort: runs asked at the same time keep the order they were asked in.
  return runs.sort((a, b) => a.at - b.at);
}
