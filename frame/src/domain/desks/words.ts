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
