import * as m from "$shared/i18n/messages";
import type {
  AgentProviderLabelV1,
  AgentRefusalV1,
  AgentStateV1,
  Failure,
  OptionKind,
} from "$shared/ipc/bindings";
import type { SessionAgent, SessionState } from "$domain/sessions";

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
      if (failure.code !== null) return m.agent_exit_code({ code: failure.code });
      if (failure.signal !== null) return m.agent_exit_signal({ signal: failure.signal });
      return m.agent_process_exited();
    case "usage_limit":
      return failure.resets_at
        ? m.agent_usage_reset({ time: failure.resets_at })
        : m.agent_usage_limit();
    default:
      return {
        not_installed: m.agent_missing_provider,
        below_floor: m.agent_below_floor,
        signed_out: m.agent_signed_out,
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
