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
        Ok(base
            .filter(|b| b.is_absolute())
            .ok_or_else(untrusted)?
            .join(self.identifier())
            .join("control"))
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
pub async fn connect(id: Identity, d: &Discovery) -> io::Result<BoxStream> {
    if d.protocol != 1 || native::address(id)? != d.endpoint {
        return Err(untrusted());
    }
    native::connect(d).await
}

#[cfg(test)]
mod tests {
    use super::*;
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
