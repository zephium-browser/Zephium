//! Host-only PTY. The parser consumes escape sequences locally. It never
//! answers clipboard queries or sends bytes back on behalf of the person.
use crate::Failure;
use portable_pty::{native_pty_system, CommandBuilder, PtySize};
use std::{
    io::{Read, Write},
    num::NonZeroU16,
    path::PathBuf,
    sync::{Arc, Mutex},
    thread,
};
use tokio::sync::{mpsc, watch, Semaphore};
pub use vt100::{Cell, Color, Screen};
static LIMIT: Semaphore = Semaphore::const_new(8);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Running,
    Exited(Option<i32>),
    Stopped,
    Failed,
}

#[derive(Clone, Copy)]
pub struct Size {
    rows: NonZeroU16,
    cols: NonZeroU16,
}
impl Size {
    pub fn new(rows: u16, cols: u16) -> Option<Self> {
        if rows > 100 || cols > 240 {
            return None;
        }
        Some(Self {
            rows: NonZeroU16::new(rows)?,
            cols: NonZeroU16::new(cols)?,
        })
    }
    fn pty(self) -> PtySize {
        PtySize {
            rows: self.rows.get(),
            cols: self.cols.get(),
            ..Default::default()
        }
    }
}
enum Input {
    Bytes(Vec<u8>),
    Resize(Size),
}
type Grid = Arc<Mutex<vt100::Parser>>;

pub struct Terminal {
    grid: Grid,
    input: mpsc::WeakSender<Input>,
    stop: watch::Sender<bool>,
    events: watch::Receiver<State>,
}
impl Terminal {
    /// Each reader observes only the latest grid. Read once per display frame.
    pub fn changes(&self) -> watch::Receiver<State> {
        self.events.clone()
    }
    pub fn read<T>(&self, offset: usize, read: impl FnOnce(&Screen) -> T) -> Option<T> {
        let mut grid = self.grid.try_lock().ok()?;
        grid.screen_mut().set_scrollback(offset);
        let result = read(grid.screen());
        grid.screen_mut().set_scrollback(0);
        Some(result)
    }
    pub fn send(&self, bytes: &[u8]) -> Result<(), Failure> {
        if bytes.is_empty() || bytes.len() > 16384 {
            return Err(Failure::Overloaded);
        }
        self.submit(Input::Bytes(bytes.to_vec()))
    }
    pub fn resize(&self, size: Size) -> Result<(), Failure> {
        self.submit(Input::Resize(size))
    }
    fn submit(&self, input: Input) -> Result<(), Failure> {
        if *self.events.borrow() != State::Running || *self.stop.borrow() {
            return Err(Failure::Spawn);
        }
        self.input
            .upgrade()
            .ok_or(Failure::Spawn)?
            .try_send(input)
            .map_err(|_| Failure::Overloaded)
    }
    pub fn stop(&self) {
        self.stop.send_replace(true);
    }
    /// Dropping the owner or the final handle stops the shell.
    pub async fn open(
        folder: PathBuf,
        size: Size,
        mut owner: watch::Receiver<()>,
    ) -> Result<Self, Failure> {
        if !matches!(owner.has_changed(), Ok(false)) {
            return Err(Failure::Spawn);
        }
        let permit = LIMIT.try_acquire().map_err(|_| Failure::Overloaded)?;
        let (stop, mut stopped) = watch::channel(false);
        let (tx, events) = watch::channel(State::Running);
        let grid = Arc::new(Mutex::new(vt100::Parser::new(size.rows, size.cols, 512)));
        let output = grid.clone();
        let (input, mut rx) = mpsc::channel::<Input>(16);
        let mut process = tokio::task::spawn_blocking(move || {
            if !folder.is_absolute()
                || !super::local(&folder)
                || folder.canonicalize().ok() != Some(folder.clone())
                || !folder.is_dir()
            {
                return Err(Failure::FolderMissing);
            }
            let pair = native_pty_system()
                .openpty(size.pty())
                .map_err(|_| Failure::Spawn)?;
            let mut reader = pair.master.try_clone_reader().map_err(|_| Failure::Spawn)?;
            let mut writer = pair.master.take_writer().map_err(|_| Failure::Spawn)?;
            #[cfg(target_os = "macos")]
            let mut cmd = CommandBuilder::new("/bin/zsh");
            #[cfg(windows)]
            let mut cmd = CommandBuilder::new(
                std::env::var_os("SystemRoot")
                    .map(PathBuf::from)
                    .filter(|p| p.is_absolute())
                    .ok_or(Failure::Spawn)?
                    .join("System32/cmd.exe"),
            );
            cmd.env_clear();
            for key in [
                "PATH",
                "HOME",
                "USER",
                "LANG",
                "TMPDIR",
                "TEMP",
                "TMP",
                "SystemRoot",
                "USERPROFILE",
                "PATHEXT",
                "COMSPEC",
                "LOCALAPPDATA",
                "APPDATA",
            ] {
                if let Some(value) = std::env::var_os(key) {
                    cmd.env(key, value)
                }
            }
            cmd.env("TERM", "xterm-256color");
            cmd.cwd(folder);
            #[cfg(target_os = "macos")]
            cmd.args(["-f", "+m", "-i"]);
            #[cfg(windows)]
            cmd.args(["/D", "/Q"]);
            let child = pair.slave.spawn_command(cmd).map_err(|_| Failure::Spawn)?;
            drop(pair.slave);
            let process = super::platform::Tree::terminal(child)?;
            let grid = output.clone();
            let changed = tx.clone();
            thread::Builder::new()
                .name("terminal-output".into())
                .spawn(move || {
                    let mut bytes = [0; 8192];
                    while let Ok(n) = reader.read(&mut bytes) {
                        if n == 0 {
                            break;
                        }
                        let Ok(mut parser) = grid.lock() else { break };
                        parser.process(&bytes[..n]);
                        drop(parser);
                        changed.send_if_modified(|state| *state == State::Running);
                    }
                })
                .map_err(|_| Failure::Spawn)?;
            thread::Builder::new()
                .name("terminal-input".into())
                .spawn(move || {
                    while let Some(input) = rx.blocking_recv() {
                        match input {
                            Input::Bytes(data) => {
                                if writer
                                    .write_all(&data)
                                    .and_then(|_| writer.flush())
                                    .is_err()
                                {
                                    break;
                                }
                            }
                            Input::Resize(dim) => {
                                if pair.master.resize(dim.pty()).is_err() {
                                    break;
                                }
                                let Ok(mut grid) = output.lock() else { break };
                                grid.set_size(dim.rows, dim.cols);
                                drop(grid);
                                tx.send_if_modified(|state| *state == State::Running);
                            }
                        }
                    }
                })
                .map_err(|_| Failure::Spawn)?;
            Ok(process)
        })
        .await
        .map_err(|_| Failure::Spawn)??;
        let (state, changes) = watch::channel(State::Running);
        let mut updates = events;
        let handle = input.downgrade();
        tokio::spawn(async move {
            let _slot = permit;
            let result = loop {
                tokio::select! {
                    biased;
                    _=stopped.changed()=>break State::Stopped,
                    _=owner.changed()=>break State::Stopped,
                    status=process.exited()=>break match status{Ok(s)=>State::Exited(s.code()),Err(_)=>State::Failed},
                    result=updates.changed()=>if result.is_ok(){state.send_replace(State::Running);}else{break State::Failed},
                }
            };
            drop(input);
            drop(process);
            state.send_replace(result);
        });
        Ok(Self {
            grid,
            input: handle,
            stop,
            events: changes,
        })
    }
}
impl Drop for Terminal {
    fn drop(&mut self) {
        self.stop()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn two_terminals_are_independent_and_owner_loss_closes_both() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().canonicalize().unwrap();
        let (lifetime, owner) = watch::channel(());
        let size = Size::new(12, 80).unwrap();
        let one = Terminal::open(root.clone(), size, owner.clone())
            .await
            .unwrap();
        let two = Terminal::open(root, size, owner).await.unwrap();
        let mut events = one.changes();
        let mut other = two.changes();
        one.resize(Size::new(16, 90).unwrap()).unwrap();
        #[cfg(target_os = "macos")]
        one.send(b"printf 'hello-%s\\n' terminal\r").unwrap();
        #[cfg(windows)]
        one.send(b"echo hello-terminal\r").unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(8), async {
            loop {
                events.changed().await.unwrap();
                if one.read(0, |s| {
                    s.size().0.get() == 16 && s.contents().contains("hello-terminal")
                }) == Some(true)
                {
                    break;
                }
            }
            assert!(two
                .read(0, |s| !s.contents().contains("hello-terminal"))
                .unwrap());
            drop(lifetime);
            events.wait_for(|s| *s == State::Stopped).await.unwrap();
            other.wait_for(|s| *s == State::Stopped).await.unwrap();
        })
        .await
        .unwrap()
    }
}
