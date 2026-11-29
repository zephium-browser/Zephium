import * as m from "$shared/i18n/messages";

const PREFIX = /^(?:task|t):\s+/iu;

/** The words after `task:` or `t:`, or null when the line is not a task command. */
export function isTaskCommand(text: string): string | null {
  const match = PREFIX.exec(text);
  return match ? text.slice(match[0].length) : null;
}

/** What the field registers for "task: …": its command row and the prefix it inserts.
 *  The preview is a compact `CaptureLine` over the matched words; Enter commits it with
 *  no context, so it lands in the Inbox unless a `#` says otherwise. */
type TaskCommand = {
  readonly prefix: string;
  readonly label: string;
  match: (text: string) => string | null;
};

export const taskCommand: TaskCommand = {
  prefix: "task: ",
  get label() {
    return m.capture_field_new();
  },
  match: isTaskCommand,
};
