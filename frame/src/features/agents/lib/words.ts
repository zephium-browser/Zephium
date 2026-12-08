import * as m from "$shared/i18n/messages";
import type {
  AgentProviderLabelV1,
  AgentRefusalV1,
  AgentStateV1,
  Failure,
  OptionKind,
} from "$shared/ipc/bindings";
import type { SessionAgent, SessionState } from "$domain/sessions";
import type { WorkCounts } from "./turns";

export function agentKind(provider: AgentProviderLabelV1): SessionAgent {
  if (provider.kind === "codex") return "codex";
  if (provider.kind === "claude") return "claude_code";
  return provider.acp_agent === "gemini" ? "gemini" : "acp";
}

export function providerMark(provider: AgentProviderLabelV1) {
  if (provider.kind === "codex") return "open_ai";
  if (provider.kind === "claude") return "anthropic";
  return agentKind(provider) === "gemini" ? "google" : "compatible";
}

export function tileState(state: AgentStateV1): SessionState {
  switch (state.kind) {
    case "ready":
      return "waiting";
    case "stopping":
      return "stopped";
    default:
      return state.kind;
  }
}

export function stateLabel(state: AgentStateV1) {
  switch (state.kind) {
    case "starting":
      return {
        launching: m.agent_launching,
        initializing: m.agent_initializing,
        connecting_tools: m.agent_connecting_tools,
        resuming: m.agent_resuming,
      }[state.value]();
    case "ready":
      return state.value.awake ? m.agent_ready() : m.agent_sleeping();
    case "working":
      return m.agent_working();
    case "needs_you":
      return m.agent_needs_you();
    case "stopping":
      return m.agent_stopping();
    case "stopped":
      return m.agent_stopped();
    case "failed":
      return m.agent_failed();
  }
}

export function failureLabel(failure: Failure) {
  switch (failure.kind) {
    case "exited":
      return m.agent_process_exited();
    case "usage_limit":
      return failure.resets_at
        ? m.agent_usage_reset({ time: failure.resets_at })
        : m.agent_usage_limit();
    default:
      return {
        not_installed: m.agent_missing_provider,
        below_floor: m.agent_below_floor,
        signed_out: m.agent_signed_out_failure,
        folder_missing: m.agent_missing_folder,
        protocol: m.agent_bad_protocol,
        spawn_timeout: m.agent_spawn_timeout,
        first_message_timeout: m.agent_first_message_timeout,
        handshake_timeout: m.agent_handshake_timeout,
        spawn: m.agent_spawn_failed,
        overloaded: m.agent_overloaded,
      }[failure.kind]();
  }
}

export function refusalLabel(reason: AgentRefusalV1) {
  return {
    private: m.agent_private,
    not_found: m.agent_not_found,
    folder: m.agent_invalid_folder,
    admission_timeout: m.agent_admission_timeout,
    folder_timeout: m.agent_folder_timeout,
    create_folder: m.agent_create_folder_failed,
    needs_trust: m.agent_needs_trust,
    full: m.agent_full,
    provider: m.agent_provider_refused,
    page_attachment_unsupported: m.agent_page_attachment_unsupported,
    full_access_confirmation_required: m.agent_full_access_warning,
    invalid: m.agent_invalid,
    busy: m.agent_busy,
    unavailable: m.agent_unavailable,
  }[reason]();
}

export function secondaryOption(kind: OptionKind) {
  return kind === "deny" || kind === "deny_and_stop" || kind === "cancel";
}

export function fullAccess(mode: string) {
  return mode === "bypassPermissions" || mode === "danger-full-access" || mode === "full_access";
}

/** Why a line between two agents was refused, in the desk's words. */
export function linkRefusal(reason: AgentRefusalV1) {
  switch (reason) {
    case "full":
      return m.desk_link_full();
    case "not_found":
      return m.desk_link_gone();
    case "busy":
    case "unavailable":
    case "admission_timeout":
      return m.desk_link_busy();
    default:
      return m.desk_link_refused();
  }
}

/** A run of work in one line: "Ran 3 commands, read 2 files, edited 3 files". */
export function workSummary(counts: WorkCounts) {
  const parts = [
    counts.commands === 1
      ? m.agent_work_ran_one()
      : counts.commands
        ? m.agent_work_ran({ count: counts.commands })
        : "",
    counts.reads === 1
      ? m.agent_work_read_one()
      : counts.reads
        ? m.agent_work_read({ count: counts.reads })
        : "",
    counts.edits === 1
      ? m.agent_work_edited_one()
      : counts.edits
        ? m.agent_work_edited({ count: counts.edits })
        : "",
    counts.searches === 1
      ? m.agent_work_searched_one()
      : counts.searches
        ? m.agent_work_searched({ count: counts.searches })
        : "",
  ].filter(Boolean);
  const text = parts.length ? parts.join(", ") : m.agent_work_thought();
  const sentence = text.charAt(0).toLocaleUpperCase() + text.slice(1);
  return counts.failed
    ? `${sentence} · ${m.agent_work_failed({ count: counts.failed })}`
    : sentence;
}

/** The other coding agent that reviews this one's work, when there is one. */
export function reviewerFor(provider: AgentProviderLabelV1) {
  if (provider.kind === "codex")
    return { agent: "claude_code", label: "Claude Code", mark: "anthropic" } as const;
  if (provider.kind === "claude")
    return { agent: "codex", label: "Codex", mark: "open_ai" } as const;
  return null;
}

export function effortLabel(effort: string) {
  switch (effort) {
    case "minimal":
      return m.agent_effort_minimal();
    case "low":
      return m.agent_effort_low();
    case "medium":
      return m.agent_effort_medium();
    case "high":
      return m.agent_effort_high();
    case "xhigh":
      return m.agent_effort_xhigh();
    default:
      return effort.charAt(0).toLocaleUpperCase() + effort.slice(1);
  }
}

/** When something last changed, as a person says it: "5 min ago", "yesterday". */
export function whenSaid(at: string, now = Date.now()) {
  const time = Date.parse(at);
  if (!Number.isFinite(time)) return "";
  const seconds = Math.round((time - now) / 1000);
  const format = new Intl.RelativeTimeFormat(undefined, { numeric: "auto", style: "short" });
  const steps: [Intl.RelativeTimeFormatUnit, number][] = [
    ["day", 86_400],
    ["hour", 3_600],
    ["minute", 60],
  ];
  for (const [unit, size] of steps)
    if (Math.abs(seconds) >= size) return format.format(Math.round(seconds / size), unit);
  return format.format(0, "minute");
}

const CLAUDE_MODEL =
  /^claude-(opus|sonnet|haiku|fable)-(\d+)(?:-(\d{1,2}))?(?:-\d{8})?(?:\[1m\])?$/u;

/** The model as people say it: the agent's own label when it lists one, else its id made readable. */
export function modelLabel(model: string, choices: readonly { id: string; label: string }[] = []) {
  const listed = choices.find((choice) => choice.id === model || choice.label === model);
  if (listed && listed.label !== listed.id) return listed.label;
  const claude = CLAUDE_MODEL.exec(model);
  if (!claude) return listed?.label ?? model;
  const [, family, major, minor] = claude;
  return `${family![0]!.toUpperCase()}${family!.slice(1)} ${major}${minor ? `.${minor}` : ""}`;
}
