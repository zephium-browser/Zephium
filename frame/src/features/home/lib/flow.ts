import type { Node } from "@xyflow/svelte";
import type { Point } from "$shared/canvas";
import { flowRoot, moved, type HomeNode, type Laid, type LaidLane } from "./layout";

export type DeskNode = Node<{ item: HomeNode }>;

export function owners(lanes: Laid["lanes"]) {
  const byNode = new Map<string, LaidLane>();
  for (const lane of Object.values(lanes)) {
    for (const node of lane.nodes) byNode.set(node, lane);
  }
  return byNode;
}

export function freeze(next: Laid, previous: Laid, dragging: ReadonlyMap<string, Point>): Laid {
  const lanes = Object.assign(Object.create(null) as Record<string, LaidLane>, next.lanes);
  const frozen = new Set<string>();
  const previousNodes = new Set<string>();
  for (const [id, lane] of Object.entries(previous.lanes)) {
    const root = flowRoot(lane);
    if (!root || !dragging.has(root)) continue;
    frozen.add(id);
    for (const node of lane.nodes) previousNodes.add(node);
    lanes[id] = lane;
  }
  const replaced = new Map<string, string>();
  const members = new Map<string, string>();
  for (const id of frozen) {
    for (const node of next.lanes[id]?.nodes ?? []) replaced.set(node, id);
    for (const node of previous.lanes[id]?.nodes ?? []) members.set(node, id);
  }
  function merge<T>(latest: readonly T[], older: readonly T[], key: (item: T) => string) {
    const groups = new Map<string, T[]>();
    for (const item of older) {
      const id = members.get(key(item));
      if (id === undefined) continue;
      const group = groups.get(id);
      if (group) group.push(item);
      else groups.set(id, [item]);
    }
    const result = latest.flatMap((item) => {
      const id = replaced.get(key(item));
      if (id === undefined) return [item];
      const group = groups.get(id) ?? [];
      groups.delete(id);
      return group;
    });
    return result.concat(...groups.values());
  }
  const stops = merge(next.stops, previous.stops, (stop) => stop.node);
  return {
    ...next,
    lanes,
    nodes: merge(next.nodes, previous.nodes, (node) => node.id),
    stops,
    first: stops.some((stop) => stop.id === next.first) ? next.first : previous.first,
    parents: new Map([
      ...[...next.parents].filter(([child]) => !replaced.has(child)),
      ...[...previous.parents].filter(([child]) => previousNodes.has(child)),
    ]),
  };
}

export function reconcile(
  laid: Laid,
  previous: DeskNode[],
  dragging: ReadonlyMap<string, Point>,
  selected: readonly string[],
): DeskNode[] {
  const existing = new Map(previous.map((node) => [node.id, node]));
  const byNode = new Map(laid.nodes.map((node) => [node.id, node]));
  const groups = owners(laid.lanes);
  const seen = new Set<string>();
  const signatures = new WeakMap<object, string>();
  function signature(value: object) {
    const found = signatures.get(value);
    if (found !== undefined) return found;
    const encoded = JSON.stringify(value);
    signatures.set(value, encoded);
    return encoded;
  }
  function sameItem(previous: HomeNode, next: HomeNode) {
    if (previous === next) return true;
    if (previous.kind !== next.kind || previous.id !== next.id) return false;
    const before: Record<string, unknown> = previous;
    return Object.entries(next).every(([key, value]) => {
      const old = before[key];
      return (
        key === "box" ||
        value === old ||
        (value &&
          old &&
          typeof value === "object" &&
          typeof old === "object" &&
          signature(value) === signature(old))
      );
    });
  }
  const nodes: DeskNode[] = [];
  function add(item: HomeNode, root?: string, head?: HomeNode) {
    const isHead = root !== undefined && head?.id === item.id;
    const parentId = isHead ? undefined : root;
    const id = isHead ? root : item.id;
    if (seen.has(id)) return;
    seen.add(id);
    const offset = isHead ? dragging.get(id) : undefined;
    const position = offset
      ? moved(item.box, offset)
      : parentId && head
        ? { x: item.box.x - head.box.x, y: item.box.y - head.box.y }
        : item.box;
    const old = existing.get(id);
    const className = isHead
      ? selected.includes(id)
        ? "desk-head nopan desk-picked"
        : "desk-head nopan"
      : undefined;
    const { width, height } = item.box;
    if (
      old &&
      old.parentId === parentId &&
      old.class === className &&
      old.position.x === position.x &&
      old.position.y === position.y &&
      old.width === width &&
      old.height === height &&
      sameItem(old.data.item, item)
    ) {
      nodes.push(old);
      return;
    }
    nodes.push({
      ...old,
      id,
      type: item.kind,
      parentId,
      width,
      height,
      position: { x: position.x, y: position.y },
      data: { item },
      class: className,
      draggable: false,
      selectable: false,
      focusable: false,
      zIndex: item.kind === "lines" ? 0 : isHead ? 1 : 3,
      style: item.kind === "lines" ? "pointer-events: none" : undefined,
    });
  }
  for (const item of laid.nodes) {
    const lane = groups.get(item.id);
    const root = lane && flowRoot(lane);
    const head = lane?.root ? byNode.get(lane.root) : undefined;
    if (root && head) add(head, root, head);
    add(item, root, head);
  }
  return nodes;
}
