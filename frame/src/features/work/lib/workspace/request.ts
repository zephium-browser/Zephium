import type { WorkEnvironmentSession } from "$domain/work-environment";
import type { WorkContextSelectionV1, WorkEnvironmentSnapshot } from "$shared/ipc/bindings";

/** Preserve the selected revisions and the original scope. Never add the current selection on retry. */
export function remainingContext(
  snapshot: WorkEnvironmentSnapshot | null,
  context: WorkContextSelectionV1 | null,
  revisions?: WorkContextSelectionV1["items"],
): WorkContextSelectionV1 | null {
  if (!context || snapshot?.id !== context.environment) return null;
  const items = context.items.filter(
    (item) =>
      snapshot.elements.some((element) => element.id === item.element) &&
      (!revisions ||
        revisions.some(
          (known) => known.element === item.element && known.revision === item.revision,
        )),
  );
  if (items.length === context.items.length) return context;
  return items.length || context.tabs || context.blocks ? { ...context, items } : null;
}

function requestCard(snapshot: WorkEnvironmentSnapshot | null, objective: string) {
  return snapshot?.elements.find(
    (element) =>
      element.reference.kind === "objective" && element.reference.objective === objective,
  )?.id;
}

function linked(snapshot: WorkEnvironmentSnapshot | null, from: string, to: string) {
  return (
    from === to ||
    snapshot?.relations?.some(
      (relation) => relation.kind === "uses" && relation.from === from && relation.to === to,
    )
  );
}

export function requestReady(
  snapshot: WorkEnvironmentSnapshot | null,
  objective: string,
  context: WorkContextSelectionV1 | null,
): boolean {
  const card = requestCard(snapshot, objective);
  return (
    !!card &&
    remainingContext(snapshot, context) === context &&
    (!context || context.items.every((item) => linked(snapshot, card, item.element)))
  );
}

/** A previous receipt can't tell us whether the card or its links are still on the canvas. */
export async function connectRequest(
  session: Pick<WorkEnvironmentSession, "snapshot" | "flushView" | "edit">,
  objective: string,
  context: WorkContextSelectionV1 | null,
  active: () => boolean,
): Promise<boolean> {
  const current = () => active() && remainingContext(session.snapshot, context) === context;
  if (!current()) return false;
  if (!requestCard(session.snapshot, objective)) {
    if (!(await session.flushView()) || !current()) return false;
    if (
      !requestCard(session.snapshot, objective) &&
      !(await session.edit({
        kind: "add",
        reference: { kind: "objective", objective },
        area: null,
      }))
    )
      return false;
    if (!current()) return false;
  }
  const card = requestCard(session.snapshot, objective);
  if (!card) return false;
  for (const item of context?.items ?? []) {
    if (linked(session.snapshot, card, item.element)) continue;
    if (
      !(await session.edit({
        kind: "relate",
        from: card,
        to: item.element,
        relation: "uses",
      }))
    )
      return false;
    if (!current() || requestCard(session.snapshot, objective) !== card) return false;
  }
  return requestReady(session.snapshot, objective, context);
}
