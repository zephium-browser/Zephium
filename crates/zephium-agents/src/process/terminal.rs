//! Host-only PTY. The parser consumes escape sequences locally. It never
//! answers clipboard queries. Only the opening console handshake gets replies.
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
pub use vt100::{Cell, Color, MouseProtocolEncoding, MouseProtocolMode, Screen};
const HISTORY: usize = 5000;
// Reserve the widest grid reached, since narrower resizes may retain wide rows.
// At 32 bytes/cell this caps 5,000 history rows plus both screens at ~257 MiB.
static COLUMNS: Semaphore = Semaphore::const_new(1500);
#[derive(Default)]
pub struct Signals {
    pub title: String,
    pub bells: u64,
}
impl vt100::Callbacks for Signals {
    fn audible_bell(&mut self, _: &mut Screen) {
        self.bells = self.bells.wrapping_add(1);
    }
    fn set_window_title(&mut self, _: &mut Screen, title: &[u8]) {
        let title = String::from_utf8_lossy(&title[..title.len().min(1024)]);
        self.title = title
            .chars()
            .filter(|c| {
                !c.is_control() && !matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
            })
            .take(160)
            .collect();
        if self.title.contains("://") || crate::contains_recognized_secret(&self.title) {
            self.title.clear();
        }
    }
}

#[cfg(windows)]
fn login_shell() -> Result<CommandBuilder, Failure> {
    let base = |key: &str| {
        std::env::var_os(key)
            .map(PathBuf::from)
            .filter(|p| super::local(p))
    };
    let system = base("SystemRoot").ok_or(Failure::Spawn)?.join("System32");
    let shell = ["ProgramFiles", "ProgramW6432", "ProgramFiles(x86)"]
        .into_iter()
        .filter_map(base)
        .map(|p| p.join("PowerShell/7/pwsh.exe"))
        .chain(std::env::var_os("PATH").into_iter().flat_map(|value| {
            std::env::split_paths(&value)
                .filter(|p| super::local(p))
                .map(|p| p.join("pwsh.exe"))
                .collect::<Vec<_>>()
        }))
        .chain([
            system.join("WindowsPowerShell/v1.0/powershell.exe"),
            system.join("cmd.exe"),
        ])
        .find(|p| p.is_file())
        .ok_or(Failure::Spawn)?;
    let mut cmd = CommandBuilder::new(&shell);
    if shell.ends_with("cmd.exe") {
        cmd.arg("/D");
    } else {
        cmd.arg("-NoLogo");
    }
    Ok(cmd)
}
fn command(folder: PathBuf) -> Result<CommandBuilder, Failure> {
    #[cfg(target_os = "macos")]
    let mut cmd = CommandBuilder::new_default_prog();
    #[cfg(windows)]
    let mut cmd = login_shell()?;
    cmd.env_clear();
    for key in [
        "PATH",
        "HOME",
        "USER",
        "LOGNAME",
        "SHELL",
        "LANG",
        "LANGUAGE",
        "TZ",
        "TMPDIR",
        "TEMP",
        "TMP",
        "SystemRoot",
        "USERPROFILE",
        "PATHEXT",
        "COMSPEC",
        "LOCALAPPDATA",
        "APPDATA",
        "ProgramFiles",
        "ProgramFiles(x86)",
        "ProgramData",
        "USERDOMAIN",
        "USERNAME",
        "HOMEDRIVE",
        "HOMEPATH",
        "PSModulePath",
        "ZDOTDIR",
        "XDG_CONFIG_HOME",
    ] {
        if let Some(value) = std::env::var_os(key) {
            cmd.env(key, value)
        }
    }
    for (key, value) in std::env::vars_os() {
        if matches!(
            key.to_str(),
            Some(
                "LC_ALL"
                    | "LC_CTYPE"
                    | "LC_TIME"
                    | "LC_MESSAGES"
                    | "LC_NUMERIC"
                    | "LC_COLLATE"
                    | "LC_MONETARY"
            )
        ) {
            cmd.env(key, value)
        }
    }
    cmd.env("TERM", "xterm-256color");
    cmd.env("COLORTERM", "truecolor");
    cmd.cwd(folder);
    Ok(cmd)
}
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
        if rows > 300 || cols > 500 {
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
type Grid = Arc<Mutex<vt100::Parser<Signals>>>;

// ConPTY inherits the cursor. A resize can block until it gets the position,
// so the input thread must finish this exchange before draining its queue.
// Recognize only the opening query and an immediately following DA1, even
// across reads. Never respond to queries later in the shell's output.
#[cfg(any(windows, test))]
fn conpty_start(replies: std::sync::mpsc::SyncSender<&'static [u8]>) -> impl FnMut(&[u8]) {
    const CURSOR: &[u8] = b"\x1b[6n";
    const ATTRIBUTES: &[u8] = b"\x1b[c";
    let mut replies = Some(replies);
    let mut pending = CURSOR;
    move |bytes| {
        for byte in bytes {
            let Some(tx) = &replies else { return };
            if pending.first() != Some(byte) {
                replies = None;
                break;
            }
            pending = &pending[1..];
            if pending.is_empty() {
                if *byte == b'n' {
                    let _ = tx.try_send(b"\x1b[1;1R");
                    pending = ATTRIBUTES;
                } else {
                    let _ = tx.try_send(b"\x1b[?1;0c");
                    replies = None;
                    break;
                }
            }
        }
    }
}

pub struct Terminal {
    grid: Grid,
    columns: Mutex<tokio::sync::SemaphorePermit<'static>>,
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
        self.frame(offset, |screen, _| read(screen))
    }
    /// Borrow the visible cells, colours, cursor, selection modes and metadata together.
    pub fn frame<T>(&self, offset: usize, read: impl FnOnce(&Screen, &Signals) -> T) -> Option<T> {
        let mut grid = self.grid.try_lock().ok()?;
        grid.screen_mut().set_scrollback(offset);
        let result = read(grid.screen(), grid.callbacks());
        grid.screen_mut().set_scrollback(0);
        Some(result)
    }
    /// Coordinates are (row, column) in the scrolled viewport, end exclusive.
    pub fn selection(&self, offset: usize, start: (u16, u16), end: (u16, u16)) -> Option<String> {
        self.read(offset, |s| {
            let (rows, cols) = s.size();
            let clamp = |(r, c): (u16, u16)| (r.min(rows.get() - 1), c.min(cols.get()));
            let (a, b) = if start <= end {
                (clamp(start), clamp(end))
            } else {
                (clamp(end), clamp(start))
            };
            s.contents_between(a.0, a.1, b.0, b.1)
        })
    }
    pub fn send(&self, bytes: &[u8]) -> Result<(), Failure> {
        if bytes.is_empty() || bytes.len() > 16384 {
            return Err(Failure::Overloaded);
        }
        self.submit(Input::Bytes(bytes.to_vec()))
    }
    pub fn resize(&self, size: Size) -> Result<(), Failure> {
        let mut cols = self.columns.try_lock().map_err(|_| Failure::Overloaded)?;
        let extra = usize::from(size.cols.get()).saturating_sub(cols.num_permits());
        if extra > 0 {
            let reservation = COLUMNS
                .try_acquire_many(extra as u32)
                .map_err(|_| Failure::Overloaded)?;
            self.submit(Input::Resize(size))?;
            cols.merge(reservation);
            return Ok(());
        }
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
        owner: watch::Receiver<()>,
    ) -> Result<Self, Failure> {
        Self::open_with(folder, size, owner, command).await
    }
    async fn open_with(
        folder: PathBuf,
        size: Size,
        mut owner: watch::Receiver<()>,
        shell: fn(PathBuf) -> Result<CommandBuilder, Failure>,
    ) -> Result<Self, Failure> {
        if !matches!(owner.has_changed(), Ok(false)) {
            return Err(Failure::Spawn);
        }
        let permit = LIMIT.try_acquire().map_err(|_| Failure::Overloaded)?;
        let (stop, mut stopped) = watch::channel(false);
        let (tx, events) = watch::channel(State::Running);
        let columns = COLUMNS
            .try_acquire_many(size.cols.get().into())
            .map_err(|_| Failure::Overloaded)?;
        let (input, mut rx) = mpsc::channel::<Input>(16);
        let (mut process, grid) = tokio::task::spawn_blocking(move || {
            if !folder.is_absolute()
                || !super::local(&folder)
                || folder.canonicalize().ok() != Some(folder.clone())
                || !folder.is_dir()
            {
                return Err(Failure::FolderMissing);
            }
            let grid = Arc::new(Mutex::new(vt100::Parser::new_with_callbacks(
                size.rows,
                size.cols,
                HISTORY,
                Signals::default(),
            )));
            let output = grid.clone();
            let pair = native_pty_system()
                .openpty(size.pty())
                .map_err(|_| Failure::Spawn)?;
            let mut reader = pair.master.try_clone_reader().map_err(|_| Failure::Spawn)?;
            let mut writer = pair.master.take_writer().map_err(|_| Failure::Spawn)?;
            let cmd = shell(folder)?;
            let child = pair.slave.spawn_command(cmd).map_err(|_| Failure::Spawn)?;
            drop(pair.slave);
            let process = super::platform::Tree::terminal(child)?;
            let reader_grid = output.clone();
            let changed = tx.clone();
            #[cfg(windows)]
            let (replies, startup) = std::sync::mpsc::sync_channel(2);
            thread::Builder::new()
                .name("terminal-output".into())
                .spawn(move || {
                    #[cfg(windows)]
                    let mut handshake = conpty_start(replies);
                    let mut bytes = [0; 8192];
                    while let Ok(n) = reader.read(&mut bytes) {
                        if n == 0 {
                            break;
                        }
                        #[cfg(windows)]
                        handshake(&bytes[..n]);
                        let Ok(mut parser) = reader_grid.lock() else {
                            break;
                        };
                        parser.process(&bytes[..n]);
                        drop(parser);
                        changed.send_if_modified(|state| *state == State::Running);
                    }
                })
                .map_err(|_| Failure::Spawn)?;
            thread::Builder::new()
                .name("terminal-input".into())
                .spawn(move || {
                    let mut write =
                        |bytes: &[u8]| writer.write_all(bytes).and_then(|_| writer.flush());
                    // Bound the wait for hosts that send no greeting.
                    #[cfg(windows)]
                    while let Ok(reply) = startup.recv_timeout(std::time::Duration::from_secs(1)) {
                        if write(reply).is_err() {
                            return;
                        }
                    }
                    while let Some(input) = rx.blocking_recv() {
                        match input {
                            Input::Bytes(data) => {
                                if write(&data).is_err() {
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
            Ok((process, grid))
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
            columns: Mutex::new(columns),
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
    #[test]
    fn only_the_initial_conpty_queries_get_replies() {
        let greeting = b"\x1b[6n\x1b[c";
        for split in 0..=greeting.len() {
            let (tx, rx) = std::sync::mpsc::sync_channel(2);
            let mut observe = conpty_start(tx);
            observe(&greeting[..split]);
            observe(&greeting[split..]);
            assert_eq!(rx.try_recv().unwrap(), b"\x1b[1;1R");
            assert_eq!(rx.try_recv().unwrap(), b"\x1b[?1;0c");
            observe(greeting);
            assert_eq!(
                rx.try_recv(),
                Err(std::sync::mpsc::TryRecvError::Disconnected)
            );
        }
        for prefix in [b"prompt".as_slice(), b"\x1b]52;c;?\x07", b"\x1b[5n"] {
            let (tx, rx) = std::sync::mpsc::sync_channel(2);
            let mut observe = conpty_start(tx);
            observe(prefix);
            observe(greeting);
            assert_eq!(
                rx.try_recv(),
                Err(std::sync::mpsc::TryRecvError::Disconnected)
            );
        }
        let (tx, rx) = std::sync::mpsc::sync_channel(2);
        let mut observe = conpty_start(tx);
        observe(b"\x1b[6n");
        assert_eq!(rx.try_recv().unwrap(), b"\x1b[1;1R");
        observe(b"prompt\x1b[c");
        assert_eq!(
            rx.try_recv(),
            Err(std::sync::mpsc::TryRecvError::Disconnected)
        );
    }

    #[test]
    fn bounded_screen_keeps_modes_and_ignores_clipboard_queries() {
        let size = Size::new(300, 500).unwrap();
        let mut parser =
            vt100::Parser::new_with_callbacks(size.rows, size.cols, HISTORY, Signals::default());
        parser.process(b"\x1b]2;Project\x07\x07\x1b[?2004h\x1b[?1000h\x1b]52;c;?\x07\x1b[31mred");
        assert_eq!(parser.callbacks().title, "Project");
        assert_eq!(parser.callbacks().bells, 1);
        assert!(parser.screen().bracketed_paste());
        assert_ne!(
            parser.screen().mouse_protocol_mode(),
            MouseProtocolMode::None
        );
        assert_eq!(parser.screen().cell(0, 0).unwrap().fgcolor(), Color::Idx(1));
        parser.process(b"\x1b[?1049h");
        assert!(parser.screen().alternate_screen());
        parser.process(b"\x1b[?1049l");
        assert_eq!(parser.screen().contents_between(0, 0, 0, 3), "red");
    }
    #[tokio::test]
    async fn two_terminals_are_independent_and_owner_loss_closes_both() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().canonicalize().unwrap();
        let (lifetime, owner) = watch::channel(());
        let size = Size::new(12, 80).unwrap();
        #[cfg(target_os = "macos")]
        std::fs::write(root.join(".zprofile"), "export CHECK_LOGIN=hello").unwrap();
        fn isolated(path: PathBuf) -> Result<CommandBuilder, Failure> {
            let mut cmd = command(path.clone())?;
            #[cfg(target_os = "macos")]
            {
                cmd.env("HOME", &path);
                cmd.env("SHELL", "/bin/zsh");
                cmd.env("ZDOTDIR", &path);
            }
            #[cfg(windows)]
            if cmd
                .get_argv()
                .first()
                .is_some_and(|s| !PathBuf::from(s).ends_with("cmd.exe"))
            {
                cmd.args([
                    "-NoProfile",
                    "-NoExit",
                    "-Command",
                    "function global:prompt { 'terminal-ready> ' }",
                ]);
            } else {
                cmd.env("PROMPT", "terminal-ready$G ");
            }
            Ok(cmd)
        }
        let one = Terminal::open_with(root.clone(), size, owner.clone(), isolated)
            .await
            .unwrap();
        let two = Terminal::open_with(root, size, owner, isolated)
            .await
            .unwrap();
        let mut events = one.changes();
        let mut other = two.changes();
        let resized = Size::new(16, 90).unwrap();
        one.resize(resized).unwrap();
        #[cfg(target_os = "macos")]
        {
            one.send(b"printf '%s-%s\\n' $CHECK_LOGIN terminal\r")
                .unwrap();
        }
        tokio::time::timeout(std::time::Duration::from_secs(8), async {
            #[cfg(windows)]
            {
                for (term, changes) in [(&one, &mut events), (&two, &mut other)] {
                    while term.read(0, |s| s.contents().contains("terminal-ready>")) != Some(true) {
                        changes.changed().await.unwrap();
                        assert_eq!(*changes.borrow(), State::Running);
                    }
                }

                while one.read(0, Screen::size) != Some((resized.rows, resized.cols)) {
                    events.changed().await.unwrap();
                    assert_eq!(*events.borrow(), State::Running);
                }
                // The expected line cannot occur in the echoed command.
                let shell = login_shell().unwrap();
                if PathBuf::from(&shell.get_argv()[0]).ends_with("cmd.exe") {
                    one.send(b"echo hello-^terminal\r").unwrap();
                } else {
                    one.send(b"echo ('hello-' + 'terminal')\r").unwrap();
                }
            }
            loop {
                events.changed().await.unwrap();
                if one.read(0, |s| {
                    #[cfg(windows)]
                    let output = s
                        .contents()
                        .lines()
                        .any(|line| line.trim() == "hello-terminal");
                    #[cfg(target_os = "macos")]
                    let output = s.contents().contains("hello-terminal");
                    s.size() == (resized.rows, resized.cols) && output
                }) == Some(true)
                {
                    break;
                }
            }
            {
                let grid = two.grid.lock().unwrap();
                assert!(!grid.screen().contents().contains("hello-terminal"));
                #[cfg(windows)]
                assert_eq!(grid.screen().size(), (size.rows, size.cols));
            }
            drop(lifetime);
            events.wait_for(|s| *s == State::Stopped).await.unwrap();
            other.wait_for(|s| *s == State::Stopped).await.unwrap();
        })
        .await
        .unwrap()
    }
}
