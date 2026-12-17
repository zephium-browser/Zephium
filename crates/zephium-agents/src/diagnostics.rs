use crate::{bounds, Provider, StartSpec, State};
use std::{fmt, io::Write, process::ExitStatus};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionStep {
    Locate,
    Spawn,
    Handshake(&'static str),
    FirstMessage,
    Session,
}

impl fmt::Display for SessionStep {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Locate => "locate",
            Self::Spawn => "spawn",
            Self::Handshake(method) => method,
            Self::FirstMessage => "first message",
            Self::Session => "session",
        })
    }
}

#[derive(Clone, Copy)]
pub(crate) struct SessionLog {
    id: ulid::Ulid,
    provider: &'static str,
}

impl SessionLog {
    pub fn new(spec: &StartSpec) -> Self {
        Self {
            id: spec.id.0,
            provider: match spec.provider {
                Provider::Claude => "claude",
                Provider::Codex => "codex",
                Provider::Acp { .. } => "acp",
            },
        }
    }

    pub fn write(self, message: fmt::Arguments<'_>) {
        let _ = writeln!(
            std::io::stderr().lock(),
            "agent session={} provider={} {message}",
            self.id,
            self.provider
        );
    }

    pub fn state(self, state: &State) {
        let phase = match state {
            State::Starting(phase) => return self.write(format_args!("phase={phase:?}")),
            State::Ready { awake: true } => "ready",
            State::Ready { awake: false } => "sleeping",
            State::Working { .. } => "working",
            State::NeedsYou { .. } => "needs_you",
            State::Stopping => "stopping",
            State::Stopped(_) => "stopped",
            State::Failed(_) => "failed",
        };
        self.write(format_args!("phase={phase}"))
    }

    pub fn exit(self, status: ExitStatus) {
        #[cfg(unix)]
        let signal = std::os::unix::process::ExitStatusExt::signal(&status);
        #[cfg(not(unix))]
        let signal: Option<i32> = None;
        self.write(format_args!(
            "exit code={:?} signal={signal:?}",
            status.code()
        ));
    }
}

pub(crate) fn stderr_line(bytes: &[u8]) -> Option<String> {
    let end = bytes.iter().rposition(|b| !b.is_ascii_whitespace())? + 1;
    let start = bytes[..end]
        .iter()
        .rposition(|b| *b == b'\n')
        .map_or(0, |i| i + 1);
    let line = std::str::from_utf8(&bytes[start..end]).ok().map(str::trim);
    // Free-form provider output can quote an entire prompt or an unmarked credential.
    // Keep only diagnostic phrases, including when the ring starts mid-line.
    let safe = line.filter(|s| {
        !(s.len() > 512
            || start == 0 && bytes.len() == bounds::STDERR
            || zephium_agentic::contains_recognized_secret(s))
    });
    if let Some(line) = safe {
        let lower = line.to_ascii_lowercase();
        for phrase in [
            "unsupported --permission-prompt-tool stdio",
            "no such file or directory",
            "connection refused",
            "connection reset",
            "permission denied",
            "access is denied",
            "invalid argument",
            "timed out",
            "unexpected eof",
            "broken pipe",
        ] {
            if let Some((before, after)) = lower.split_once(phrase) {
                let before = if before.is_empty() { "" } else { "[redacted] " };
                let after = if after.is_empty() { "" } else { " [redacted]" };
                return Some(format!("{before}{phrase}{after}"));
            }
        }
    }
    Some("[redacted]".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_known_diagnostics_from_the_last_line_survive() {
        for (input, expected) in [
            (
                &b"private prompt\npermission denied: /Users/A Person/file\n"[..],
                "permission denied [redacted]",
            ),
            (
                br"C:\My Private Files\token: broken pipe",
                "[redacted] broken pipe",
            ),
            (b"Bearer inertFixtureValue: broken pipe", "[redacted]"),
            (b"a prompt and an opaque token", "[redacted]"),
            (b"invalid: \xff", "[redacted]"),
        ] {
            assert_eq!(stderr_line(input).as_deref(), Some(expected));
        }
        assert!(stderr_line(b"\r\n").is_none());
        let mut truncated = vec![b'x'; bounds::STDERR];
        truncated[..11].copy_from_slice(b"broken pipe");
        assert_eq!(stderr_line(&truncated).as_deref(), Some("[redacted]"));
    }
}
