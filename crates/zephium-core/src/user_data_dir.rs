//! Chromium-compatible `--user-data-dir` selection for native hosts.
//!
//! The selected root replaces the host application data directory for durable
//! browser state: settings, databases, bookmarks, sessions and WebView data.
//! Arguments are parsed before any window or WebView exists so an invalid flag
//! fails closed with a structured error instead of an undriven startup dialog.

use std::ffi::{OsStr, OsString};
use std::fmt;
use std::path::{Path, PathBuf};

const FLAG: &str = "--user-data-dir";
const ATTACHED: &str = "--user-data-dir=";

/// A rejected `--user-data-dir` argument.
///
/// Variants carry the offending path or I/O kind so callers can report a
/// machine-readable [`Self::code`] without parsing the message.
#[derive(Debug, PartialEq, Eq)]
pub enum SelectionError {
    /// The flag was not followed by a path.
    MissingValue,
    /// The flag appeared more than once.
    Repeated,
    /// The supplied path was empty.
    EmptyPath,
    /// The supplied path exists but is not a directory.
    NotADirectory(PathBuf),
    /// The path could not be inspected or created.
    Unavailable {
        /// The path that failed.
        path: PathBuf,
        /// The underlying I/O error kind.
        source: std::io::ErrorKind,
    },
}

impl SelectionError {
    /// Stable machine-readable name for this rejection.
    pub fn code(&self) -> &'static str {
        match self {
            Self::MissingValue => "missing-value",
            Self::Repeated => "repeated",
            Self::EmptyPath => "empty-path",
            Self::NotADirectory(_) => "not-a-directory",
            Self::Unavailable { .. } => "unavailable",
        }
    }
}

impl fmt::Display for SelectionError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let detail = match self {
            Self::MissingValue => "a path is required".to_owned(),
            Self::Repeated => "the flag was given more than once".to_owned(),
            Self::EmptyPath => "the path is empty".to_owned(),
            Self::NotADirectory(path) => format!("not a directory: {}", path.display()),
            Self::Unavailable { path, source } => {
                format!("unavailable: {}: {source}", path.display())
            }
        };
        write!(formatter, "{FLAG} ({}): {detail}", self.code())
    }
}

/// Returns the value of the last accepted flag form, or `None` when absent.
///
/// Both `--user-data-dir PATH` and `--user-data-dir=PATH` are accepted.
/// Unrelated arguments are left to their own consumers.
pub fn parse<I, S>(arguments: I) -> Result<Option<OsString>, SelectionError>
where
    I: IntoIterator<Item = S>,
    S: Into<OsString>,
{
    let mut arguments = arguments.into_iter().map(Into::into);
    let mut selected = None;
    while let Some(argument) = arguments.next() {
        let value = if argument.as_os_str() == OsStr::new(FLAG) {
            arguments.next().ok_or(SelectionError::MissingValue)?
        } else if let Some(value) = attached_value(&argument) {
            value
        } else {
            continue;
        };
        if selected.is_some() {
            return Err(SelectionError::Repeated);
        }
        selected = Some(value);
    }
    Ok(selected)
}

fn attached_value(argument: &OsStr) -> Option<OsString> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::{OsStrExt as _, OsStringExt as _};
        argument
            .as_bytes()
            .strip_prefix(ATTACHED.as_bytes())
            .map(|value| OsString::from_vec(value.to_vec()))
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::{OsStrExt as _, OsStringExt as _};
        let prefix: Vec<u16> = ATTACHED.encode_utf16().collect();
        let argument: Vec<u16> = argument.encode_wide().collect();
        argument
            .strip_prefix(prefix.as_slice())
            .map(OsString::from_wide)
    }
    #[cfg(not(any(unix, windows)))]
    {
        argument
            .to_str()
            .and_then(|argument| argument.strip_prefix(ATTACHED))
            .map(OsString::from)
    }
}

/// Parses and resolves the flag from the process arguments.
///
/// Relative paths resolve from the process current directory.
pub fn from_env() -> Result<Option<PathBuf>, SelectionError> {
    let Some(value) = parse(std::env::args_os().skip(1))? else {
        return Ok(None);
    };
    let current_dir = std::env::current_dir().map_err(|error| SelectionError::Unavailable {
        path: PathBuf::from("."),
        source: error.kind(),
    })?;
    resolve(&value, &current_dir).map(Some)
}

/// Resolves a requested root, creating a missing directory privately.
///
/// An existing path must already be a directory and keeps its permissions.
pub fn resolve(value: &OsStr, current_dir: &Path) -> Result<PathBuf, SelectionError> {
    if value.is_empty() {
        return Err(SelectionError::EmptyPath);
    }
    let requested = Path::new(value);
    let path = if requested.is_absolute() {
        requested.to_path_buf()
    } else {
        current_dir.join(requested)
    };
    match std::fs::metadata(&path) {
        Ok(metadata) if metadata.is_dir() => Ok(path),
        Ok(_) => Err(SelectionError::NotADirectory(path)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            create_private(&path).map_err(|error| SelectionError::Unavailable {
                path: path.clone(),
                source: error.kind(),
            })?;
            Ok(path)
        }
        Err(error) => Err(SelectionError::Unavailable {
            path,
            source: error.kind(),
        }),
    }
}

/// Chooses the selected root, consulting the default only when none was given.
pub fn select_root<E>(
    default: impl FnOnce() -> Result<PathBuf, E>,
    selected: Option<&Path>,
) -> Result<PathBuf, E> {
    match selected {
        Some(path) => Ok(path.to_path_buf()),
        None => default(),
    }
}

fn private_directory(path: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt as _;
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(path)
    }
    #[cfg(not(unix))]
    {
        // Windows inherits the destination parent's DACL. An explicit
        // protected DACL for an arbitrary root needs its own native adapter.
        std::fs::create_dir_all(path)
    }
}

fn create_private(path: &Path) -> std::io::Result<()> {
    match private_directory(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            if std::fs::metadata(path).is_ok_and(|metadata| metadata.is_dir()) {
                Ok(())
            } else {
                Err(error)
            }
        }
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arguments(values: &[&str]) -> Vec<OsString> {
        values.iter().map(OsString::from).collect()
    }

    #[test]
    fn parses_separate_and_attached_flag_forms() {
        assert_eq!(
            parse(arguments(&["--other", FLAG, "profile"])).unwrap(),
            Some(OsString::from("profile"))
        );
        assert_eq!(
            parse(arguments(&["--user-data-dir=profile"])).unwrap(),
            Some(OsString::from("profile"))
        );
        assert_eq!(parse(arguments(&["--other"])).unwrap(), None);
        assert_eq!(
            parse(arguments(&[FLAG])).unwrap_err(),
            SelectionError::MissingValue
        );
    }

    #[test]
    fn resolves_relative_path_from_current_directory() {
        let current = tempfile::tempdir().unwrap();
        let resolved = resolve(OsStr::new("nested/profile"), current.path()).unwrap();
        assert_eq!(resolved, current.path().join("nested/profile"));
        assert!(resolved.is_dir());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = std::fs::metadata(&resolved).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o700);
        }
    }

    #[test]
    fn rejects_invalid_paths() {
        let current = tempfile::tempdir().unwrap();
        assert_eq!(
            resolve(OsStr::new(""), current.path()).unwrap_err(),
            SelectionError::EmptyPath
        );
        let file = current.path().join("profile");
        std::fs::write(&file, b"not a directory").unwrap();
        assert_eq!(
            resolve(file.as_os_str(), current.path()).unwrap_err(),
            SelectionError::NotADirectory(file)
        );
        let blocked = current.path().join("profile/child");
        assert!(matches!(
            resolve(blocked.as_os_str(), current.path()),
            Err(SelectionError::Unavailable { .. })
        ));
    }

    #[test]
    fn rejects_repeated_flag() {
        assert_eq!(
            parse(arguments(&[FLAG, "one", "--user-data-dir=two"])).unwrap_err(),
            SelectionError::Repeated
        );
    }

    #[test]
    fn resolved_directory_replaces_the_default_root() {
        let selected = Path::new("/tmp/zephium-profile");
        let root = select_root::<std::io::Error>(
            || panic!("the default root must not be consulted"),
            Some(selected),
        )
        .unwrap();
        assert_eq!(root, selected);
        let root = select_root(
            || Ok::<PathBuf, std::io::Error>(PathBuf::from("/tmp/default")),
            None,
        )
        .unwrap();
        assert_eq!(root, PathBuf::from("/tmp/default"));
    }
}
