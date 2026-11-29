import { captureTask as capture } from "$domain/tasks";

/** Adds one task from a line typed anywhere, such as the launcher. Rust reads the
 *  line and files it. Resolves to the title it was saved under, or null when
 *  nothing was saved or native has yet to say. */
export async function captureTask(profile: string, text: string): Promise<string | null> {
  const line = text.trim();
  if (!line) return null;
  const outcome = await capture(profile, line);
  if (outcome.kind === "applied") return outcome.record.draft.title;
  if (outcome.kind === "created") return outcome.records[0]?.draft.title ?? null;
  return null;
}
