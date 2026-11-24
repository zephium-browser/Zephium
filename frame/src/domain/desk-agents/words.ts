import * as m from "$shared/i18n/messages";
import type { AskRefusal } from "./model";

export const agentRefusalText: Record<AskRefusal, () => string> = {
  running: m.desk_agent_refused_running,
  full: m.desk_agent_refused_full,
  model: m.desk_agent_refused_model,
  busy: m.desk_agent_refused_busy,
  unknown: m.desk_agent_refused_unknown,
};
