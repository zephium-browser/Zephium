//! Single-instance admission. A separate endpoint from the agent protocol.
//! No command-line switches or page commands cross this channel.
pub mod legacy;
use crate::ProfileDirectory;
use anyhow::{ensure, Context, Result};
use async_channel::Sender;
use std::{
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use zephium_control::{
    files::ControlFiles,
    transport::{self, Discovery, Identity, Listener},
};
use zephium_core::navigation::{external_target, MAX_EXTERNAL_TARGETS, MAX_URL_BYTES};

/// What a start shows once it has waited for the closing program.
#[cfg(windows)]
pub type Notice<'a> =
    &'a (dyn Fn() -> std::pin::Pin<Box<dyn Future<Output = ()> + Send>> + Send + Sync);

static VERSION: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();
pub(crate) fn version() -> Option<&'static str> {
    VERSION.get().copied()
}

/// The app its makers live in while it is built. What is different in it hangs
/// on the identity it carries, and is asked here.
pub fn development() -> bool {
    cfg!(debug_assertions)
}

/// Whether passwords, keys and a sign-in may lie in the system's store. Every
/// development build is signed anew, so the Keychain takes each for another
/// program and would ask for the login password. Windows knows the account.
pub fn keeps_secrets() -> bool {
    !(development() && cfg!(target_os = "macos"))
}
pub const NO_SECRETS: &str = "Passwords, keys and the sign-in to Zephium are off in this copy, \
    because each new build of it would make macOS ask for your login password. What an \
    earlier copy saved stays as it is.";

/// Why it doesn't open, in words for the person.
#[derive(Debug)]
pub struct Refused(pub &'static str);
impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}
impl std::error::Error for Refused {}

const OTHER_COPY: &str = "Another copy of Zephium is open, and both would write to the same \
    place. Quit that one, then open this one again.";
const OLDER_COPY: &str = "A newer copy of Zephium was here last, and this one can’t read what \
    it wrote. Nothing was changed. Open the newer copy.";
const NO_COPY: &str = "This copy couldn’t read what the one before it wrote, or couldn’t keep a \
    copy of it before changing it. Nothing was changed.";

/// The OS registration follows the installed app. Control, credentials and
/// profile directories stay in the 2.0 namespace, including on rollback.
pub fn bundle_identifier() -> &'static str {
    if development() {
        Identity::DEV.identifier()
    } else {
        "app.zephium"
    }
}

pub fn identifier() -> &'static str {
    if development() {
        Identity::DEV.identifier()
    } else {
        Identity::STABLE.identifier()
    }
}

#[derive(Clone, PartialEq)]
pub enum Target {
    Page(url::Url),
    File(PathBuf),
}

impl std::fmt::Debug for Target {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::File(_) => "File",
            Self::Page(_) => "Page",
        })
    }
}

pub(crate) fn target(raw: &str) -> Option<Target> {
    if raw.len() > MAX_URL_BYTES || raw.chars().any(char::is_control) {
        return None;
    }
    if let Some(url) = external_target(raw) {
        return Some(Target::Page(url));
    }
    let path = if raw.starts_with("file:///") {
        let url = url::Url::parse(raw).ok()?;
        if url.host().is_some() || url.query().is_some() || url.fragment().is_some() {
            return None;
        }
        url.to_file_path().ok()?
    } else {
        PathBuf::from(raw)
    };
    if !path.is_absolute()
        || path.to_str()?.chars().any(char::is_control)
        || path.to_str()?.starts_with("//")
    {
        return None;
    }
    #[cfg(windows)]
    if !matches!(path.components().next(), Some(std::path::Component::Prefix(p)) if matches!(p.kind(), std::path::Prefix::Disk(_)))
        || path.to_str()?[2..].contains(':')
    {
        return None;
    }
    Some(Target::File(path))
}

pub enum Request {
    NewWindow,
    NewWindowFrom(u64),
    Private(Option<u64>),
    OtherProfile(Option<u64>),
    /// The window of this profile: the last one it has open, or a new one.
    Profile(Option<u64>, zephium_core::ids::ProfileId),
    /// Closes everything this profile has open, so it can be removed.
    CloseProfile(Option<u64>, zephium_core::ids::ProfileId),
    Show(Vec<Target>),
    FromApp(Vec<Target>, crate::profiles::LinkSource),
    MoveLink {
        profile: zephium_core::ids::ProfileId,
        url: Box<url::Url>,
        sender: Option<crate::profiles::LinkSource>,
        opened: tokio::sync::oneshot::Sender<bool>,
    },
    QuitCheck,
}
pub fn open(inputs: Vec<String>) -> Request {
    Request::Show(
        inputs
            .into_iter()
            .take(MAX_EXTERNAL_TARGETS)
            .filter_map(|s| target(&s))
            .collect(),
    )
}

pub struct Instance {
    pub profile: ProfileDirectory,
    pub temp: Option<tempfile::TempDir>,
    pub requests: async_channel::Receiver<Request>,
    pub send: Sender<Request>,
    pub check: bool,
    pub root: PathBuf,
    pub listener: Option<tokio::task::JoinHandle<()>>,
}

const WAIT: Duration = Duration::from_secs(5);
const LIMIT: usize = 1024 * 1024;

impl Instance {
    pub async fn start(
        temporary: bool,
        version: &'static str,
        #[cfg(windows)] notice: Notice<'_>,
    ) -> Result<Option<Self>> {
        let _ = VERSION.set(version);
        let check = temporary
            .then(|| std::env::var("ZEPHIUM_BUNDLE_CHECK").ok())
            .flatten();
        let (profile, temp) = if let Some(token) = check.as_ref() {
            ensure!(token.len() == 32 && token.bytes().all(|b| b.is_ascii_hexdigit()));
            let mut dir = ProfileDirectory::open(
                std::env::temp_dir().join(format!("zephium-check-{token}")),
            )?;
            dir.temporary = true;
            (dir, None)
        } else if temporary {
            let (dir, temp) = ProfileDirectory::throwaway()?;
            (dir, Some(temp))
        } else {
            // Without an identity the vault refuses everything.
            if keeps_secrets() {
                zephium_credentials::set_identity(identifier())
                    .map_err(|_| anyhow::anyhow!("credential identity"))?;
            }
            #[cfg(windows)]
            {
                crate::default_browser::windows::claim(if cfg!(debug_assertions) {
                    "Zephium2Dev"
                } else {
                    "Zephium"
                });
                tokio::task::spawn_blocking(crate::default_browser::windows::repair);
            }
            (ProfileDirectory::installed()?, None)
        };
        let (send, requests) = async_channel::bounded(MAX_LAUNCHES);
        let quit = check.is_some()
            && std::env::args_os()
                .nth(2)
                .is_some_and(|a| a == "--quit-check");
        // Tool output directories are never files the person asked to import.
        let mut args = std::env::args_os().skip(1);
        let inputs = if std::env::args_os().nth(1).is_some_and(|a| a == "--") {
            // A registered protocol/file handler delivers exactly one item.
            let value = args.nth(1).and_then(|a| a.into_string().ok());
            ensure!(args.next().is_none(), "unexpected handler arguments");
            value.filter(|v| target(v).is_some()).into_iter().collect()
        } else if temporary
            && check.is_none()
            && std::env::args_os()
                .any(|a| a == "--check-app" || a == "--measure" || a == "--agent-replay")
        {
            vec![]
        } else {
            args.filter_map(|a| a.into_string().ok())
                .filter(|a| target(a).is_some())
                .take(MAX_EXTERNAL_TARGETS)
                .collect::<Vec<_>>()
        };
        let root = profile.path.clone();
        let listener = if temp.is_some() {
            if !inputs.is_empty() {
                send.try_send(open(inputs))?;
            }
            None
        } else {
            let id = Identity::parse(&format!(
                "{}.open{}",
                identifier(),
                check.clone().or_else(apart).unwrap_or_default()
            ))?;
            let Some(task) = listen(
                id,
                &root,
                version,
                send.clone(),
                check.is_some(),
                if quit { None } else { Some(&inputs) },
                #[cfg(windows)]
                notice,
            )
            .await?
            else {
                return Ok(None);
            };
            Some(task)
        };
        if !profile.temporary && development() {
            let root = root.clone();
            tokio::task::spawn_blocking(move || settle_in(&root)).await??;
        }
        Ok(Some(Self {
            profile,
            temp,
            requests,
            send,
            listener,
            root,
            check: check.is_some(),
        }))
    }
}

/// The address of a check with a home of its own, which must never meet the
/// copy the person has open.
fn apart() -> Option<String> {
    cfg!(all(debug_assertions, feature = "notice-check"))
        .then(|| std::env::var("ZEPHIUM_CHECK_ADDRESS").ok())?
        .filter(|token| token.len() == 32 && token.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// A development copy goes on with what the one before it left. This one owns
/// the folder by now, and nothing in it has been opened.
fn settle_in(root: &Path) -> Result<()> {
    use zephium_store::BeforeUpgrade;
    let free = crate::migration::free(root).unwrap_or(0);
    match zephium_store::copy_before_upgrade(root, free) {
        Ok(BeforeUpgrade::Nothing | BeforeUpgrade::Copied) => {}
        Ok(BeforeUpgrade::NoRoom) => eprintln!("No room for a copy of the older database."),
        Ok(BeforeUpgrade::Newer) => return Err(Refused(OLDER_COPY).into()),
        Err(error) => {
            eprintln!("Could not copy the older database: {error}");
            return Err(Refused(NO_COPY).into());
        }
    }
    #[cfg(target_os = "macos")]
    ensure!(
        zephium_engine::keep_page_keys(page_key(&root.join("page-key"))?),
        "page key"
    );
    Ok(())
}

/// What pages' stored encryption keys are wrapped with. WebKit would keep it
/// in the Keychain.
#[cfg(target_os = "macos")]
fn page_key(path: &Path) -> Result<[u8; 16]> {
    use ring::rand::{SecureRandom, SystemRandom};
    match std::fs::read(path).map(<[u8; 16]>::try_from) {
        Ok(Ok(key)) => return Ok(key),
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error.into()),
        // None yet, or a write that never ended: it opens nothing.
        _ => {}
    }
    let mut key = [0; 16];
    SystemRandom::new()
        .fill(&mut key)
        .map_err(|_| anyhow::anyhow!("page key"))?;
    crate::clipboard::replace(path, &key)?;
    Ok(key)
}

const ACCEPTED: u8 = 1;
const CLOSING: u8 = 2;
const MAX_LAUNCHES: usize = 16;

// Only the launch endpoint advertises this handshake. Older clients still
// send a nonzero length first. No request crosses the pipe before READY.
#[cfg(windows)]
const PROBE_VERSION: &str = "+open2";
#[cfg(windows)]
const READY: u8 = 3;

#[cfg(all(windows, debug_assertions))]
pub static CHECK_WAITING: tokio::sync::Notify = tokio::sync::Notify::const_new();

enum Admission {
    Owner(Listener),
    Delivered,
    Closing(transport::BoxStream),
}

// Only binding the endpoint admits an owner. A closing peer holds the
// connection until it releases the listener, so waiters sleep in the OS.
async fn admit(
    id: Identity,
    files: &ControlFiles,
    inputs: Option<&[String]>,
    #[cfg(windows)] notice: Notice<'_>,
) -> Result<Option<Listener>> {
    let end = tokio::time::Instant::now() + crate::cards::MAX_SHUTDOWN + WAIT;
    let here = std::env::current_exe()?.canonicalize()?;
    // One that is just being quit has this long to go.
    let other = tokio::time::Instant::now() + Duration::from_secs(3);
    loop {
        let attempt = async {
            loop {
                if let Ok(listener) = Listener::bind(id.clone()).await {
                    return Ok::<_, anyhow::Error>(Admission::Owner(listener));
                }
                if let Ok(d) = files.discovery()
                    && let Ok(mut stream) = transport::connect(id.clone(), &d).await
                {
                    // A new build would only bring the old one forward, and
                    // look like it.
                    if development() && d.exe != here {
                        if tokio::time::Instant::now() > other {
                            return Err(Refused(OTHER_COPY).into());
                        }
                        drop(stream);
                        tokio::time::sleep(Duration::from_millis(250)).await;
                        continue;
                    }
                    #[cfg(windows)]
                    // SAFETY: the OS confirmed this server PID and image.
                    unsafe {
                        let _ = windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(
                            d.pid,
                        );
                    }
                    let bytes = serde_json::to_vec(&inputs)?;
                    ensure!(bytes.len() <= LIMIT);
                    #[cfg(windows)]
                    if d.app_version.ends_with(PROBE_VERSION) {
                        let probe = async {
                            stream.write_u32(0).await?;
                            stream.read_u8().await
                        };
                        match probe.await {
                            Ok(READY) => {}
                            Ok(CLOSING) => return Ok(Admission::Closing(stream)),
                            Ok(_) => anyhow::bail!("request refused"),
                            // DisconnectNamedPipe can discard the shutdown
                            // reply on exit. We still own the unsent request.
                            Err(_) => {
                                drop(stream);
                                tokio::time::sleep(Duration::from_millis(40)).await;
                                continue;
                            }
                        }
                    }
                    stream.write_u32(bytes.len() as u32).await?;
                    stream.write_all(&bytes).await?;
                    // A missing reply cannot distinguish a lost request from
                    // a lost acknowledgement. Only CLOSING permits replay.
                    return match stream.read_u8().await? {
                        ACCEPTED => Ok(Admission::Delivered),
                        CLOSING => Ok(Admission::Closing(stream)),
                        _ => anyhow::bail!("request refused"),
                    };
                }
                tokio::time::sleep(Duration::from_millis(40)).await;
            }
        };
        let until = end.min(tokio::time::Instant::now() + WAIT);
        let mut stream = match tokio::time::timeout_at(until, attempt)
            .await
            .context("could not reach the running window")??
        {
            Admission::Owner(listener) => return Ok(inputs.map(|_| listener)),
            Admission::Delivered => return Ok(None),
            Admission::Closing(_) if inputs.is_none() => return Ok(None),
            Admission::Closing(stream) => stream,
        };
        let mut byte = [0];
        let release = tokio::time::timeout_at(end, stream.read(&mut byte));
        #[cfg(windows)]
        let Some(released) = while_closing(release, notice).await
        else {
            return Ok(None);
        };
        #[cfg(not(windows))]
        let released = release.await;
        let released = released.context("the previous window did not finish closing")?;
        match released {
            Ok(0) => (),
            #[cfg(windows)]
            Err(error) if matches!(error.raw_os_error(), Some(109 | 232 | 233)) => (),
            Err(error) => return Err(error.into()),
            Ok(_) => anyhow::bail!("unexpected launch reply"),
        }
        // A pipe disconnect can precede release of the final server handle.
        // Also bound the retry rate if a peer repeatedly announces shutdown.
        drop(stream);
        tokio::time::sleep(Duration::from_millis(40)).await;
        ensure!(
            tokio::time::Instant::now() < end,
            "the previous window did not finish closing"
        );
    }
}

// Only a confirmed CLOSING owns a notice. Drop it before attempting to bind
// or forward, while the request is still ours to cancel without ambiguity.
#[cfg(windows)]
async fn while_closing<T>(release: impl Future<Output = T>, notice: Notice<'_>) -> Option<T> {
    tokio::select! {
        biased;
        result = release => Some(result),
        () = async {
            tokio::time::sleep(Duration::from_secs(2)).await;
            notice().await
        } => None,
    }
}

async fn hold_launch(
    mut stream: transport::BoxStream,
    waiting: &mut Vec<transport::BoxStream>,
    _check: bool,
) -> Result<()> {
    ensure!(waiting.len() < MAX_LAUNCHES, "too many waiting launches");
    stream.write_u8(CLOSING).await?;
    stream.flush().await?;
    waiting.push(stream);
    #[cfg(all(windows, debug_assertions))]
    if _check {
        CHECK_WAITING.notify_one();
    }
    Ok(())
}

async fn listen(
    id: Identity,
    root: &Path,
    version: &str,
    send: Sender<Request>,
    check: bool,
    inputs: Option<&[String]>,
    #[cfg(windows)] notice: Notice<'_>,
) -> Result<Option<tokio::task::JoinHandle<()>>> {
    let files = ControlFiles::open(root.join("launch"), true)?;
    let Some(mut listener) = admit(
        id,
        &files,
        inputs,
        #[cfg(windows)]
        notice,
    )
    .await?
    else {
        return Ok(None);
    };
    #[cfg(windows)]
    {
        // On unclean exit the pipe can disappear before the writer handle.
        // Keep the new endpoint exclusive, but accept nothing and leave page
        // storage alone until the previous writer releases the directory.
        let until = tokio::time::Instant::now() + WAIT;
        loop {
            match zephium_store::lock_legacy_store(root) {
                Ok(_) => break,
                Err(zephium_store::StoreOpenError::AlreadyOpen)
                    if tokio::time::Instant::now() < until =>
                {
                    tokio::time::sleep(Duration::from_millis(40)).await;
                }
                Err(error) => return Err(error.into()),
            }
        }
    }
    // Queue the winner's own addresses before another client can fill the queue.
    if let Some(inputs) = inputs.filter(|items| !items.is_empty()) {
        send.try_send(open(inputs.to_vec()))?;
    }
    files.publish(&Discovery {
        protocol: zephium_control::wire::PROTOCOL,
        endpoint: listener.endpoint().into(),
        pid: std::process::id(),
        exe: std::env::current_exe()?.canonicalize()?,
        #[cfg(windows)]
        app_version: format!("{version}{PROBE_VERSION}"),
        #[cfg(not(windows))]
        app_version: version.to_owned(),
        profiles: vec![],
    })?;
    // listen is entered on the UI thread, but the listener runs on a
    // worker. Capture the UI gate before spawning, never the worker's TLS.
    let views = zephium_engine::ViewConstruction::current();
    Ok(Some(tokio::spawn(async move {
        let mut waiting = Vec::new();
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                tokio::time::sleep(Duration::from_millis(100)).await;
                continue;
            };
            let _ = tokio::time::timeout(WAIT, async {
                let n = stream.read_u32().await? as usize;
                #[cfg(windows)]
                let n = if n == 0 {
                    if send.is_closed() {
                        return hold_launch(stream, &mut waiting, check).await;
                    }
                    stream.write_u8(READY).await?;
                    stream.read_u32().await? as usize
                } else {
                    n
                };
                ensure!(n <= LIMIT);
                let mut bytes = vec![0; n];
                stream.read_exact(&mut bytes).await?;
                let request = match serde_json::from_slice::<Option<Vec<String>>>(&bytes)? {
                    Some(inputs) if inputs.is_empty() => Request::NewWindow,
                    Some(inputs) if inputs.len() <= MAX_EXTERNAL_TARGETS => open(inputs),
                    None if check => Request::QuitCheck,
                    _ => anyhow::bail!("invalid launch request"),
                };
                // QuitCheck only requests a quit. The desktop may still be
                // waiting for an answer or for the first policy receipts.
                let sent = if matches!(request, Request::QuitCheck)
                    && !crate::documents::PdfInput::any_edited()
                {
                    views.accept_quit(|| send.try_send(request))
                } else {
                    send.try_send(request)
                };
                match sent {
                    Ok(()) => {
                        stream.write_u8(ACCEPTED).await?;
                        stream.flush().await?;
                        // DisconnectNamedPipe discards unread replies. The client
                        // closes on ACCEPTED. The enclosing timeout bounds this read.
                        #[cfg(windows)]
                        let _ = stream.read_u8().await;
                    }
                    Err(async_channel::TrySendError::Closed(_)) => {
                        return hold_launch(stream, &mut waiting, check).await;
                    }
                    Err(async_channel::TrySendError::Full(_)) => anyhow::bail!("launch queue full"),
                }
                Ok::<_, anyhow::Error>(())
            })
            .await;
        }
    })))
}

pub fn read_file(path: &Path) -> Result<(String, Vec<u8>)> {
    use std::io::Read;
    let meta = std::fs::symlink_metadata(path)?;
    ensure!(meta.is_file() && meta.len() <= 32 << 20);
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(0x0020_0000);
    }
    let f = options.open(path)?;
    ensure!(f.metadata()?.is_file());
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    f.take(meta.len() + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 == meta.len());
    Ok((
        path.file_name()
            .context("missing file name")?
            .to_string_lossy()
            .into_owned(),
        bytes,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    async fn listen(
        id: Identity,
        root: &Path,
        version: &str,
        send: Sender<Request>,
        check: bool,
        inputs: Option<&[String]>,
    ) -> Result<Option<tokio::task::JoinHandle<()>>> {
        super::listen(
            id,
            root,
            version,
            send,
            check,
            inputs,
            #[cfg(windows)]
            &|| Box::pin(std::future::pending()),
        )
        .await
    }

    type Owner = (
        tokio::task::JoinHandle<()>,
        async_channel::Receiver<Request>,
    );

    struct Launches {
        dir: tempfile::TempDir,
        id: Identity,
        #[cfg(windows)]
        files: ControlFiles,
        #[cfg(windows)]
        notices: tokio::sync::watch::Sender<()>,
    }

    impl Launches {
        fn new(case: &str) -> Self {
            let dir = tempfile::tempdir().unwrap();
            #[cfg(windows)]
            let files = ControlFiles::open(dir.path().join("launch"), true).unwrap();
            let id =
                Identity::parse(&format!("app.zephium.{case}-{}", std::process::id())).unwrap();
            Self {
                dir,
                id,
                #[cfg(windows)]
                files,
                #[cfg(windows)]
                notices: tokio::sync::watch::channel(()).0,
            }
        }

        async fn closing(&self) -> tokio::task::JoinHandle<()> {
            let (send, requests) = async_channel::bounded(2);
            let task = listen(
                self.id.clone(),
                self.dir.path(),
                "test",
                send,
                true,
                Some(&[]),
            )
            .await
            .unwrap()
            .unwrap();
            tokio::task::yield_now().await;
            requests.close();
            task
        }

        fn launch(&self, address: &'static str) -> tokio::task::JoinHandle<Result<Option<Owner>>> {
            let id = self.id.clone();
            let root = self.dir.path().to_owned();
            #[cfg(windows)]
            let notices = self.notices.clone();
            tokio::spawn(async move {
                let (send, requests) = async_channel::bounded(4);
                let inputs = [address.to_owned()];
                Ok(super::listen(
                    id,
                    &root,
                    "test",
                    send,
                    true,
                    Some(&inputs),
                    #[cfg(windows)]
                    &|| {
                        let visible = notices.subscribe();
                        Box::pin(async move {
                            let _visible = visible;
                            std::future::pending().await
                        })
                    },
                )
                .await?
                .map(|task| (task, requests)))
            })
        }

        async fn quit_check(&self) {
            let (send, _requests) = async_channel::bounded(2);
            assert!(
                listen(self.id.clone(), self.dir.path(), "test", send, true, None)
                    .await
                    .unwrap()
                    .is_none()
            );
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_page_key_stays_and_only_this_account_reads_it() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("page-key");
        let key = page_key(&path).unwrap();
        assert_ne!(key, [0; 16]);
        assert_eq!(page_key(&path).unwrap(), key);
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    #[tokio::test]
    async fn accepting_quit_seals_native_creation_before_the_ui_picks_up_the_launch() {
        let launches = Launches::new("quit-admission");
        let (send, requests) = async_channel::bounded(2);
        let views = zephium_engine::ViewConstruction::current();
        let owner = listen(
            launches.id.clone(),
            launches.dir.path(),
            "test",
            send,
            true,
            Some(&["https://last.invalid/".into()]),
        )
        .await
        .unwrap()
        .unwrap();
        assert!(!views.stopping());
        launches.quit_check().await;
        assert!(views.stopping());
        assert!(matches!(requests.try_recv(), Ok(Request::Show(items)) if items.len() == 1));
        assert!(matches!(requests.try_recv(), Ok(Request::QuitCheck)));
        owner.abort();
    }

    async fn handover(case: &str, addresses: &[&'static str]) {
        let launches = Launches::new(case);
        let closing = launches.closing().await;
        let mut waiters = Vec::new();
        for address in addresses {
            waiters.push(launches.launch(address));
            tokio::task::yield_now().await;
            // The listener handles requests in order. A reply to this next
            // request witnesses that the preceding launch met the old owner.
            launches.quit_check().await;
        }
        tokio::time::pause();
        tokio::time::advance(Duration::from_secs(10)).await;
        #[cfg(windows)]
        tokio::task::yield_now().await;
        #[cfg(windows)]
        assert_eq!(launches.notices.receiver_count(), addresses.len());
        tokio::time::resume();
        assert!(
            waiters.iter().all(|w| !w.is_finished()),
            "old owner must remain exclusive"
        );
        closing.abort();
        let _ = closing.await;
        let mut winner = None;
        for waiter in waiters {
            if let Some(owner) = waiter.await.unwrap().unwrap() {
                assert!(winner.replace(owner).is_none());
            }
        }
        let (owner, requests) = winner.unwrap();
        #[cfg(windows)]
        assert_eq!(launches.notices.receiver_count(), 0);
        let mut received = Vec::new();
        while let Ok(request) = requests.try_recv() {
            let Request::Show(items) = request else {
                panic!("expected addresses")
            };
            received.extend(items);
        }
        assert_eq!(received.len(), addresses.len());
        for address in addresses {
            assert!(received.contains(&target(address).unwrap()));
        }
        owner.abort();
        let _ = owner.await;
    }

    #[tokio::test]
    async fn launch_waits_for_the_closing_owner_and_keeps_its_address() {
        handover("one", &["https://one.invalid/"]).await;
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn quit_between_ready_and_the_address_returns_closing() {
        let launches = Launches::new("after-ready");
        let (send, requests) = async_channel::bounded(1);
        let old = listen(
            launches.id.clone(),
            launches.dir.path(),
            "test",
            send,
            true,
            Some(&[]),
        )
        .await
        .unwrap()
        .unwrap();
        let discovery = launches.files.discovery().unwrap();
        let mut peer = transport::connect(launches.id.clone(), &discovery)
            .await
            .unwrap();
        peer.write_u32(0).await.unwrap();
        assert_eq!(peer.read_u8().await.unwrap(), READY);
        requests.close();
        let bytes = serde_json::to_vec(&["https://one.invalid/"]).unwrap();
        peer.write_u32(bytes.len() as u32).await.unwrap();
        peer.write_all(&bytes).await.unwrap();
        assert_eq!(peer.read_u8().await.unwrap(), CLOSING);
        assert!(requests.is_empty());
        // The socket stays open until the old owner releases its listener.
        assert!(
            tokio::time::timeout(Duration::from_millis(50), peer.read_u8())
                .await
                .is_err()
        );
        old.abort();
        let _ = old.await;
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn shutdown_during_the_probe_keeps_the_unsent_request() {
        let launches = Launches::new("probe-exit");
        let mut old = Listener::bind(launches.id.clone()).await.unwrap();
        launches
            .files
            .publish(&Discovery {
                protocol: zephium_control::wire::PROTOCOL,
                endpoint: old.endpoint().into(),
                pid: std::process::id(),
                exe: std::env::current_exe().unwrap().canonicalize().unwrap(),
                app_version: format!("test{PROBE_VERSION}"),
                profiles: vec![],
            })
            .unwrap();
        let address = "https://one.invalid/";
        let waiter = launches.launch(address);
        let (mut client, _) = tokio::time::timeout(WAIT, old.accept())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(client.read_u32().await.unwrap(), 0);
        drop(client);
        drop(old);
        let (owner, requests) = waiter.await.unwrap().unwrap().unwrap();
        let Request::Show(items) = requests.try_recv().unwrap() else {
            panic!("lost link")
        };
        assert_eq!(items, [target(address).unwrap()]);
        assert!(requests.is_empty());
        owner.abort();
        let _ = owner.await;
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn a_free_pipe_cannot_admit_a_launch_while_the_store_is_locked() {
        let launches = Launches::new("writer-exit");
        let writer = std::fs::File::create_new(launches.dir.path().join(".store-lock")).unwrap();
        writer.try_lock().unwrap();
        let (send, requests) = async_channel::bounded(2);
        let address = "https://waiting.invalid/";
        let inputs = [address.to_owned()];
        let start = listen(
            launches.id.clone(),
            launches.dir.path(),
            "test",
            send,
            true,
            Some(&inputs),
        );
        tokio::pin!(start);
        assert!(tokio::time::timeout(Duration::from_millis(100), &mut start)
            .await
            .is_err());
        assert!(requests.is_empty());
        assert!(launches.files.discovery().is_err());
        drop(writer);
        let owner = start.await.unwrap().unwrap();
        let Request::Show(items) = requests.try_recv().unwrap() else {
            panic!("missing pending address");
        };
        assert_eq!(items, [target(address).unwrap()]);
        assert!(requests.is_empty());
        owner.abort();
        let _ = owner.await;
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn an_empty_relaunch_waits_and_opens_its_own_window() {
        let launches = Launches::new("empty-reopen");
        let old = launches.closing().await;
        let (send, requests) = async_channel::bounded(1);
        let start = listen(
            launches.id.clone(),
            launches.dir.path(),
            "test",
            send,
            true,
            Some(&[]),
        );
        tokio::pin!(start);
        tokio::select! {
            biased;
            _ = &mut start => panic!("a closing owner accepted the new window"),
            _ = launches.quit_check() => {}
        }
        old.abort();
        let _ = old.await;
        let owner = start
            .await
            .unwrap()
            .expect("new start owns its initial window");
        assert!(requests.is_empty(), "do not add a duplicate window");
        owner.abort();
        let _ = owner.await;
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn a_lost_reply_does_not_replay_a_possibly_accepted_link() {
        let launches = Launches::new("before-reply");
        let mut old = Listener::bind(launches.id.clone()).await.unwrap();
        launches
            .files
            .publish(&Discovery {
                protocol: zephium_control::wire::PROTOCOL,
                endpoint: old.endpoint().into(),
                pid: std::process::id(),
                exe: std::env::current_exe().unwrap().canonicalize().unwrap(),
                app_version: "test".into(),
                profiles: vec![],
            })
            .unwrap();
        let url = "https://one.invalid/";
        let waiter = launches.launch(url);
        let (mut client, _) = tokio::time::timeout(WAIT, old.accept())
            .await
            .unwrap()
            .unwrap();
        let n = client.read_u32().await.unwrap() as usize;
        assert!(n <= LIMIT);
        let mut bytes = vec![0; n];
        client.read_exact(&mut bytes).await.unwrap();
        assert_eq!(
            serde_json::from_slice::<Vec<String>>(&bytes).unwrap(),
            [url]
        );
        // The owner received the link, then exited before acknowledging it.
        drop(client);
        drop(old);
        assert!(waiter.await.unwrap().is_err());
    }

    #[tokio::test]
    async fn two_waiters_elect_one_owner_and_deliver_both_addresses_once() {
        handover("two", &["https://one.invalid/", "https://two.invalid/"]).await;
    }

    #[tokio::test]
    async fn closing_owner_cannot_hold_a_launch_forever() {
        let launches = Launches::new("stalled");
        let owner = launches.closing().await;
        let waiter = launches.launch("https://one.invalid/");
        tokio::task::yield_now().await;
        launches.quit_check().await;
        tokio::time::pause();
        tokio::time::advance(Duration::from_secs(28)).await;
        tokio::task::yield_now().await;
        assert!(!waiter.is_finished());
        tokio::time::advance(Duration::from_secs(6)).await;
        assert!(matches!(waiter.await, Ok(Err(_))));
        #[cfg(windows)]
        assert_eq!(launches.notices.receiver_count(), 0);
        owner.abort();
        let _ = owner.await;
    }
    #[cfg(windows)]
    #[tokio::test(start_paused = true)]
    async fn a_fast_release_never_shows_and_closing_the_notice_cancels_the_wait() {
        let short = tokio::time::sleep(Duration::from_millis(1999));
        assert_eq!(
            while_closing(short, &|| panic!("early notice")).await,
            Some(())
        );
        let start = tokio::time::Instant::now();
        assert_eq!(
            while_closing(std::future::pending::<()>(), &|| Box::pin(async {})).await,
            None
        );
        assert_eq!(start.elapsed(), Duration::from_secs(2));
    }

    #[tokio::test]
    async fn quit_check_never_becomes_an_owner() {
        let launches = Launches::new("quit");
        let owner = launches.closing().await;
        launches.quit_check().await;
        owner.abort();
        let _ = owner.await;
        launches.quit_check().await;
    }
    #[test]
    fn stable_bundle_continues_one_but_storage_and_credentials_stay_isolated() {
        let settings: serde_json::Value =
            serde_json::from_str(include_str!("../../../packaging/release.json")).unwrap();
        assert_eq!(
            settings["identifier"],
            zephium_credentials::RELEASE_IDENTITY
        );
        assert_eq!(settings["storageIdentifier"], Identity::STABLE.identifier());
        assert_eq!(
            settings["developmentIdentifier"],
            Identity::DEV.identifier()
        );
        assert_ne!(Identity::DEV, Identity::STABLE);
        for id in [Identity::DEV, Identity::STABLE] {
            assert_ne!(id.identifier(), zephium_credentials::RELEASE_IDENTITY);
        }
    }

    #[test]
    fn external_data_is_not_a_command() {
        for input in [
            "--quit-check",
            "/morning\n",
            "javascript:alert(1)",
            "https://ipc.localhost/",
            "http://user:pass@example.org",
            "https://user@example.org",
            "zephium://settings",
            &format!("https://example.org/{}", "a".repeat(MAX_URL_BYTES)),
            "file://share/doc",
            "file:///tmp/%00",
            "relative.txt",
            "data:,hi",
        ] {
            assert!(target(input).is_none(), "{input}");
        }
        let Request::Show(items) = open(vec!["https://example.org".into(); 100]) else {
            panic!()
        };
        assert_eq!(items.len(), MAX_EXTERNAL_TARGETS);
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().canonicalize().unwrap().join("a b.txt");
        std::fs::write(&file, "contents").unwrap();
        let url = url::Url::from_file_path(&file).unwrap();
        assert_eq!(
            target(url.as_str()),
            Some(Target::File(url.to_file_path().unwrap()))
        );
        assert_eq!(read_file(&file).unwrap().1, b"contents");
    }

    #[tokio::test]
    async fn second_instance_forwards_to_verified_peer() {
        let tmp = tempfile::tempdir().unwrap();
        let id = Identity::parse(&format!("app.zephium.test-{}", std::process::id())).unwrap();
        let (send, rx) = async_channel::bounded(2);
        let task = listen(
            id.clone(),
            tmp.path(),
            "test",
            send.clone(),
            false,
            Some(&[]),
        )
        .await
        .unwrap()
        .unwrap();
        assert!(listen(
            id.clone(),
            tmp.path(),
            "test",
            send.clone(),
            false,
            Some(&[])
        )
        .await
        .unwrap()
        .is_none());
        assert!(matches!(rx.recv().await, Ok(Request::NewWindow)));
        let urls = vec!["https://example.org/".into(), "data:,hi".into()];
        assert!(listen(id, tmp.path(), "test", send, false, Some(&urls))
            .await
            .unwrap()
            .is_none());
        let Request::Show(items) = rx.recv().await.unwrap() else {
            panic!()
        };
        assert_eq!(items, vec![target(&urls[0]).unwrap()]);
        task.abort();
        let _ = task.await;
    }
}
