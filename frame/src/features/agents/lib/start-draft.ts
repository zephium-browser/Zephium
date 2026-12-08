const drafts = new Map<string, string>();

/** Words written while a session started, waiting for its working view. */
export function keepDraft(session: string, text: string) {
  if (text.trim()) drafts.set(session, text);
}

export function takeDraft(session: string) {
  const text = drafts.get(session) ?? "";
  drafts.delete(session);
  return text;
}
