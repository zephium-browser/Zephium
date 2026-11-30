const PREFIX = /^(?:task|t):\s+/iu;

/** The words after `task:` or `t:`, or null when the line is not a task command. */
export function isTaskCommand(text: string): string | null {
  const match = PREFIX.exec(text);
  return match ? text.slice(match[0].length) : null;
}
