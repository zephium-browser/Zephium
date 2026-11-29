use serde::{Deserialize, Serialize};
use std::{
    io,
    path::{Path, PathBuf},
};
use tokio::io::{AsyncRead, AsyncWrite};

#[cfg(target_os = "macos")]
pub(crate) mod macos;
#[cfg(target_os = "macos")]
pub(crate) use macos as native;
#[cfg(windows)]
pub(crate) mod windows;
pub use native::Listener;
#[cfg(windows)]
pub(crate) use windows as native;

pub trait Stream: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Stream for T {}
pub type BoxStream = Box<dyn Stream>;

#[derive(Clone, Copy, Debug)]
pub enum Identity {
    Stable,
    Dev,
}
impl Identity {
    pub fn identifier(self) -> &'static str {
        match self {
            Self::Stable => "app.zephium",
            Self::Dev => "app.zephium.dev",
        }
    }
    pub fn control_dir(self) -> io::Result<PathBuf> {
        #[cfg(target_os = "macos")]
        let base =
            std::env::var_os("HOME").map(|s| PathBuf::from(s).join("Library/Application Support"));
        #[cfg(windows)]
        let base = std::env::var_os("APPDATA").map(PathBuf::from);
        self.control_dir_at(&base.ok_or_else(untrusted)?)
    }

    fn control_dir_at(self, base: &Path) -> io::Result<PathBuf> {
        if !base.is_absolute() {
            return Err(untrusted());
        }
        let root = base.join(self.identifier());
        #[cfg(windows)]
        let root = zephium_core::webview2::resolve_data_root(&root)?;
        Ok(root.join("control"))
    }
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RegularProfile {
    pub id: String,
    pub name: String,
    pub default: bool,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Discovery {
    pub protocol: u32,
    pub endpoint: PathBuf,
    pub pid: u32,
    pub exe: PathBuf,
    pub app_version: String,
    pub profiles: Vec<RegularProfile>,
}
pub(crate) fn untrusted() -> io::Error {
    io::Error::new(
        io::ErrorKind::PermissionDenied,
        "Something else is listening where Zephium should be.",
    )
}
fn verify_peer(
    same_user: bool,
    pid: u32,
    image: Option<&Path>,
    expected: Option<&Discovery>,
) -> io::Result<u32> {
    if !same_user || pid == 0 {
        return Err(untrusted());
    }
    if let Some(d) = expected {
        if d.pid != pid
            || !d.exe.is_absolute()
            || image.and_then(|p| p.canonicalize().ok()).as_ref() != Some(&d.exe)
        {
            return Err(untrusted());
        }
    }
    Ok(pid)
}
pub fn parent_process_name(peer_pid: u32) -> Option<String> {
    let name = native::parent_name(peer_pid)?;
    parent_label(&name).map(str::to_owned)
}

fn parent_label(name: &str) -> Option<&str> {
    let name = name.trim();
    (!name.is_empty()
        && name.chars().count() <= 80
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.' | '+' | '(' | ')')))
    .then_some(name)
}

pub async fn connect(id: Identity, d: &Discovery) -> io::Result<BoxStream> {
    if d.protocol != 1 || native::address(id)? != d.endpoint {
        return Err(untrusted());
    }
    native::connect(d).await
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(windows)]
    #[test]
    fn cli_reads_desktop_grant_through_a_profile_junction() {
        use crate::{
            auth::Token,
            files::{ControlFiles, GrantFile},
        };
        let temp = tempfile::tempdir().unwrap();
        let real = temp.path().join("relocated");
        let roaming = Path::new("AppData").join("Roaming");
        let app = real.join(&roaming).join(Identity::Dev.identifier());
        std::fs::create_dir_all(&app).unwrap();
        let link = temp.path().join("profile");
        assert!(std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&link)
            .arg(&real)
            .status()
            .unwrap()
            .success());
        let desktop = ControlFiles::open(
            zephium_core::webview2::resolve_data_root(&app)
                .unwrap()
                .join("control"),
            true,
        )
        .unwrap();
        let id = ulid::Ulid::new().to_string();
        let grant = desktop
            .write_grant(&GrantFile {
                client: id.clone(),
                token: Token::generate().unwrap(),
            })
            .unwrap();
        let cli = ControlFiles::open(
            Identity::Dev.control_dir_at(&link.join(roaming)).unwrap(),
            false,
        )
        .unwrap();
        assert_eq!(cli.read_grant(&grant).unwrap().client, id);
        assert!(cli.read_grant(&temp.path().join(id)).is_err());
    }

    #[test]
    fn pairing_parent_is_only_a_short_display_name() {
        assert_eq!(
            parent_label("Windows Terminal.exe"),
            Some("Windows Terminal.exe")
        );
        assert_eq!(parent_label("zsh"), Some("zsh"));
        for invalid in [
            "",
            "path/to/parent",
            "bad\nname",
            "evil\u{202e}exe",
            &"x".repeat(81),
        ] {
            assert_eq!(parent_label(invalid), None);
        }
    }

    #[test]
    fn peer_checks_refuse_foreign_users_pid_reuse_and_unexpected_images() {
        let exe = std::env::current_exe().unwrap().canonicalize().unwrap();
        let d = Discovery {
            protocol: 1,
            endpoint: "unused".into(),
            pid: 1,
            exe: exe.clone(),
            app_version: "1".into(),
            profiles: vec![],
        };
        assert!(verify_peer(false, 1, None, None).is_err());
        assert!(verify_peer(true, 0, None, None).is_err());
        assert!(verify_peer(true, 2, Some(&exe), Some(&d)).is_err());
        assert!(verify_peer(true, 1, None, Some(&d)).is_err());
        assert_eq!(verify_peer(true, 1, Some(&exe), Some(&d)).unwrap(), 1);
    }
}
