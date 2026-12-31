use crate::{bounds, process::Command, *};
use std::{
    env,
    ffi::{OsStr, OsString},
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::io::AsyncReadExt;

#[derive(Clone, Default, Debug, PartialEq, Eq)]
pub struct NativeConfig {
    pub codex: Option<PathBuf>,
    pub claude: Option<PathBuf>,
    pub acp: Vec<AcpProgram>,
    #[cfg(all(feature = "record", debug_assertions))]
    pub record_session: Option<(SessionId, PathBuf)>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AcpProgram {
    pub name: String,
    pub program: PathBuf,
    pub args: Vec<String>,
}
#[derive(Clone)]
pub(crate) struct Located {
    #[cfg(all(feature = "record", debug_assertions))]
    pub record_session: Option<(SessionId, PathBuf)>,
    pub provider: Provider,
    pub program: PathBuf,
    pub args: Vec<OsString>,
    pub path: OsString,
    pub version: Option<String>,
    pub signed_in: SignedIn,
    pub below_floor: bool,
    pub config_dir: Option<PathBuf>,
}
impl Located {
    pub fn status(&self) -> ProviderStatus {
        ProviderStatus {
            provider: self.provider.clone(),
            path: Some(self.program.clone()),
            version: self.version.clone(),
            signed_in: self.signed_in.clone(),
            below_floor: self.below_floor,
        }
    }
    pub fn command(&self, cwd: PathBuf) -> Command {
        let mut env: Vec<_> = env::vars_os().filter(|(k, _)| allowed_env(k)).collect();
        env.push(("PATH".into(), self.path.clone()));
        Command {
            log: None,
            #[cfg(target_os = "macos")]
            group_record: None,
            program: self.program.clone(),
            args: self.args.clone(),
            env,
            cwd,
        }
    }
}
fn allowed_env(k: &OsStr) -> bool {
    let upper = k.to_string_lossy().to_ascii_uppercase();
    !upper.starts_with("ZEPHIUM_")
        && !upper.starts_with("TAURI_")
        && upper != "CLAUDECODE"
        && upper != "PATH"
}
pub(crate) fn home() -> Option<PathBuf> {
    env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
}
static ONLY: std::sync::OnceLock<Vec<PathBuf>> = std::sync::OnceLock::new();

/// From now on programs are looked for in these folders and nowhere else. A
/// check names the ones its stand-ins lie in, so that nothing it does can
/// start what the person has. It is said once and stays.
pub fn only_in(folders: Vec<PathBuf>) {
    let _ = ONLY.set(folders);
}

fn folders() -> Vec<PathBuf> {
    if let Some(only) = ONLY.get() {
        return only.clone();
    }
    let mut dirs: Vec<_> = env::split_paths(&env::var_os("PATH").unwrap_or_default())
        .filter(|p| crate::process::local(p))
        .collect();
    #[cfg(unix)]
    if let Some(home) = home() {
        dirs.extend([
            home.join(".local/bin"),
            "/opt/homebrew/bin".into(),
            "/usr/local/bin".into(),
            home.join(".npm-global/bin"),
            home.join(".bun/bin"),
            home.join(".volta/bin"),
            home.join(".claude/local"),
        ]);
        if let Some((_, path)) = home
            .join(".nvm/versions/node")
            .read_dir()
            .ok()
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                Some((
                    semver::Version::parse(e.file_name().to_str()?.trim_start_matches('v')).ok()?,
                    e.path().join("bin"),
                ))
            })
            .filter(|(_, p)| p.is_dir())
            .max()
        {
            dirs.push(path)
        }
    }
    #[cfg(windows)]
    {
        if let Some(home) = home() {
            dirs.push(home.join(".local/bin"))
        }
        for (key, suffix) in [
            ("APPDATA", "npm"),
            ("LOCALAPPDATA", "Microsoft/WinGet/Links"),
            ("USERPROFILE", ".bun/bin"),
        ] {
            if let Some(dir) = env::var_os(key) {
                dirs.push(PathBuf::from(dir).join(suffix))
            }
        }
    }
    dirs.retain(|p| crate::process::local(p) && p.is_dir());
    dirs
}
fn executable(p: &Path) -> Option<PathBuf> {
    if !crate::process::local(p) {
        return None;
    }
    #[cfg(windows)]
    if !crate::process::exe(p) {
        return None;
    }
    let p = p.canonicalize().ok()?;
    let meta = p.metadata().ok()?;
    if !meta.is_file() {
        return None;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if meta.permissions().mode() & 0o111 == 0 {
            return None;
        }
    }
    #[cfg(windows)]
    if !crate::process::exe(&p) {
        return None;
    }
    Some(p)
}
fn search(name: &str, dirs: &[PathBuf]) -> Option<PathBuf> {
    let name = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    dirs.iter().find_map(|p| executable(&p.join(&name)))
}
#[cfg(windows)]
fn shim(name: &str, dirs: &[PathBuf], npm: &Path) -> Option<(PathBuf, Vec<OsString>)> {
    if !npm.is_absolute() || !npm.join(format!("{name}.cmd")).is_file() {
        return None;
    }
    if name == "codex" {
        let arch = std::env::consts::ARCH;
        let program = npm.join(format!(
            "node_modules/@openai/codex/vendor/{arch}-pc-windows-msvc/codex/codex.exe"
        ));
        return Some((executable(&program)?, vec![]));
    }
    let js = npm.join("node_modules/@anthropic-ai/claude-code/cli.js");
    (name == "claude" && js.is_file())
        .then(|| Some((search("node", dirs)?, vec![js.into_os_string()])))?
}
/// Finds built-in agents with filesystem lookups only. Never spawns a process.
pub fn installed(config: &NativeConfig) -> Vec<Provider> {
    installed_in(config, &folders(), npm_folder().as_deref())
}

fn installed_in(config: &NativeConfig, dirs: &[PathBuf], npm: Option<&Path>) -> Vec<Provider> {
    [
        Provider::Claude,
        Provider::Codex,
        Provider::Acp {
            preset_or_custom: crate::acp::presets::GEMINI.into(),
        },
    ]
    .into_iter()
    .filter(|provider| resolve_in(config, provider, dirs, npm).is_some())
    .collect()
}

fn npm_folder() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        let named = ONLY.get().is_none();
        let folder = env::var_os("APPDATA").filter(|_| named)?;
        Some(PathBuf::from(folder).join("npm"))
    }
    #[cfg(not(windows))]
    {
        None
    }
}

pub(crate) fn resolve(config: &NativeConfig, provider: &Provider) -> Option<Located> {
    let mut found = resolve_in(config, provider, &folders(), npm_folder().as_deref())?;
    // A stand-in is often a script, and needs what those need.
    if ONLY.get().is_some() {
        found.path = env::var_os("PATH").unwrap_or_default();
    }
    Some(found)
}

/// Which build of a program this is, as its file says it. Another version is
/// another file. It is only looked at and never started.
pub fn build(config: &NativeConfig, provider: &Provider) -> Option<String> {
    let found = resolve(config, provider)?;
    // Where a script is run, that is the program.
    let script = found.args.first().map(PathBuf::from);
    let file = script.filter(|p| p.is_file()).unwrap_or(found.program);
    let meta = file.metadata().ok()?;
    let at = meta.modified().ok()?;
    let at = at.duration_since(std::time::UNIX_EPOCH).ok()?.as_millis();
    Some(format!("{} {} {at}", file.display(), meta.len()))
}

fn resolve_in(
    config: &NativeConfig,
    provider: &Provider,
    dirs: &[PathBuf],
    npm: Option<&Path>,
) -> Option<Located> {
    #[cfg(not(windows))]
    let _ = npm;
    let (name, over, args) = match provider {
        Provider::Codex => ("codex", config.codex.as_ref(), vec![]),
        Provider::Claude => ("claude", config.claude.as_ref(), vec![]),
        Provider::Acp { preset_or_custom } => {
            if let Some(entry) = config.acp.iter().find(|a| &a.name == preset_or_custom) {
                (
                    "",
                    Some(&entry.program),
                    entry.args.iter().map(OsString::from).collect(),
                )
            } else if preset_or_custom == crate::acp::presets::GEMINI {
                (
                    crate::acp::presets::GEMINI,
                    None,
                    crate::acp::presets::GEMINI_ARGS
                        .iter()
                        .map(OsString::from)
                        .collect(),
                )
            } else {
                return None;
            }
        }
    };
    let (program, args) = if let Some(p) = over {
        (executable(p)?, args)
    } else {
        let result = search(name, dirs).map(|p| (p, args));
        #[cfg(windows)]
        let result = result.or_else(|| shim(name, dirs, npm?));
        result?
    };
    let mut unique = vec![program.parent()?.to_owned()];
    for dir in dirs {
        if !unique.contains(dir) {
            unique.push(dir.clone())
        }
    }
    Some(Located {
        #[cfg(all(feature = "record", debug_assertions))]
        record_session: config.record_session.clone(),
        provider: provider.clone(),
        program,
        args,
        path: env::join_paths(unique).ok()?,
        version: None,
        signed_in: SignedIn::Unknown,
        below_floor: false,
        config_dir: None,
    })
}

pub(crate) async fn probe(loc: &Located, flags: &[&str]) -> Option<(bool, Vec<u8>, Vec<u8>)> {
    let mut cmd = loc.command(home().unwrap_or_else(env::temp_dir));
    if matches!(loc.provider, Provider::Acp { .. }) {
        cmd.args.clear()
    }
    cmd.args.extend(flags.iter().map(OsString::from));
    let (mut child, input, out, err) = cmd.spawn_bounded().await.ok()?;
    drop(input);
    use std::sync::atomic::{AtomicUsize, Ordering};
    let remaining = AtomicUsize::new(bounds::PROBE);
    let read = |mut stream: crate::process::Reader| {
        let remaining = &remaining;
        async move {
            let mut bytes = Vec::new();
            let mut buf = [0; 4096];
            loop {
                let n = stream.read(&mut buf).await.map_err(|_| Failure::Protocol)?;
                if n == 0 {
                    return Ok::<_, Failure>(bytes);
                }
                remaining
                    .try_update(Ordering::Relaxed, Ordering::Relaxed, |total| {
                        total.checked_sub(n)
                    })
                    .map_err(|_| Failure::Overloaded)?;
                bytes.extend_from_slice(&buf[..n]);
            }
        }
    };
    let (status, out, err) = tokio::time::timeout(Duration::from_secs(5), async {
        tokio::try_join!(child.exited(), read(out), read(err))
    })
    .await
    .ok()?
    .ok()?;
    Some((status.success(), out, err))
}
pub(crate) async fn inspect(config: &NativeConfig, p: &Provider) -> Option<Located> {
    static LOOKUPS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(bounds::LIVE + 2);
    let slot = LOOKUPS.try_acquire().ok()?;
    let (config, provider) = (config.clone(), p.clone());
    let mut loc = tokio::time::timeout(
        Duration::from_secs(15),
        tokio::task::spawn_blocking(move || {
            let _slot = slot;
            resolve(&config, &provider)
        }),
    )
    .await
    .ok()?
    .ok()??;
    let (ok, out, _) = probe(&loc, &["--version"]).await?;
    if !ok {
        return None;
    }
    let output = String::from_utf8_lossy(&out);
    let version = output
        .split_whitespace()
        .find_map(|s| semver::Version::parse(s.trim_start_matches('v')).ok());
    let floor = match p {
        Provider::Codex => Some(bounds::CODEX_FLOOR),
        Provider::Claude => Some(bounds::CLAUDE_FLOOR),
        _ => None,
    };
    loc.below_floor = floor.is_some_and(|floor| {
        version
            .as_ref()
            .is_none_or(|v| v < &semver::Version::parse(floor).expect("version floor"))
    });
    loc.version = version.map(|v| v.to_string());
    match p {
        Provider::Codex => {
            if let Some((ok, out, err)) = probe(&loc, &["login", "status"]).await {
                if ok {
                    loc.signed_in = SignedIn::Yes(None)
                } else if [out, err].iter().any(|b| {
                    String::from_utf8_lossy(b)
                        .to_lowercase()
                        .contains("not logged in")
                }) {
                    loc.signed_in = SignedIn::No
                }
            }
        }
        Provider::Claude => {
            if let Some(v) = probe(&loc, &["auth", "status"])
                .await
                .and_then(|(_, out, _)| serde_json::from_slice::<serde_json::Value>(&out).ok())
            {
                loc.signed_in = match v["loggedIn"].as_bool() {
                    Some(true) => SignedIn::Yes(v["email"].as_str().map(|s| bounds::cap(s, 256))),
                    Some(false) => SignedIn::No,
                    None => SignedIn::Unknown,
                };
                loc.config_dir = v["configDirectory"]
                    .as_str()
                    .map(PathBuf::from)
                    .filter(|p| p.is_absolute());
            }
        }
        _ => {}
    }
    Some(loc)
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installed_finds_overrides_and_path_in_provider_order() {
        let temp = tempfile::tempdir().unwrap();
        let dirs = [temp.path().to_path_buf()];
        let config = NativeConfig::default();
        assert!(installed_in(&config, &dirs, None).is_empty());
        for name in ["claude", "codex", "gemini"] {
            let program = temp
                .path()
                .join(format!("{name}{}", env::consts::EXE_SUFFIX));
            std::fs::write(&program, "").unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700)).unwrap();
            }
        }
        assert_eq!(
            installed_in(&config, &dirs, None),
            [
                Provider::Claude,
                Provider::Codex,
                Provider::Acp {
                    preset_or_custom: crate::acp::presets::GEMINI.into()
                },
            ],
        );
        let config = NativeConfig {
            claude: Some(
                temp.path()
                    .join(format!("claude{}", env::consts::EXE_SUFFIX)),
            ),
            codex: Some(PathBuf::from("not-absolute")),
            ..config
        };
        assert_eq!(installed_in(&config, &[], None), [Provider::Claude]);
        assert!(!installed_in(&config, &dirs, None).contains(&Provider::Codex));
    }

    #[cfg(unix)]
    #[test]
    fn installed_never_runs_the_program_it_finds() {
        use std::os::unix::fs::PermissionsExt;
        let temp = tempfile::tempdir().unwrap();
        let program = temp.path().join("codex");
        let marker = temp.path().join("launched");
        std::fs::write(&program, format!("#!/bin/sh\ntouch '{}'", marker.display())).unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700)).unwrap();
        let config = NativeConfig {
            codex: Some(program),
            ..Default::default()
        };
        assert_eq!(installed_in(&config, &[], None), [Provider::Codex]);
        assert!(!marker.exists());
    }

    #[cfg(windows)]
    #[test]
    fn installed_refuses_orphaned_npm_shims() {
        let temp = tempfile::tempdir().unwrap();
        let npm = temp.path();
        let dirs = [npm.to_path_buf()];
        for program in ["claude.cmd", "gemini.cmd", "node.exe"] {
            std::fs::write(npm.join(program), "").unwrap();
        }
        let config = NativeConfig::default();
        assert!(installed_in(&config, &dirs, Some(npm)).is_empty());
        let file = npm.join("node_modules/@anthropic-ai/claude-code/cli.js");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, "").unwrap();
        assert_eq!(installed_in(&config, &dirs, Some(npm)), [Provider::Claude]);
    }

    #[test]
    fn environment_filters_reserved_names_and_preserves_unrelated() {
        for k in [
            "zEpHiUm_X",
            "ZEPHIUM_GRANT",
            "tauri_TEST",
            "CLAUDECODE",
            "PATH",
        ] {
            assert!(!allowed_env(OsStr::new(k)))
        }
        assert!(allowed_env(OsStr::new("EDITOR")));
    }
    #[test]
    fn configured_non_absolute_path_is_refused() {
        let cfg = NativeConfig {
            codex: Some("codex".into()),
            ..Default::default()
        };
        assert!(resolve(&cfg, &Provider::Codex).is_none());
    }
    #[cfg(windows)]
    #[test]
    fn scripts_and_command_processor_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["tool.bat", "tool.CMD", "cmd.exe"] {
            let path = dir.path().join(name);
            std::fs::write(&path, "").unwrap();
            assert!(executable(&path).is_none())
        }
    }
}

#[cfg(all(windows, test))]
#[test]
fn resolves_only_known_npm_shims_to_native_programs() {
    let root = tempfile::tempdir().unwrap();
    let npm = root.path().join("npm");
    let codex = npm.join(format!(
        "node_modules/@openai/codex/vendor/{}-pc-windows-msvc/codex/codex.exe",
        std::env::consts::ARCH
    ));
    let js = npm.join("node_modules/@anthropic-ai/claude-code/cli.js");
    for file in [&codex, &js] {
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, "").unwrap();
    }
    for name in ["codex.cmd", "claude.cmd", "unknown.cmd", "node.exe"] {
        std::fs::write(npm.join(name), "").unwrap()
    }
    let dirs = [npm.clone()];
    assert_eq!(
        shim("codex", &dirs, &npm).unwrap().0,
        codex.canonicalize().unwrap()
    );
    let (node, args) = shim("claude", &dirs, &npm).unwrap();
    assert_eq!(node, npm.join("node.exe").canonicalize().unwrap());
    assert_eq!(args, [js.into_os_string()]);
    assert!(shim("unknown", &dirs, &npm).is_none());
}
