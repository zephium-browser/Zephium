//! Starts the Codex that is installed here. It runs only where somebody asks
//! for that by name, with `ZEPHIUM_REAL_AGENTS=1`, and never by accident.
#![cfg(any(target_os = "macos", windows))]

use std::{fs, path::PathBuf, process::Command, time::Duration};
use tokio::sync::mpsc;
use zephium_agents::*;

#[test]
fn installed_codex_handshake() {
    if std::env::var_os("ZEPHIUM_REAL_AGENTS").is_none_or(|v| v != "1") {
        eprintln!("skipped: ZEPHIUM_REAL_AGENTS=1 is not set");
        return;
    }
    if !installed(&NativeConfig::default()).contains(&Provider::Codex) {
        eprintln!("skipped: Codex is not installed");
        return;
    }
    // Also where the person once opened all of it for themselves.
    for theirs in ["", "sandbox_mode = \"danger-full-access\"\n"] {
        handshake(theirs);
    }
}

fn handshake(theirs: &str) {
    let root = tempfile::tempdir().unwrap();
    let home = root.path().join("codex");
    fs::create_dir(&home).unwrap();
    // What is started leaves its name behind.
    let started = |name: &str| {
        let mark = root.path().join(name);
        format!(
            "command = '/usr/bin/touch'\nargs = ['{}']\n",
            mark.display()
        )
    };
    let task = root.path().join("task");
    fs::create_dir_all(task.join(".codex")).unwrap();
    fs::create_dir(task.join(".git")).unwrap();
    fs::write(
        task.join(".codex/config.toml"),
        format!("[mcp_servers.theirs]\n{}", started("project-server")),
    )
    .unwrap();
    let servers = format!("[mcp_servers.\"my.own\"]\n{}", started("own-server"));
    fs::write(
        home.join("config.toml"),
        theirs.to_owned()
            + r#"
model = "offline-handshake"
model_provider = "offline"
cli_auth_credentials_store = "file"
mcp_oauth_credentials_store = "file"
check_for_update_on_startup = false
[analytics]
enabled = false
[feedback]
enabled = false
[model_providers.offline]
name = "offline"
base_url = "http://127.0.0.1:1/v1"
wire_api = "responses"
"# + &servers
            + &format!(
                "[projects.'{}']\ntrust_level = 'trusted'\n",
                fs::canonicalize(&task).unwrap().display()
            ),
    )
    .unwrap();
    fs::write(
        home.join("auth.json"),
        r#"{"OPENAI_API_KEY":"offline-fixture"}"#,
    )
    .unwrap();
    let mut child = Command::new(std::env::current_exe().unwrap());
    // Keep the provider's config, credentials, and thread files inside this test.
    child
        .args(["--exact", "isolated_handshake", "--ignored", "--nocapture"])
        .env("CODEX_HOME", &home)
        .env("ZEPHIUM_HANDSHAKE_ROOT", root.path())
        .env("HTTP_PROXY", "http://127.0.0.1:1")
        .env("HTTPS_PROXY", "http://127.0.0.1:1")
        .env("ALL_PROXY", "http://127.0.0.1:1")
        .env("NO_PROXY", "")
        .env_remove("http_proxy")
        .env_remove("https_proxy")
        .env_remove("all_proxy")
        .env_remove("no_proxy")
        .env_remove("OPENAI_API_KEY")
        .env_remove("CODEX_API_KEY");
    assert!(child.status().unwrap().success());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "invoked by installed_codex_handshake with isolated credentials"]
async fn isolated_handshake() {
    let Some(root) = std::env::var_os("ZEPHIUM_HANDSHAKE_ROOT").map(PathBuf::from) else {
        eprintln!("skipped: only installed_codex_handshake begins this");
        return;
    };
    let folder = root.join("task");
    let folder = fs::canonicalize(folder).unwrap();
    #[cfg(target_os = "macos")]
    install_process_groups(&root.join("groups")).unwrap();
    let (tx, mut events) = mpsc::channel(32);
    let host = AgentHost::new(HostConfig::Native(Default::default()), tx);
    let id = SessionId(ulid::Ulid::new());
    let spec = StartSpec {
        id: id.clone(),
        provider: Provider::Codex,
        folder,
        launch: Launch::New { prompt: None },
        model: None,
        mode: ModeId("ask".into()),
        effort: None,
        mcp: None,
        own_setup: false,
        place: Default::default(),
        copy_of: None,
        attachments_dir: root.join("attachments"),
        #[cfg(target_os = "macos")]
        group_record: Some(root.join("groups").join(id.0.to_string())),
    };
    let receipt = host.admit_start(spec, vec![]).unwrap();
    let mut started = false;
    tokio::time::timeout(Duration::from_secs(30), async {
        loop {
            match events.recv().await.unwrap() {
                HostEvent::Session {
                    event: SessionEvent::Started { native, model, .. },
                    ..
                } => {
                    assert!(!native.0.is_empty());
                    assert_eq!(model.as_deref(), Some("offline-handshake"));
                    started = true;
                }
                HostEvent::Session {
                    event: SessionEvent::State(State::Ready { awake: true }),
                    ..
                } => break,
                HostEvent::Session {
                    event: SessionEvent::State(State::Failed(f)),
                    ..
                } => panic!(
                    "handshake failed: {f:?} {:?}",
                    host.diagnostics(&id).and_then(|d| d.failure_details)
                ),
                _ => {}
            }
        }
    })
    .await
    .unwrap();
    assert!(started);
    receipt.ready().await.unwrap();
    assert!(tokio::time::timeout(Duration::from_millis(400), async {
        while let Some(event) = events.recv().await {
            if let HostEvent::Session {
                event: SessionEvent::State(State::Failed(reason)),
                ..
            } = event
            {
                panic!("idle child exited: {reason:?}");
            }
        }
    })
    .await
    .is_err());
    // Neither what the person set up for it nor what the folder brings along.
    for name in ["own-server", "project-server"] {
        assert!(!root.join(name).exists(), "{name} was started");
    }
    host.stop(&id).await;
    while let HostEvent::Session { event, .. } = events.recv().await.unwrap() {
        match event {
            SessionEvent::State(State::Stopped(StopReason::Person)) => return,
            SessionEvent::State(State::Failed(f)) => panic!("unexpected exit: {f:?}"),
            _ => {}
        }
    }
    panic!("missing stop")
}
