import * as m from "$shared/i18n/messages";
import type { AskRefusal } from "./model";

const words = {
  running: m.desk_agent_refused_running,
  full: m.desk_agent_refused_full,
  model: m.desk_agent_refused_model,
  busy: m.desk_agent_refused_busy,
  unknown: m.desk_agent_refused_unknown,
  private: m.desk_agent_refused_private,
  ai_off: m.desk_agent_refused_ai_off,
  not_found: m.desk_agent_refused_not_found,
  invalid: m.desk_agent_refused_invalid,
  not_waiting: m.desk_agent_refused_not_waiting,
  expired: m.agent_ask_expired,
} satisfies Record<AskRefusal, () => string>;

function known(value: unknown): value is AskRefusal {
  return typeof value === "string" && Object.hasOwn(words, value);
}

export function refusalOf(value: unknown): AskRefusal {
  return known(value) ? value : "unknown";
}

export function refusalText(refusal: AskRefusal | "ipc"): string {
  return refusal === "ipc" ? m.desk_agent_failed() : words[refusalOf(refusal)]();
}
