import * as m from "$shared/i18n/messages";
import type { GithubErrorV1, GithubPausedReasonV1 } from "$shared/ipc/bindings";

type Status = {
  status: { state: string; login: string | null; paused: GithubPausedReasonV1 | null } | null;
  error: GithubErrorV1 | null;
};

/** One line saying where the connection stands, for a row that only points at it. */
export function githubLine(session: Status | null): string {
  const status = session?.status;
  if (!status) return session?.error ? m.github_status_failed() : m.area_github_checking();
  if (status.state === "connected")
    return status.login
      ? m.github_connected_as({ login: status.login })
      : m.area_github_connected();
  if (status.state === "paused") return m.github_paused();
  return m.area_github_disconnected();
}

export const PAUSED_WORDS: Record<GithubPausedReasonV1, () => string> = {
  awaiting_approval: m.github_paused_awaiting_approval,
  inaccessible: m.github_paused_inaccessible,
  missing: m.github_paused_missing,
  signed_out: m.github_paused_signed_out,
};

/** What went wrong, in the person's words. `import` is reading the GitHub CLI's sign-in. */
export function githubProblem(error: GithubErrorV1, during: "device" | "import" | "other"): string {
  switch (error.kind) {
    case "expired":
      return m.github_expired();
    case "declined":
      return m.github_declined();
    case "private":
      return m.github_private();
    case "not_configured":
      return m.github_not_configured_short();
    case "pending":
      return m.github_waiting();
    case "unavailable":
      return during === "import" ? m.github_cli_unreadable() : m.github_unavailable();
    case "github":
      switch (error.error) {
        case "auth":
          return during === "import" ? m.github_cli_signed_out() : m.github_auth();
        case "not_found":
          return during === "import" ? m.github_cli_missing() : m.github_unavailable();
        case "forbidden":
          return m.github_forbidden();
        case "rate":
          return m.github_rate();
        case "offline":
          return m.github_offline();
        case "invalid":
          return m.github_invalid();
      }
  }
}
