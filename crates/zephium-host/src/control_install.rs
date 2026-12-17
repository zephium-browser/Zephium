use std::{io, path::PathBuf};

use serde::Serialize;

use crate::Client;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

#[derive(Serialize, specta::Type)]
pub struct CliPathStatus {
    pub installed: bool,
    pub on_path: bool,
    pub version: Option<String>,
    pub path: Option<String>,
    pub shell_setup: Option<CliShellSetup>,
}

#[derive(Serialize, specta::Type)]
pub struct CliShellSetup {
    pub shell: Option<String>,
    pub bash: String,
    pub zsh: String,
    pub fish: String,
}

#[derive(Clone, Copy)]
enum Operation {
    Status,
    Install,
    Remove,
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum CliPathError {
    Denied,
    Unavailable,
    Busy,
    Conflict,
    Failed,
}

impl From<io::Error> for CliPathError {
    fn from(error: io::Error) -> Self {
        match error.kind() {
            io::ErrorKind::AlreadyExists => Self::Conflict,
            io::ErrorKind::NotFound | io::ErrorKind::Unsupported => Self::Unavailable,
            _ => Self::Failed,
        }
    }
}

pub async fn control_cli_status(caller: &Client) -> Result<CliPathStatus, CliPathError> {
    apply(caller, Operation::Status, "control_cli_status").await
}

pub async fn control_cli_install(caller: &Client) -> Result<CliPathStatus, CliPathError> {
    apply(caller, Operation::Install, "control_cli_install").await
}

pub async fn control_cli_remove(caller: &Client) -> Result<CliPathStatus, CliPathError> {
    apply(caller, Operation::Remove, "control_cli_remove").await
}

async fn apply(
    caller: &Client,
    operation: Operation,
    _command: &'static str,
) -> Result<CliPathStatus, CliPathError> {
    if !caller.current() || caller.services.temporary {
        return Err(CliPathError::Denied);
    }
    static UPDATING: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
    let permit = UPDATING.try_acquire().map_err(|_| CliPathError::Busy)?;
    let name = "zephium";
    let version = env!("CARGO_PKG_VERSION").to_string();
    let home = std::env::home_dir();

    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        let source = std::env::current_exe()?.with_file_name(if cfg!(windows) {
            "zephium-cli.exe"
        } else {
            "zephium-cli"
        });
        let mut status = platform(operation, &source, name, home)?;
        status.version = source.is_file().then_some(version);
        Ok(status)
    })
    .await
    .map_err(|_| CliPathError::Failed)?
}

fn platform(
    operation: Operation,
    source: &std::path::Path,
    name: &str,
    home: Option<PathBuf>,
) -> io::Result<CliPathStatus> {
    #[cfg(target_os = "macos")]
    {
        let home = home.ok_or(io::ErrorKind::NotFound)?;
        macos::apply(operation, source, name, &home)
    }
    #[cfg(windows)]
    {
        let _ = home;
        windows::apply(operation, source, name)
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let _ = (operation, source, name, home);
        Err(io::ErrorKind::Unsupported.into())
    }
}
