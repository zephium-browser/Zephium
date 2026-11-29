use crate::args::Channel;
use std::{
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
};
use zephium_control::transport::Identity;

fn channel_id(channel: Channel) -> Identity {
    match channel {
        Channel::Stable => Identity::STABLE,
        Channel::Dev => Identity::DEV,
    }
}

pub fn parse_channel(value: &str) -> Result<Identity, &'static str> {
    match value {
        "stable" => Ok(Identity::STABLE),
        "dev" => Ok(Identity::DEV),
        id => Identity::parse(id).map_err(|_| "expected stable, dev, or a bundle identifier"),
    }
}

pub fn target(
    channel: Option<Identity>,
    exe: impl FnOnce() -> io::Result<PathBuf>,
) -> io::Result<Identity> {
    if let Some(channel) = channel {
        return Ok(channel);
    }
    let exe = exe()?.canonicalize()?;
    #[cfg(target_os = "macos")]
    let bundled = mac_bundle(&exe)?;
    #[cfg(windows)]
    let bundled = windows_install(&exe)?;
    Ok(bundled.unwrap_or_else(|| channel_id(Channel::built())))
}

fn read(path: &Path, limit: u64) -> io::Result<Vec<u8>> {
    if !fs::metadata(path)?.is_file() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let f = fs::File::open(path)?;
    if !f.metadata()?.is_file() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut bytes = Vec::new();
    f.take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(bytes)
}

#[cfg(target_os = "macos")]
fn mac_bundle(exe: &Path) -> io::Result<Option<Identity>> {
    let Some(bundle) = exe
        .ancestors()
        .skip(1)
        .find(|p| p.extension().is_some_and(|s| s.eq_ignore_ascii_case("app")))
    else {
        return Ok(None);
    };
    let plist = plist::Value::from_reader(io::Cursor::new(read(
        &bundle.join("Contents/Info.plist"),
        1024 * 1024,
    )?))
    .map_err(|_| io::ErrorKind::InvalidData)?;
    let id = plist
        .as_dictionary()
        .and_then(|d| d.get("CFBundleIdentifier"))
        .and_then(plist::Value::as_string)
        .ok_or(io::ErrorKind::InvalidData)?;
    Identity::parse(id).map(Some)
}

#[cfg(any(windows, test))]
fn windows_install(exe: &Path) -> io::Result<Option<Identity>> {
    let parent = exe.parent().ok_or(io::ErrorKind::InvalidData)?;
    let dir = if parent
        .file_name()
        .is_some_and(|n| n.eq_ignore_ascii_case("bin"))
    {
        parent.parent().ok_or(io::ErrorKind::InvalidData)?
    } else {
        parent
    };
    installed_identity(dir)
}

#[cfg(any(windows, test))]
fn installed_identity(dir: &Path) -> io::Result<Option<Identity>> {
    let marker = dir.join("zephium.identity");
    let bytes = match read(&marker, 255) {
        Err(e)
            if e.kind() == io::ErrorKind::NotFound
                && !dir.join("zephium-desktop.exe").try_exists()? =>
        {
            return Ok(None)
        }
        other => other?,
    };
    Identity::parse(std::str::from_utf8(&bytes).map_err(|_| io::ErrorKind::InvalidData)?).map(Some)
}

#[cfg(any(windows, test))]
pub(crate) fn verified_install(exe: &Path, identity: &Identity) -> bool {
    exe.is_absolute()
        && exe
            .file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case("zephium-desktop.exe"))
        && exe
            .parent()
            .and_then(|dir| installed_identity(dir).ok().flatten())
            .as_ref()
            == Some(identity)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn explicit_channel_and_standalone_defaults() {
        assert_eq!(
            target(Some(parse_channel("dev").unwrap()), || panic!()).unwrap(),
            Identity::DEV
        );
        assert_eq!(
            target(Some(parse_channel("stable").unwrap()), || panic!()).unwrap(),
            Identity::STABLE
        );
        assert_eq!(
            target(Some(parse_channel("org.example.qa").unwrap()), || panic!())
                .unwrap()
                .identifier(),
            "org.example.qa"
        );
        assert!(parse_channel("../invalid").is_err());
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("cli");
        fs::write(&exe, []).unwrap();
        assert_eq!(
            target(None, || Ok(exe)).unwrap(),
            channel_id(Channel::built())
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn symlink_and_bundle_use_identifier_and_malformed_bundle_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let contents = dir.path().join("Renamed.app/Contents");
        fs::create_dir_all(contents.join("MacOS")).unwrap();
        let exe = contents.join("MacOS/zephium-cli");
        fs::write(&exe, []).unwrap();
        let link = dir.path().join("zephium");
        std::os::unix::fs::symlink(&exe, &link).unwrap();
        for id in ["app.zephium", "app.zephium.dev", "org.example.qa"] {
            let mut dictionary = plist::Dictionary::new();
            dictionary.insert("CFBundleIdentifier".into(), id.into());
            plist::Value::Dictionary(dictionary)
                .to_file_binary(contents.join("Info.plist"))
                .unwrap();
            for path in [&link, &exe] {
                assert_eq!(target(None, || Ok(path.clone())).unwrap().identifier(), id);
            }
        }
        fs::write(contents.join("Info.plist"), b"malformed").unwrap();
        assert!(target(None, || Ok(link)).is_err());
    }

    #[test]
    fn sidecar_and_installed_alias_share_the_installer_identity() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let exe = root.join("zephium-cli.exe");
        fs::write(root.join("zephium-desktop.exe"), []).unwrap();
        assert!(windows_install(&exe).is_err());
        for id in ["app.zephium", "app.zephium.dev", "org.example.qa"] {
            fs::write(root.join("zephium.identity"), id).unwrap();
            let wanted = Identity::parse(id).unwrap();
            assert!(verified_install(&root.join("zephium-desktop.exe"), &wanted));
            assert!(!verified_install(&exe, &wanted));
            assert!(!verified_install(
                &root.join("zephium-desktop.exe"),
                &Identity::parse("another.app").unwrap()
            ));
            for path in [&exe, &root.join("bin/zephium.exe")] {
                assert_eq!(windows_install(path).unwrap().unwrap().identifier(), id);
            }
        }
        fs::write(root.join("zephium.identity"), "../elsewhere").unwrap();
        assert!(windows_install(&exe).is_err());
    }
}
