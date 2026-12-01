import type { WorkEnvironmentSnapshot } from "$shared/ipc/bindings";

export function adopt(snapshot: WorkEnvironmentSnapshot, empty: ReadonlySet<string> = new Set()) {
  const loose = snapshot.elements.filter((e) => e.area === null && e.reference.kind !== "search");
  const remove = loose.filter(
    (e) =>
      empty.has(e.id) && (e.reference.kind === "desk_resource" || e.reference.kind === "resource"),
  );
  const byId = new Map(loose.map((e) => [e.id, e]));
  const remaining = new Set(byId.keys());
  for (const e of remove) remaining.delete(e.id);
  const groups: { objective: string | null; area: string | null; elements: string[] }[] = [];
  const uses = new Map<string, string[]>();
  for (const relation of snapshot.relations ?? []) {
    if (relation.kind !== "uses") continue;
    const targets = uses.get(relation.from);
    if (targets) targets.push(relation.to);
    else uses.set(relation.from, [relation.to]);
  }
  // Already assigned objectives also claim their remaining outputs after an interrupted adoption.
  for (const root of snapshot.elements) {
    if (root.reference.kind !== "objective") continue;
    const objective = root.reference.objective;
    const members = snapshot.elements.filter(
      (e) => e.reference.objective === objective && (e.area === null || e.area === root.area),
    );
    const ids = new Set([root.id, ...members.map((e) => e.id)]);
    for (const id of ids) {
      for (const to of uses.get(id) ?? []) {
        const target = byId.get(to);
        if (target && (!target.reference.objective || target.reference.objective === objective))
          ids.add(to);
      }
    }
    const elements = [...ids].filter((id) => remaining.delete(id));
    if (elements.length) groups.push({ objective, area: root.area, elements });
  }
  if (remaining.size) groups.push({ objective: null, area: null, elements: [...remaining] });
  return { groups, remove: remove.map((e) => e.id) };
}
