import type { StageFocus } from "$domain/work-environment";
import type { SessionTile } from "$domain/sessions";
import { bounds, centreOn, type CanvasSearchGroup, type Point, type Rect } from "$shared/canvas";
import type { WorkEnvironmentSnapshot, WorkRuntimeProjection } from "$shared/ipc/bindings";
import type { WorkStage } from "../project-environment-thread";
import { ulidTime } from "../ulid-time";

export function stageSnapshot(
  snapshot: WorkEnvironmentSnapshot,
  focus: StageFocus,
  hidden: ReadonlySet<string>,
) {
  const elements = snapshot.elements.filter(
    ({ id, area, reference }) =>
      !hidden.has(id) &&
      (focus?.kind === "task"
        ? area === focus.area
        : focus?.kind === "search" &&
          reference.kind === "search" &&
          (id === focus.element || reference.search === focus.element)),
  );
  const ids = new Set(elements.map((element) => element.id));
  return {
    ...snapshot,
    elements,
    areas: snapshot.areas.filter((record) => focus?.kind === "task" && record.id === focus.area),
    view: {
      ...snapshot.view,
      areas: [],
      placements: snapshot.view.placements.filter((place) => ids.has(place.element)),
    },
    decisions: (snapshot.decisions ?? []).filter((decision) => ids.has(decision.element)),
    relations: (snapshot.relations ?? []).filter((r) => ids.has(r.from) && ids.has(r.to)),
  };
}

type LaneContent =
  | { kind: "run"; run: WorkStage }
  | { kind: "session"; tile: SessionTile }
  | { kind: "search"; group: CanvasSearchGroup };
type Lane = {
  id: string;
  text: string;
  at: number;
  settled: boolean;
  live: boolean;
  failed?: boolean;
  height: number;
  content: LaneContent;
};

export function taskLanes(
  runs: readonly WorkStage[],
  tiles: readonly SessionTile[],
  groups: readonly CanvasSearchGroup[],
  projections: ReadonlyMap<string, WorkRuntimeProjection>,
  opened: ReadonlySet<string>,
) {
  const lanes: Lane[] = [];
  for (const run of runs) {
    const projection = projections.get(run.objective);
    const last = projection?.executions.find((e) => e.id === run.executions.at(-1));
    lanes.push({
      id: run.card,
      text: run.request,
      at: ulidTime(run.executions[0] ?? run.element)?.getTime() ?? 0,
      live: run.live,
      failed: last?.status === "failed",
      settled:
        !run.live &&
        (last?.status === "completed" || last?.status === "cancelled") &&
        !(projection?.work.status === "needs_input" && last === projection.executions.at(-1)) &&
        !run.parts.some((p) => p.ask || p.state === "waiting"),
      height: Math.max(run.place.height, run.lane.extent - run.place.y),
      content: { kind: "run", run },
    });
  }
  for (const tile of tiles)
    lanes.push({
      id: `session-request:${tile.id}`,
      text: tile.request || tile.title,
      at: tile.startedAt,
      live: tile.state === "working" || tile.state === "starting",
      settled: !tile.ask && (tile.state === "done" || tile.state === "stopped"),
      height: 216,
      content: { kind: "session", tile },
    });
  for (const group of groups)
    lanes.push({
      id: group.id,
      text: group.label,
      at: group.startedAt ?? 0,
      live: group.settled === false,
      settled: group.settled === true,
      height: group.box.height,
      content: { kind: "search", group },
    });
  lanes.sort((a, b) => a.at - b.at);
  let y = 104;
  let previous: boolean | undefined;
  return lanes.map((lane, index) => {
    const foldable = lane.settled && index < lanes.length - 1;
    const folded = foldable && !opened.has(lane.id);
    if (previous !== undefined) y += previous && folded ? 12 : previous || folded ? 24 : 64;
    const top = y;
    previous = folded;
    y += folded ? 40 : lane.height;
    return { ...lane, top, foldable, folded };
  });
}

export function placeStage(run: WorkStage, top: number): WorkStage {
  const dx = 48 - run.place.x,
    dy = top - run.place.y;
  const move = <T extends Point>(p: T): T => ({ ...p, x: p.x + dx, y: p.y + dy });
  const lane = run.lane;
  const rects = Object.fromEntries(Object.entries(lane.rects).map(([id, r]) => [id, move(r)]));
  return {
    ...run,
    place: move(run.place),
    targets: Object.fromEntries(Object.entries(run.targets).map(([id, p]) => [id, move(p)])),
    lane: {
      ...lane,
      rects,
      extent: lane.extent + dy,
      requestEnd: lane.requestEnd + dx,
      box: move(lane.box),
      corner: move(lane.corner),
      board: move(lane.board),
      lines: lane.lines.map((line) => ({
        ...line,
        points: line.points.map(move),
        laid: { source: move(line.laid.source), target: move(line.laid.target) },
      })),
    },
  };
}

export function focusView(
  poi: Rect,
  head: Rect | null,
  room: { width: number; height: number; top: number; bottom: number },
  reset = false,
) {
  const pair = head && bounds([head, poi]);
  const fit =
    pair &&
    Math.min(
      1,
      (room.width - 96) / pair.width,
      (room.height - room.top - room.bottom) / pair.height,
    );
  return pair && fit && fit >= (reset ? 1 : 0.85)
    ? centreOn(pair, room, fit)
    : centreOn(poi, room, 1);
}

export function zoomFold() {
  let start = -Infinity,
    delta = 0,
    ticks = 0;
  return (zoom: number, fraction: number, now: number) => {
    if (![zoom, fraction, now].every(Number.isFinite)) {
      start = -Infinity;
      delta = ticks = 0;
      return false;
    }
    if (zoom > 0.45 || fraction <= 0 || now < start || now - start > 600) {
      start = now;
      delta = 0;
      ticks = 0;
    }
    if (zoom > 0.45 || fraction <= 0) return false;
    delta += fraction;
    return ++ticks > 1 && delta >= -Math.log(0.7);
  };
}
