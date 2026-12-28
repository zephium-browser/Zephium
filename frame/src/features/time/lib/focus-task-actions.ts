import { taskSession } from "$domain/resources";

/** Marks the task a round was for as done, from the card that shows it. The
 *  Tasks listing is loaded for this alone, so it stays out of the card's
 *  startup graph. */
export function completeFocusTask(profile: string, surface: string, id: string): Promise<boolean> {
  return taskSession(profile, `focus:${surface}`).setStatus(id, "done");
}
