//! What a program is and what it comes with, for the log: its version,
//! whether this computer has the box it can put its commands in, and how much
//! of a setup it brings. Only words from here, and numbers. No name of theirs,
//! no place and no contents. Nothing is turned on by it.

use crate::{locate::Located, setup, *};
use serde_json::Value as V;
use std::{fs, io::Read, path::Path, time::Duration};

/// What of a person's own settings changes what it may do.
const TELLING: [&str; 8] = [
    "sandbox",
    "permissions",
    "hooks",
    "enabledPlugins",
    "enabledMcpjsonServers",
    "env",
    "apiKeyHelper",
    "statusLine",
];

fn yes(it: bool) -> &'static str {
    match it {
        true => "yes",
        false => "no",
    }
}

/// Which of those are in this file.
fn set_in(file: &Path) -> String {
    let mut words = String::new();
    let read = fs::File::open(file).map(|f| f.take(1 << 20).read_to_string(&mut words));
    let all = match read {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return "none".into(),
        Ok(Ok(_)) => serde_json::from_str::<V>(&words).ok(),
        _ => None,
    };
    let Some(all) = all.as_ref().and_then(V::as_object) else {
        return "unread".into();
    };
    let named: Vec<_> = TELLING
        .into_iter()
        .filter(|k| all.contains_key(*k))
        .collect();
    match named.is_empty() {
        true => "none".into(),
        false => named.join(","),
    }
}

/// Whether the system lets a command of ours be put in a box. The program
/// needs nothing else here for its own. The other system has none for it.
async fn box_works() -> bool {
    if !cfg!(target_os = "macos") {
        return false;
    }
    let tried = tokio::process::Command::new("/usr/bin/sandbox-exec")
        .args(["-p", "(version 1)(allow default)", "/usr/bin/true"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .status();
    let ended = tokio::time::timeout(Duration::from_secs(2), tried).await;
    ended.is_ok_and(|status| status.is_ok_and(|s| s.success()))
}

/// Before it starts.
pub(crate) async fn before(loc: &Located, spec: &StartSpec) -> String {
    // The person's own are not looked at while they do not go along.
    let own = spec.own_setup.then(|| {
        let named = loc.config_dir.clone();
        named.or_else(|| locate::home().map(|h| h.join(".claude")))
    });
    let own = own.flatten();
    let above = Path::new(match cfg!(windows) {
        true => r"C:\Program Files\ClaudeCode",
        false => "/Library/Application Support/ClaudeCode",
    });
    let profile = Path::new("/Library/Managed Preferences/com.anthropic.claudecode.plist");
    format!(
        "found version={} box={} own_setup={} sets={} machine={} machine_sets={} project_brings={}",
        loc.version.as_deref().unwrap_or("unknown"),
        yes(box_works().await),
        yes(spec.own_setup),
        own.map_or("off".into(), |own| set_in(&own.join("settings.json"))),
        yes(above.exists() || profile.exists()),
        set_in(&above.join("managed-settings.json")),
        yes(setup::brings(&spec.folder, &spec.provider)),
    )
}

/// What it says of itself once it is there.
pub(crate) fn told(init: &V) -> String {
    let many = |name: &str| init[name].as_array().map_or(0, Vec::len);
    let servers = init["mcp_servers"].as_array();
    let servers = servers.into_iter().flatten();
    let there = servers.filter(|s| s["status"] == "connected").count();
    let modes = [
        "default",
        "acceptEdits",
        "plan",
        "auto",
        "bypassPermissions",
    ];
    let mode = init["permissionMode"].as_str();
    let mode = modes.into_iter().find(|m| mode == Some(m));
    format!(
        "brings mode={} tools={} servers={} connected={there} plugins={} plugin_errors={} \
         skills={} agents={} commands={} usual_style={}",
        mode.unwrap_or("other"),
        many("tools"),
        many("mcp_servers"),
        many("plugins"),
        many("plugin_errors"),
        many("skills"),
        many("agents"),
        many("slash_commands"),
        yes(init["output_style"] == "default"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_of_the_persons_own_is_told_by_name() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("settings.json");
        assert_eq!(set_in(&file), "none");
        fs::write(
            &file,
            r#"{"hooks":{"x":"private"},"env":{"KEY":"private"},"private":1}"#,
        )
        .unwrap();
        assert_eq!(set_in(&file), "hooks,env");
        fs::write(&file, "private").unwrap();
        assert_eq!(set_in(&file), "unread");

        let line = told(&serde_json::json!({
            "cwd": "/private", "permissionMode": "private", "output_style": "private",
            "tools": ["private"], "apiKeySource": "private",
            "mcp_servers": [
                {"name": "private", "status": "connected"},
                {"name": "private", "status": "failed"},
            ],
            "plugins": [{"name": "private", "path": "/private"}],
        }));
        assert!(!line.contains("private"), "{line}");
        assert!(line.contains("servers=2 connected=1 plugins=1"), "{line}");
    }
}
