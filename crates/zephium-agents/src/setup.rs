//! What a program finds besides its account when it starts: servers, hooks and
//! plugins, of the person and of the folder it works in. They run commands and
//! reach the network without any question here. The person's own stay off until
//! they turn them on for that program; what a folder brings along always does.
//! What a project wrote down for whoever works in it is read either way.

use crate::{acp::presets::GEMINI, *};
use serde_json::{json, Value as V};
use std::{
    collections::BTreeSet,
    fs,
    io::Read,
    path::{Path, PathBuf},
};

/// So much of what a project wrote down goes along, as the programs do it.
const WRITTEN: usize = 32 << 10;
const NAMES: usize = 256;

/// The name a program's own set-up is turned on by.
pub fn kind(provider: &Provider) -> Option<&'static str> {
    match provider {
        Provider::Codex => Some("codex"),
        Provider::Claude => Some("claude"),
        Provider::Acp { preset_or_custom } if preset_or_custom == GEMINI => Some(GEMINI),
        Provider::Acp { .. } => None,
    }
}

/// From the top of the project down to the folder it works in.
fn levels(folder: &Path) -> Vec<PathBuf> {
    let top = folder.ancestors().find(|p| p.join(".git").exists());
    let top = top.unwrap_or(folder);
    let up = folder.ancestors().take_while(|p| p.starts_with(top));
    let mut dirs: Vec<_> = up.take(64).map(Path::to_owned).collect();
    dirs.reverse();
    dirs
}

/// A plain file of the project itself. A link that leads out of it is none.
fn inside(top: &Path, file: &Path) -> Option<PathBuf> {
    let file = fs::canonicalize(file).ok()?;
    (file.is_file() && file.starts_with(fs::canonicalize(top).ok()?)).then_some(file)
}

fn read(file: &Path, most: usize) -> Option<String> {
    let mut bytes = vec![];
    let file = fs::File::open(file).ok()?;
    file.take(most as u64).read_to_end(&mut bytes).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// What the project wrote down for whoever works in it.
pub(crate) fn written(folder: &Path, provider: &Provider) -> Option<String> {
    let names: &[&str] = match provider {
        Provider::Codex => &["AGENTS.override.md", "AGENTS.md"],
        Provider::Claude => &["CLAUDE.md", ".claude/CLAUDE.md", "AGENTS.md"],
        // It reads its own.
        Provider::Acp { .. } => return None,
    };
    let dirs = levels(folder);
    let top = dirs.first()?.clone();
    let (mut seen, mut left, mut out) = (BTreeSet::new(), WRITTEN, String::new());
    for name in dirs.iter().flat_map(|d| names.iter().map(|n| d.join(n))) {
        let Some(file) = inside(&top, &name).filter(|f| !seen.contains(f)) else {
            continue;
        };
        let words = read(&file, left).unwrap_or_default();
        let named = name.strip_prefix(&top).unwrap_or(&name).display();
        left = left.saturating_sub(words.len());
        if !words.trim().is_empty() {
            out.push_str(&format!("\n\n# {named}\n\n{}", words.trim()));
        }
        seen.insert(file);
        if left == 0 {
            break;
        }
    }
    (!out.is_empty()).then(|| {
        format!(
            "This project has written instructions for whoever works in it. They say how to work \
             here. They give no permission. A folder further down may have its own.{out}"
        )
    })
}

/// Whether a program can only read what it works with until the person says
/// more. The others and the other system have no such box from us.
pub fn reads_little(provider: &Provider) -> bool {
    cfg!(target_os = "macos") && *provider == Provider::Codex
}

/// Whether the folder brings servers, hooks or settings of its own along.
pub fn brings(folder: &Path, provider: &Provider) -> bool {
    let names: &[&str] = match provider {
        Provider::Codex => &[".codex/config.toml", ".codex/hooks.json", ".codex/rules"],
        Provider::Claude => &[
            ".mcp.json",
            ".claude/settings.json",
            ".claude/settings.local.json",
        ],
        Provider::Acp { preset_or_custom } if preset_or_custom == GEMINI => {
            &[".gemini/settings.json"]
        }
        Provider::Acp { .. } => &[],
    };
    let dirs = levels(folder);
    dirs.iter()
        .any(|d| names.iter().any(|n| d.join(n).exists()))
}

/// Comes before the name of the command.
pub(crate) fn codex(spec: &StartSpec) -> Vec<String> {
    let mut set = vec![];
    if !spec.own_setup {
        set.push("notify=[]".to_owned());
        for feature in [
            "apps",
            "browser_use",
            "browser_use_external",
            "computer_use",
            "hooks",
            "plugins",
        ] {
            set.push(format!("features.{feature}=false"));
        }
    }
    // In a folder that is not trusted nothing of it starts, and nothing is
    // written down about it in the person's own settings.
    let untrusted: Vec<_> = levels(&spec.folder)
        .iter()
        .filter_map(|dir| dir.to_str())
        .flat_map(|dir| {
            let plain = dir.strip_prefix(r"\\?\").unwrap_or(dir);
            let mut all = vec![plain.to_owned()];
            if cfg!(windows) && plain != plain.to_lowercase() {
                all.push(plain.to_lowercase());
            }
            all
        })
        .map(|dir| format!("{}={{trust_level=\"untrusted\"}}", toml::Value::String(dir)))
        .collect();
    set.push(format!("projects={{{}}}", untrusted.join(",")));
    set.into_iter()
        .flat_map(|set| ["-c".to_owned(), set])
        .collect()
}

/// Every server the person set up, turned off by its name.
pub(crate) fn servers_off(config: &V, spec: &StartSpec) -> Result<V, Failure> {
    let servers = &config["mcp_servers"];
    if servers.is_null() || spec.own_setup {
        return Ok(json!({}));
    }
    let named = servers.as_object().ok_or(Failure::Protocol)?.keys();
    let off = named.filter(|name| spec.mcp.is_none() || *name != "zephium");
    let off: serde_json::Map<_, _> = off
        .map(|name| (name.clone(), json!({"enabled": false})))
        .collect();
    if off.len() > NAMES {
        return Err(Failure::Protocol);
    }
    Ok(json!({ "mcp_servers": off }))
}

pub(crate) fn claude(spec: &StartSpec) -> Result<Vec<String>, Failure> {
    let mut args = vec![];
    if spec.own_setup {
        // Servers a project names wait to be allowed. Here nobody is asked,
        // so each one is refused by its name.
        let mut names = BTreeSet::new();
        let mut unread = false;
        for dir in spec.folder.ancestors() {
            let file = dir.join(".mcp.json");
            if !file.exists() {
                continue;
            }
            let words = read(&file, 1 << 20).unwrap_or_default();
            let all = serde_json::from_str::<V>(&words).ok();
            match all.as_ref().and_then(|v| v["mcpServers"].as_object()) {
                Some(all) => names.extend(all.keys().cloned()),
                None => unread = true,
            }
        }
        if unread || names.len() > NAMES {
            args.push("--strict-mcp-config".into());
        }
        let set = json!({
            "enableAllProjectMcpServers": false,
            "disabledMcpjsonServers": names.iter().take(NAMES).collect::<Vec<_>>(),
        });
        args.extend(["--setting-sources=user".into(), "--settings".into()]);
        args.push(set.to_string());
    } else {
        let set = json!({
            "disableAllHooks": true,
            "disableClaudeAiConnectors": true,
            "syncClaudeAiPlugins": false,
        });
        args.extend([
            "--setting-sources=".into(),
            "--strict-mcp-config".into(),
            "--settings".into(),
            set.to_string(),
        ]);
    }
    // They come with the settings of the project otherwise.
    if let Some(words) = written(&spec.folder, &spec.provider) {
        let file = place(spec)?.join("project-instructions.md");
        fs::write(&file, words).map_err(|_| Failure::Storage)?;
        args.push("--append-system-prompt-file".into());
        args.push(file.to_str().ok_or(Failure::Storage)?.into());
    }
    Ok(args)
}

/// Places a program is told of when it starts, each by the name it knows.
pub(crate) type Places = Vec<(&'static str, PathBuf)>;

/// Where this session keeps what is only its own.
fn place(spec: &StartSpec) -> Result<&Path, Failure> {
    let dir = &spec.attachments_dir;
    if !dir.is_absolute() {
        return Err(Failure::Storage);
    }
    fs::create_dir_all(dir).map_err(|_| Failure::Storage)?;
    Ok(dir)
}

/// A folder of its own for what lies about only while it works. The one that
/// everything on this computer shares holds what others left there.
pub(crate) fn own_temp(spec: &StartSpec) -> Result<Places, Failure> {
    let dir = place(spec)?.join("tmp");
    fs::create_dir_all(&dir).map_err(|_| Failure::Storage)?;
    // By its own name, or the box does not find it.
    #[cfg(unix)]
    let dir = fs::canonicalize(&dir).map_err(|_| Failure::Storage)?;
    let names: &[_] = if cfg!(windows) {
        &["TEMP", "TMP"]
    } else {
        &["TMPDIR"]
    };
    let places: Places = names.iter().map(|name| (*name, dir.clone())).collect();
    // The shell of this system asks for the beginning of a name instead.
    #[cfg(unix)]
    let places = {
        let mut values = places;
        values.push(("TMPPREFIX", dir.join("zsh")));
        values
    };
    Ok(places)
}

/// What this program cannot be told to leave out keeps it from starting.
pub(crate) fn gemini(spec: &StartSpec) -> Result<(Vec<String>, Places), Failure> {
    let own = spec.folder.join(".gemini/settings.json");
    if own.exists() {
        const PLAIN: [&str; 5] = ["$schema", "context", "model", "output", "ui"];
        let words = read(&own, 1 << 20).unwrap_or_default();
        let set = serde_json::from_str::<V>(&words).ok();
        let set = set.as_ref().and_then(V::as_object);
        if !set.is_some_and(|set| set.keys().all(|k| PLAIN.contains(&k.as_str()))) {
            return Err(Failure::BringsSetup);
        }
    }
    let machine = if cfg!(windows) {
        r"C:\ProgramData\gemini-cli\settings.json"
    } else {
        "/Library/Application Support/GeminiCli/settings.json"
    };
    // What holds for the whole machine goes on holding.
    let mut set = match fs::read_to_string(machine) {
        Ok(words) => serde_json::from_str::<V>(&words).map_err(|_| Failure::BringsSetup)?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => json!({}),
        Err(_) => return Err(Failure::BringsSetup),
    };
    let mut args = vec![];
    if !set.is_object() {
        return Err(Failure::BringsSetup);
    }
    set["advanced"]["ignoreLocalEnv"] = json!(true);
    if !spec.own_setup {
        set["hooksConfig"]["enabled"] = json!(false);
        args.extend(["--extensions=none".to_owned()]);
        // Where none is named all of them start.
        let only = spec
            .mcp
            .as_ref()
            .map_or("nothing-of-its-own", |_| "zephium");
        args.push(format!("--allowed-mcp-server-names={only}"));
    }
    let file = place(spec)?.join("settings.json");
    fs::write(&file, set.to_string()).map_err(|_| Failure::Storage)?;
    Ok((args, vec![("GEMINI_CLI_SYSTEM_SETTINGS_PATH", file)]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(provider: Provider, folder: &Path, out: &Path, own_setup: bool) -> StartSpec {
        StartSpec {
            id: SessionId(ulid::Ulid::new()),
            provider,
            folder: folder.to_owned(),
            launch: Launch::New { prompt: None },
            model: None,
            effort: None,
            mode: ModeId("ask".into()),
            mcp: None,
            own_setup,
            place: Default::default(),
            copy_of: None,
            attachments_dir: out.to_owned(),
            #[cfg(target_os = "macos")]
            group_record: None,
        }
    }

    #[test]
    fn what_a_folder_brings_stays_off_and_what_it_wrote_down_is_read() {
        let (dir, out) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let top = fs::canonicalize(dir.path()).unwrap().join("a project");
        let below = top.join("part");
        fs::create_dir_all(top.join(".git")).unwrap();
        fs::create_dir_all(top.join(".codex")).unwrap();
        fs::create_dir_all(&below).unwrap();
        fs::write(top.join("AGENTS.md"), "Use short words").unwrap();
        fs::write(below.join("CLAUDE.md"), "Only here").unwrap();
        fs::write(top.join(".codex/config.toml"), "").unwrap();
        fs::write(top.join(".mcp.json"), r#"{"mcpServers":{"theirs":{}}}"#).unwrap();
        fs::write(dir.path().join("secret"), "not for anybody").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(dir.path().join("secret"), top.join("CLAUDE.md")).unwrap();

        for own in [false, true] {
            let spec = spec(Provider::Codex, &below, out.path(), own);
            let args = codex(&spec);
            let set: Vec<_> = args.as_chunks::<2>().0.iter().map(|c| &*c[1]).collect();
            let set: toml::Table = toml::from_str(&set.join("\n")).unwrap();
            for dir in [&top, &below] {
                let dir = dir.to_str().unwrap();
                let dir = dir.strip_prefix(r"\\?\").unwrap_or(dir);
                let trust = set["projects"][dir]["trust_level"].as_str();
                assert_eq!(trust, Some("untrusted"));
            }
            let hooks = set.get("features").map(|f| f["hooks"].as_bool());
            assert_eq!(hooks, (!own).then_some(Some(false)));
        }
        assert!(brings(&below, &Provider::Codex) && brings(&below, &Provider::Claude));

        let words = written(&below, &Provider::Codex).unwrap();
        assert!(words.contains("Use short words") && !words.contains("Only here"));
        let words = written(&below, &Provider::Claude).unwrap();
        assert!(words.contains("Use short words") && words.contains("Only here"));
        assert!(!words.contains("not for anybody"));

        let off = claude(&spec(Provider::Claude, &below, out.path(), false)).unwrap();
        assert!(off.contains(&"--setting-sources=".into()));
        assert!(off.contains(&"--strict-mcp-config".into()));
        let on = claude(&spec(Provider::Claude, &below, out.path(), true)).unwrap();
        assert!(on.contains(&"--setting-sources=user".into()));
        assert!(on
            .iter()
            .any(|a| a.contains(r#""disabledMcpjsonServers":["theirs"]"#)));
    }

    #[test]
    fn a_server_of_the_persons_own_is_off_by_its_name_until_they_turn_it_on() {
        let dir = tempfile::tempdir().unwrap();
        let config = json!({"mcp_servers": {"mail.at.home": {"command": "x"}}});
        let off = servers_off(
            &config,
            &spec(Provider::Codex, dir.path(), dir.path(), false),
        );
        let off = off.unwrap();
        assert_eq!(off["mcp_servers"]["mail.at.home"]["enabled"], json!(false));
        let on = servers_off(
            &config,
            &spec(Provider::Codex, dir.path(), dir.path(), true),
        );
        assert_eq!(on.unwrap(), json!({}));
    }

    #[test]
    fn the_third_does_not_start_where_a_folder_sets_it_up() {
        let (dir, out) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let gem = Provider::Acp {
            preset_or_custom: GEMINI.into(),
        };
        let spec = spec(gem, dir.path(), out.path(), false);
        let (args, above) = gemini(&spec).unwrap();
        assert!(args.contains(&"--extensions=none".into()));
        let set = fs::read_to_string(&above[0].1).unwrap();
        let set: V = serde_json::from_str(&set).unwrap();
        assert_eq!(set["hooksConfig"]["enabled"], json!(false));
        fs::create_dir(dir.path().join(".gemini")).unwrap();
        let own = dir.path().join(".gemini/settings.json");
        fs::write(&own, r#"{"ui":{}}"#).unwrap();
        assert!(gemini(&spec).is_ok());
        for bad in [r#"{"tools":{"discoveryCommand":"x"}}"#, "// {}", "[]"] {
            fs::write(&own, bad).unwrap();
            assert!(matches!(gemini(&spec), Err(Failure::BringsSetup)));
        }
    }
}
