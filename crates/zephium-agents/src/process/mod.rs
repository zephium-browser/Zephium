pub mod terminal;
use crate::{bounds, Failure};
use std::{ffi::OsString, path::PathBuf, process::ExitStatus};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, BufReader};
#[cfg(target_os = "macos")]
mod unix;
#[cfg(target_os = "macos")]
use unix as platform;
#[cfg(target_os = "macos")]
pub use unix::responsibility_disclaimed;
#[cfg(target_os = "macos")]
pub mod groups;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as platform;
#[cfg(not(any(windows, target_os = "macos")))]
mod platform {
    use crate::Failure;
    pub(super) struct Tree;
    impl Tree {
        pub(super) async fn exited(&mut self) -> Result<std::process::ExitStatus, Failure> {
            Err(Failure::Spawn)
        }
        pub(super) async fn stop(self) {}
    }
    pub(super) fn spawn(_: &super::Command) -> Result<super::Pipes, Failure> {
        Err(Failure::NotInstalled)
    }
}
#[cfg(any(windows, target_os = "macos"))]
const GRACE: std::time::Duration = std::time::Duration::from_secs(2);
pub(crate) type Reader = Box<dyn AsyncRead + Send + Unpin>;
pub(crate) type Writer = Box<dyn AsyncWrite + Send + Unpin>;
pub(crate) struct Command {
    pub log: Option<crate::diagnostics::SessionLog>,
    #[cfg(target_os = "macos")]
    pub group_record: Option<PathBuf>,
    pub program: PathBuf,
    pub args: Vec<OsString>,
    pub env: Vec<(OsString, OsString)>,
    pub cwd: PathBuf,
}
pub(crate) struct Pipes {
    tree: platform::Tree,
    pub input: Writer,
    pub output: Reader,
    pub error: Reader,
}
pub(crate) struct Process(platform::Tree);
mod listeners;
pub use listeners::Listeners;
impl Process {
    pub fn listeners(&self) -> Listeners {
        #[cfg(any(windows, target_os = "macos"))]
        {
            self.0.listeners()
        }
        #[cfg(not(any(windows, target_os = "macos")))]
        {
            Listeners {}
        }
    }
    pub async fn exited(&mut self) -> Result<ExitStatus, Failure> {
        self.0.exited().await
    }
    pub async fn stop(self) {
        self.0.stop().await
    }
}
#[cfg(windows)]
pub(crate) fn exe(path: &std::path::Path) -> bool {
    path.extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("exe"))
        && !path
            .file_name()
            .is_some_and(|s| s.eq_ignore_ascii_case("cmd.exe"))
}
#[cfg(not(windows))]
pub(crate) fn local(path: &std::path::Path) -> bool {
    path.is_absolute()
}

#[cfg(windows)]
pub(crate) fn local(path: &std::path::Path) -> bool {
    if !path.is_absolute() {
        return false;
    }
    use ::windows::{core::PCWSTR, Win32::Storage::FileSystem::GetDriveTypeW};
    use std::path::{Component, Prefix};
    let Some(Component::Prefix(p)) = path.components().next() else {
        return false;
    };
    let (Prefix::Disk(drive) | Prefix::VerbatimDisk(drive)) = p.kind() else {
        return false;
    };
    let root = [u16::from(drive), 58, 92, 0];
    matches!(
        unsafe { GetDriveTypeW(PCWSTR(root.as_ptr())) },
        2 | 3 | 5 | 6
    )
}

#[cfg(all(test, windows))]
#[test]
fn agent_paths_reject_network_and_device_names() {
    for name in [
        r"\\server\share\tool.exe",
        r"\\?\UNC\server\share\tool.exe",
        r"\\.\pipe\tool",
        r"C:tool.exe",
    ] {
        assert!(!local(std::path::Path::new(name)));
    }
}

impl Command {
    pub async fn spawn_bounded(self) -> Result<(Process, Writer, Reader, Reader), Failure> {
        // A blocked system spawn retains its slot even after its caller times out.
        static SPAWNS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(bounds::LIVE + 2);
        let slot = SPAWNS.try_acquire().map_err(|_| Failure::Overloaded)?;
        tokio::time::timeout(
            std::time::Duration::from_secs(5),
            tokio::task::spawn_blocking(move || {
                let _slot = slot;
                self.spawn()
            }),
        )
        .await
        .map_err(|_| Failure::SpawnTimeout)?
        .map_err(|_| Failure::Spawn)?
    }

    fn spawn(&self) -> Result<(Process, Writer, Reader, Reader), Failure> {
        if !local(&self.program) || !local(&self.cwd) {
            return Err(Failure::Spawn);
        }
        let p = platform::spawn(self)?;
        Ok((Process(p.tree), p.input, p.output, p.error))
    }
}
pub(crate) struct Lines<R> {
    #[cfg(all(feature = "record", debug_assertions))]
    pub recorder: Option<crate::record::Recorder>,
    reader: BufReader<R>,
    partial: Vec<u8>,
    consecutive: u32,
    pub malformed: u64,
}
impl<R: AsyncRead + Unpin> Lines<R> {
    pub fn new(reader: R) -> Self {
        Self {
            #[cfg(all(feature = "record", debug_assertions))]
            recorder: None,
            reader: BufReader::new(reader),
            partial: Vec::new(),
            consecutive: 0,
            malformed: 0,
        }
    }
    pub async fn next(&mut self) -> Result<Option<serde_json::Value>, Failure> {
        loop {
            let chunk = self
                .reader
                .fill_buf()
                .await
                .map_err(|_| Failure::Protocol)?;
            let end = chunk.iter().position(|b| *b == b'\n');
            let n = end.unwrap_or(chunk.len());
            if self.partial.len() + n > bounds::LINE {
                return Err(Failure::Protocol);
            }
            self.partial.extend_from_slice(&chunk[..n]);
            let eof = chunk.is_empty();
            self.reader.consume(n + usize::from(end.is_some()));
            if eof && self.partial.is_empty() {
                return Ok(None);
            }
            if end.is_none() && !eof {
                continue;
            }
            let parsed = serde_json::from_slice(&self.partial);
            self.partial.clear();
            if self.partial.capacity() > bounds::TEXT {
                self.partial = Vec::new()
            }
            match parsed {
                Ok(value) => {
                    self.consecutive = 0;
                    #[cfg(all(feature = "record", debug_assertions))]
                    if let Some(r) = &mut self.recorder {
                        r.received(&value)?
                    }
                    return Ok(Some(value));
                }
                Err(_) => {
                    self.malformed += 1;
                    self.consecutive += 1;
                    if self.consecutive >= 100 {
                        return Err(Failure::Protocol);
                    }
                }
            }
        }
    }
}
pub(crate) async fn drain(
    mut reader: Reader,
    ring: std::sync::Arc<std::sync::Mutex<std::collections::VecDeque<u8>>>,
) {
    let mut buf = [0; 4096];
    while let Ok(n) = reader.read(&mut buf).await {
        if n == 0 {
            break;
        }
        let mut ring = ring.lock().expect("stderr ring");
        let excess = (ring.len() + n).saturating_sub(bounds::STDERR);
        ring.drain(..excess);
        ring.extend(&buf[..n]);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn malformed_resets_after_valid_unknown_line() {
        let bytes = format!(
            "{}{{\"unknown\":true}}\n{}",
            "?\n".repeat(99),
            "?\n".repeat(100)
        );
        let mut reader = Lines::new(bytes.as_bytes());
        assert!(reader.next().await.unwrap().is_some());
        assert_eq!(reader.malformed, 99);
        assert_eq!(reader.next().await, Err(Failure::Protocol));
        assert_eq!(reader.malformed, 199);
    }
    #[tokio::test]
    async fn line_limit_applies_before_newline() {
        let input = vec![b' '; bounds::LINE + 1];
        let mut reader = Lines::new(input.as_slice());
        assert_eq!(reader.next().await, Err(Failure::Protocol));
        assert!(reader.partial.capacity() <= bounds::LINE);
    }
}
