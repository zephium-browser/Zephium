import { dropSpot, overlaps, type CanvasSearchGroup, type Rect } from "$shared/canvas";
import type { WorkEnvironmentSnapshot } from "$shared/ipc/bindings";
import { defaultSize, type CanvasItem, type CanvasPosition, type CanvasView } from "./canvas-model";
import { ownedObjectSize } from "./card-size";
import { ownPlaces } from "./project-environment-board";

// WorkElementPlacement stores legacy desk coordinates in the desk canvas's coordinate format.
export const DESK_ABSOLUTE = 4;

export function searchGroupId(search: string) {
  return `desk-search:${search}`;
}

export function searchHeadOffset(group: CanvasSearchGroup): CanvasPosition {
  return { x: group.head.x - group.box.x, y: group.head.y - group.box.y };
}

export function deskView(
  snapshot: WorkEnvironmentSnapshot,
  view: CanvasView,
  items: readonly CanvasItem[],
  groups: readonly CanvasSearchGroup[],
  request: { id: string; at: Rect } | undefined,
): CanvasView {
  const ids = new Map(
    snapshot.elements.map(({ id, reference }) => [
      reference.kind === "search" ? searchGroupId(reference.search) : id,
      { id, reference },
    ]),
  );
  const saved = new Map(snapshot.view.placements.map((place) => [place.element, place]));
  const sizes: CanvasView["sizes"] = {};
  const wanted = new Map<string, CanvasPosition | undefined>();
  for (const item of items) {
    const element = ids.get(item.id);
    if (!element) continue;
    const place = saved.get(item.id);
    const requested = request?.id === item.id ? request.at : undefined;
    const size =
      requested ??
      (element.reference.kind === "desk_resource" && item.object
        ? ownedObjectSize(item.object.view)
        : defaultSize(item));
    const grow = element.reference.kind === "desk_resource";
    sizes[item.id] = {
      width: place && !grow ? place.width : Math.max(place?.width ?? 0, size.width),
      height: place && !grow ? place.height : Math.max(place?.height ?? 0, size.height),
    };
    wanted.set(item.id, place ?? requested);
  }
  for (const group of groups) {
    const element = ids.get(group.id);
    const place = element && saved.get(element.id);
    const offset = searchHeadOffset(group);
    sizes[group.id] = { width: group.box.width, height: group.box.height };
    wanted.set(
      group.id,
      place
        ? place.revision === DESK_ABSOLUTE
          ? { x: place.x - offset.x, y: place.y - offset.y }
          : place
        : group.box,
    );
  }
  const positions: CanvasView["positions"] = {};
  const taken: Rect[] = [];
  const collisions: [string, Rect][] = [];
  const loose: string[] = [];
  for (const [id, point] of wanted) {
    if (!point) {
      loose.push(id);
      continue;
    }
    const rect = { ...point, ...sizes[id]! };
    // Keep every existing free place before assigning space to overlapping ones.
    if (taken.some((other) => overlaps(rect, other))) collisions.push([id, rect]);
    else {
      positions[id] = { x: point.x, y: point.y };
      taken.push(rect);
    }
  }
  for (const [id, rect] of collisions) {
    const point = dropSpot(rect, taken) ?? rect;
    positions[id] = { x: point.x, y: point.y };
    taken.push({ ...rect, ...point });
  }
  return { ...view, positions: ownPlaces(positions, sizes, [], loose), sizes };
}
