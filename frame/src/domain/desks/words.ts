import * as m from "$shared/i18n/messages";
import type { DeskRefusal } from "./model";

export const deskRefusalText: Record<DeskRefusal, () => string> = {
  running: m.desk_refused_running,
  changed: m.desk_refused_changed,
  busy: m.desk_refused_busy,
  gone: m.desk_refused_gone,
  full: m.desk_refused_full,
  invalid: m.desk_refused_invalid,
  corrupt: m.desk_refused_corrupt,
  unknown: m.desk_outcome_unknown,
};

/** A move, merge or archive refused, said calmly; archiving a busy desk names it. */
export function deskChangeRefusal(refusal: DeskRefusal, name: string, archiving = false): string {
  if (refusal === "running")
    return archiving ? m.desks_archive_running({ name }) : m.desks_move_running();
  if (refusal === "full") return m.desks_move_full();
  if (refusal === "changed") return m.desks_move_changed();
  return deskRefusalText[refusal]();
}
