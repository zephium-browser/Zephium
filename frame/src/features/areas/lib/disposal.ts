import type { AreaDisposal } from "$shared/ipc/bindings";

/** What deleting an area takes with it, as far as the frame can count. */
export type Holding = { tasks: number; projects: number; pages: number };

/** The person's choice: an area to move into, the trash, or nothing chosen yet. */
export type Choice = { kind: "move"; to: string } | { kind: "trash" } | null;

export function disposalOf(choice: Choice): AreaDisposal | null {
  if (!choice) return null;
  return choice.kind === "trash" ? "trash" : { move_to: choice.to };
}

/** A choice is ready once it names a live area other than the one leaving, or the trash. */
export function choiceReady(
  choice: Choice,
  leaving: string,
  live: readonly { id: string }[],
): boolean {
  if (!choice) return false;
  if (choice.kind === "trash") return true;
  return choice.to !== leaving && live.some((one) => one.id === choice.to);
}

/** Whether there is anything a disposal moves or trashes. */
export const holdsWork = (holding: Holding) => holding.tasks > 0 || holding.projects > 0;
