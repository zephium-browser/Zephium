//! Single-instance admission. A separate endpoint from the agent protocol.
//! No command-line switches or page commands cross this channel.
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

static VERSION: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();
pub(crate) fn version() -> Option<&'static str> {
    VERSION.get().copied()
}

pub fn identifier() -> &'static str {
    if cfg!(debug_assertions) {
        Identity::DEV.identifier()
    } else {
        Identity::STABLE.identifier()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    Page(url::Url),
    File(PathBuf),
}

fn target(raw: &str) -> Option<Target> {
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
    pub async fn start(temporary: bool, version: &'static str) -> Result<Option<Self>> {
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
            zephium_credentials::set_identity(identifier())
                .map_err(|_| anyhow::anyhow!("credential identity"))?;
            #[cfg(windows)]
            crate::default_browser::windows::claim(if cfg!(debug_assertions) {
                "Zephium2Dev"
            } else {
                "Zephium2"
            });
            (ProfileDirectory::installed()?, None)
        };
        let (send, requests) = async_channel::bounded(16);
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
            None
        } else {
            let id = Identity::parse(&format!(
                "{}.open{}",
                identifier(),
                check.as_deref().unwrap_or_default()
            ))?;
            let files = ControlFiles::open(root.join("launch"), true)?;
            let Some(task) = listen(
                id,
                files,
                version,
                send.clone(),
                check.is_some(),
                if quit { None } else { Some(&inputs) },
            )
            .await?
            else {
                return Ok(None);
            };
            ensure!(!quit);
            Some(task)
        };
        if !inputs.is_empty() {
            send.try_send(open(inputs))?;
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

async fn listen(
    id: Identity,
    files: ControlFiles,
    version: &str,
    send: Sender<Request>,
    check: bool,
    inputs: Option<&[String]>,
) -> Result<Option<tokio::task::JoinHandle<()>>> {
    let mut listener = match Listener::bind(id.clone()).await {
        Ok(listener) => listener,
        Err(_) => {
            tokio::time::timeout(WAIT, async {
                let mut stream = loop {
                    if let Ok(d) = files.discovery()
                        && let Ok(stream) = transport::connect(id.clone(), &d).await
                    {
                        #[cfg(windows)]
                        // SAFETY: the OS confirmed this server PID and image.
                        unsafe {
                            let _ =
                                windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(
                                    d.pid,
                                );
                        }
                        break stream;
                    }
                    tokio::time::sleep(Duration::from_millis(40)).await;
                };
                let bytes = serde_json::to_vec(&inputs)?;
                ensure!(bytes.len() <= LIMIT);
                stream.write_u32(bytes.len() as u32).await?;
                stream.write_all(&bytes).await?;
                ensure!(stream.read_u8().await? == 1, "request refused");
                Ok::<_, anyhow::Error>(())
            })
            .await
            .context("could not reach the running window")??;
            return Ok(None);
        }
    };
    files.publish(&Discovery {
        protocol: 1,
        endpoint: listener.endpoint().into(),
        pid: std::process::id(),
        exe: std::env::current_exe()?.canonicalize()?,
        app_version: version.to_owned(),
        profiles: vec![],
    })?;
    Ok(Some(tokio::spawn(async move {
        while !send.is_closed() {
            let Ok((mut stream, _)) = listener.accept().await else {
                tokio::time::sleep(Duration::from_millis(100)).await;
                continue;
            };
            let _ = tokio::time::timeout(WAIT, async {
                let n = stream.read_u32().await? as usize;
                ensure!(n <= LIMIT);
                let mut bytes = vec![0; n];
                stream.read_exact(&mut bytes).await?;
                let request = match serde_json::from_slice::<Option<Vec<String>>>(&bytes)? {
                    Some(inputs) if inputs.is_empty() => Request::NewWindow,
                    Some(inputs) if inputs.len() <= MAX_EXTERNAL_TARGETS => open(inputs),
                    None if check => Request::QuitCheck,
                    _ => anyhow::bail!("invalid launch request"),
                };
                send.try_send(request)?;
                stream.write_u8(1).await?;
                stream.flush().await?;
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
    #[test]
    fn bundle_and_storage_use_the_same_isolated_identities() {
        let settings: serde_json::Value =
            serde_json::from_str(include_str!("../../../packaging/release.json")).unwrap();
        assert_eq!(settings["identifier"], Identity::STABLE.identifier());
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
        let files = || ControlFiles::open(tmp.path().join("launch"), true).unwrap();
        let id = Identity::parse(&format!("app.zephium.test-{}", std::process::id())).unwrap();
        let (send, rx) = async_channel::bounded(2);
        let task = listen(id.clone(), files(), "test", send.clone(), false, Some(&[]))
            .await
            .unwrap()
            .unwrap();
        assert!(
            listen(id.clone(), files(), "test", send.clone(), false, Some(&[]))
                .await
                .unwrap()
                .is_none()
        );
        assert!(matches!(rx.recv().await, Ok(Request::NewWindow)));
        let urls = vec!["https://example.org/".into(), "data:,hi".into()];
        assert!(listen(id, files(), "test", send, false, Some(&urls))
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
