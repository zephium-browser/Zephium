//! Compatibility with the 1.0 launch protocol. The receiving thread owns
//! the endpoint until process exit, including asynchronous engine shutdown.
use super::{external_target, Request, Sender, Target, MAX_EXTERNAL_TARGETS};
use std::io;

#[cfg(target_os = "macos")]
#[path = "legacy/mac.rs"]
mod platform;
#[cfg(windows)]
#[path = "legacy/windows.rs"]
mod platform;

const LIMIT: usize = 64 * 1024;
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Failure {
    Running,
    Unavailable,
}
impl From<io::Error> for Failure {
    fn from(_: io::Error) -> Self {
        Self::Unavailable
    }
}

/// Called by the installed stable shell only, on a blocking worker.
fn claim(send: Sender<Request>) -> Result<(), Failure> {
    if cfg!(any(test, debug_assertions)) {
        return Err(Failure::Unavailable);
    }
    platform::claim(send)
}

fn decode(data: &[u8], windows: bool) -> Option<Request> {
    if data.len() > LIMIT {
        return None;
    }
    let text = std::str::from_utf8(data).ok()?;
    let (argv, delimiter) = if windows {
        let text = text.strip_suffix('\0')?;
        if text.contains('\0') {
            return None;
        }
        (text.split_once('|')?.1, '|')
    } else {
        let (cwd, args) = text.split_once("\0\0")?;
        if cwd.contains('\0') {
            return None;
        }
        (args, '\0')
    };
    let mut args = argv.split(delimiter);
    if args.next()?.is_empty() {
        return None;
    }
    let pages = args
        .filter(|a| !a.chars().any(char::is_control))
        .filter_map(external_target)
        .take(MAX_EXTERNAL_TARGETS)
        .map(Target::Page)
        .collect();
    Some(Request::Show(pages))
}

#[test]
fn legacy_launch_accepts_only_web_links_and_bounded_frames() {
    for (bytes, win) in [
        (
            b"/tmp\0\0bin\0--private\0file:///a\0https://example.org/".as_slice(),
            false,
        ),
        (b"x|bin|--private|file:///a|https://example.org/\0", true),
    ] {
        let Some(Request::Show(targets)) = decode(bytes, win) else {
            panic!()
        };
        assert!(
            matches!(targets.as_slice(), [Target::Page(url)] if url.host_str()==Some("example.org"))
        );
    }
    assert!(matches!(decode(b"cwd|bin\0",true),Some(Request::Show(t)) if t.is_empty()));
    assert!(decode(b"cwd|bin", true).is_none());
    assert!(decode(b"cwd|bin\0|http://a\0", true).is_none());
    assert!(decode(b"\xff", false).is_none());
    assert!(decode(&vec![0; LIMIT + 1], false).is_none());
}

/// Only the packaged release receives this channel. It is consumed on the
/// profile worker before opening a named profile or restoring a web view.
#[derive(Debug)]
pub(crate) struct Gate {
    send: Sender<Request>,
    waiting: async_channel::Sender<&'static str>,
    retry: async_channel::Receiver<()>,
}
impl crate::ProfileDirectory {
    pub fn guard_upgrade(
        &mut self,
        send: Sender<Request>,
        waiting: async_channel::Sender<&'static str>,
        retry: async_channel::Receiver<()>,
    ) {
        if !cfg!(any(test, debug_assertions)) && !self.temporary {
            self.gate = Some(Gate {
                send,
                waiting,
                retry,
            });
        }
    }
}

impl Gate {
    pub(crate) fn acquire(self, quiet: impl FnOnce()) -> anyhow::Result<()> {
        self.acquire_with(quiet, || claim(self.send.clone()))
    }

    fn acquire_with(
        &self,
        quiet: impl FnOnce(),
        mut attempt: impl FnMut() -> Result<(), Failure>,
    ) -> anyhow::Result<()> {
        use std::time::{Duration, Instant};
        let mut quiet = Some(quiet);
        let mut deadline = None;
        loop {
            match attempt() {
                Ok(()) => return Ok(()),
                Err(Failure::Unavailable) => {
                    eprintln!(
                        "Zephium 1.0 launch protection is unavailable. Continuing without it."
                    );
                    return Ok(());
                }
                Err(Failure::Running) => {}
            }
            if let Some(begin) = quiet.take() {
                begin();
                deadline = Some(Instant::now() + Duration::from_secs(2));
            }
            let mut delay = Duration::from_millis(650);
            if let Some(until) = deadline {
                if let Some(left) = until.checked_duration_since(Instant::now()) {
                    delay = delay.min(left);
                } else {
                    let _ = self.waiting.try_send(crate::migration::BUSY);
                    deadline = None;
                }
            }
            let cancelled = tokio::runtime::Handle::current().block_on(async {
                matches!(
                    tokio::time::timeout(delay, self.retry.recv()).await,
                    Ok(Err(_))
                )
            });
            anyhow::ensure!(!cancelled, "opening cancelled");
        }
    }
}

#[tokio::test]
async fn upgrade_handoff_stays_quiet_then_retries_until_the_previous_process_exits() {
    tokio::task::spawn_blocking(|| {
        let (waiting, notices) = async_channel::bounded(1);
        let (retry, again) = async_channel::bounded(1);
        let gate = Gate {
            send: async_channel::bounded(1).0,
            waiting,
            retry: again,
        };
        gate.acquire_with(
            || panic!("no previous process"),
            || Err(Failure::Unavailable),
        )
        .unwrap();
        let mut busy = true;
        retry.try_send(()).unwrap();
        gate.acquire_with(
            || {},
            || {
                if std::mem::take(&mut busy) {
                    Err(Failure::Running)
                } else {
                    Ok(())
                }
            },
        )
        .unwrap();
        assert!(notices.is_empty());
        let start = std::time::Instant::now();
        gate.acquire_with(
            || {},
            || {
                if notices.try_recv().is_ok() {
                    assert!(start.elapsed() >= std::time::Duration::from_secs(2));
                    return Ok(());
                }
                assert!(start.elapsed() < std::time::Duration::from_secs(6));
                Err(Failure::Running)
            },
        )
        .unwrap();
    })
    .await
    .unwrap()
}
