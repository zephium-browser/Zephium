//! Starts every coding agent that is installed here, on the person's own plan.
//! It runs only where somebody asks for that by name, with
//! `ZEPHIUM_REAL_AGENTS=1`, and never by accident.
#![cfg(any(target_os = "macos", windows))]

use std::time::Duration;
use tokio::sync::mpsc;
use zephium_agents::*;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "uses the person's installed agents and plan"]
async fn one_short_turn_each() {
    if std::env::var_os("ZEPHIUM_REAL_AGENTS").is_none_or(|v| v != "1") {
        eprintln!("skipped: ZEPHIUM_REAL_AGENTS=1 is not set");
        return;
    }
    let root = tempfile::tempdir().unwrap();
    #[cfg(target_os = "macos")]
    install_process_groups(&root.path().join("groups")).unwrap();
    let config = NativeConfig::default();
    let agents = installed(&config);
    assert!(!agents.is_empty(), "No installed agents found");
    let (tx, mut rx) = mpsc::channel(bounds::EVENTS);
    let host = AgentHost::new(HostConfig::Native(config), tx);
    let mut failed = false;
    for provider in agents {
        let id = SessionId(ulid::Ulid::new());
        let folder = root.path().join(id.0.to_string());
        std::fs::create_dir(&folder).unwrap();
        let mode = if matches!(provider, Provider::Acp { .. }) {
            "default"
        } else {
            "ask"
        };
        let spec = StartSpec {
            id: id.clone(),
            provider: provider.clone(),
            folder,
            mode: ModeId(mode.into()),
            launch: Launch::New {
                prompt: Some(TurnInput {
                    text: "Reply with only OK. Do not use any tools or change files.".into(),
                    ..Default::default()
                }),
            },
            model: None,
            effort: None,
            mcp: None,
            own_setup: false,
            place: Default::default(),
            copy_of: None,
            attachments_dir: root.path().join("attachments"),
            #[cfg(target_os = "macos")]
            group_record: Some(root.path().join("groups").join(id.0.to_string())),
        };
        let success = tokio::time::timeout(Duration::from_secs(90), async {
            if host.admit_start(spec, vec![]).is_err() {
                return false;
            }
            let mut ok = false;
            while let Some(event) = rx.recv().await {
                let HostEvent::Session { id: source, event } = event else {
                    continue;
                };
                if source != id {
                    continue;
                }
                match event {
                    SessionEvent::Item(Item {
                        status: ItemStatus::Done,
                        body: ItemBody::Agent { markdown },
                        ..
                    }) => ok = markdown.trim() == "OK",
                    SessionEvent::TurnEnded { outcome, .. } => {
                        return ok && outcome == TurnOutcome::Completed
                    }
                    SessionEvent::RequestOpened(_)
                    | SessionEvent::State(State::Failed(_) | State::Stopped(_)) => return false,
                    _ => {}
                }
            }
            false
        })
        .await
        .unwrap_or(false);
        host.stop(&id).await;
        eprintln!("{provider:?} {}", if success { "passed" } else { "failed" });
        failed |= !success;
    }
    host.shutdown(Duration::from_secs(5)).await;
    #[cfg(target_os = "macos")]
    shutdown_helpers();
    assert!(
        !failed,
        "An installed agent did not complete the short turn"
    );
}
