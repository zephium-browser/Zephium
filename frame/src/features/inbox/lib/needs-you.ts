import * as m from "$shared/i18n/messages";

/** The left side's one line for what waits on the person: nothing when nothing does. */
export const needsYouLine = (count: number): string | null =>
  count <= 0 ? null : count === 1 ? m.needs_you_row_one() : m.needs_you_row({ count });
