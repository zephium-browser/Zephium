//! The desktop decides the default browser through xdg-settings, which knows
//! each environment's own setting (GNOME, KDE, XFCE, plain mimeapps.list).

use std::ffi::OsStr;
use std::path::PathBuf;
use std::process::{Command, Stdio};

const DESKTOP_ID: &str = "app.zephium.desktop";

/// Only an installed desktop entry can be chosen; a development binary has
/// none, and xdg-settings would record a browser that cannot launch.
pub(crate) fn can_request() -> bool {
    installed() && xdg_settings(&["--version"]).is_some()
}

pub(crate) fn is_default() -> bool {
    xdg_settings(&["check", "default-web-browser", DESKTOP_ID])
        .is_some_and(|answer| answer.trim() == "yes")
}

pub(crate) fn request() -> bool {
    can_request() && xdg_settings(&["set", "default-web-browser", DESKTOP_ID]).is_some()
}

fn installed() -> bool {
    data_dirs(
        std::env::var_os("XDG_DATA_HOME").map(PathBuf::from),
        std::env::var_os("HOME").map(PathBuf::from),
        std::env::var_os("XDG_DATA_DIRS").as_deref(),
    )
    .any(|dir| dir.join("applications").join(DESKTOP_ID).is_file())
}

// XDG paths must be absolute. Empty search entries would otherwise
// let the working directory stand in for an installed application.
fn data_dirs(
    data_home: Option<PathBuf>,
    home: Option<PathBuf>,
    system: Option<&OsStr>,
) -> impl Iterator<Item = PathBuf> + '_ {
    let user = data_home.filter(|dir| dir.is_absolute()).or_else(|| {
        home.filter(|dir| dir.is_absolute())
            .map(|dir| dir.join(".local/share"))
    });
    let system = system
        .filter(|dirs| !dirs.is_empty())
        .unwrap_or_else(|| OsStr::new("/usr/local/share:/usr/share"));
    user.into_iter()
        .chain(std::env::split_paths(system).filter(|dir| dir.is_absolute()))
}

/// Runs xdg-settings and returns its output when it succeeded.
fn xdg_settings(arguments: &[&str]) -> Option<String> {
    let output = Command::new("xdg-settings")
        .args(arguments)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_or_relative_data_home_uses_the_home_default() {
        for value in ["", "relative"] {
            let dirs = data_dirs(
                Some(value.into()),
                Some("/home/me".into()),
                Some(OsStr::new("")),
            );
            assert_eq!(
                dirs.collect::<Vec<_>>(),
                ["/home/me/.local/share", "/usr/local/share", "/usr/share"].map(PathBuf::from)
            );
        }
    }

    #[test]
    fn custom_data_home_precedes_only_absolute_system_entries() {
        let dirs = data_dirs(
            Some("/custom".into()),
            Some("/home/me".into()),
            Some(OsStr::new(":/first::relative:/last:")),
        );
        assert_eq!(
            dirs.collect::<Vec<_>>(),
            ["/custom", "/first", "/last"].map(PathBuf::from)
        );
    }

    #[test]
    fn relative_home_cannot_supply_a_desktop_entry() {
        let dirs = data_dirs(None, Some("relative".into()), Some(OsStr::new(":")));
        assert_eq!(dirs.count(), 0);
    }
}
