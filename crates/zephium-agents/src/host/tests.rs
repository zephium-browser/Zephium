use super::*;
use ulid::Ulid;

#[tokio::test]
async fn a_lost_start_receipt_cannot_claim_a_terminal_event() {
    let (sender, reply) = tokio::sync::oneshot::channel();
    drop(sender);
    assert_eq!(
        StartReceipt(Some(reply)).ready().await,
        Err(StartRefusal::Unavailable)
    );
}

fn spec(n: u128) -> StartSpec {
    StartSpec {
        id: SessionId(Ulid::from(n)),
        provider: ProviderSel::Codex,
        folder: PathBuf::new(),
        launch: Launch::New { prompt: None },
        model: None,
        effort: None,
        mode: ModeId("ask".into()),
        mcp: None,
        own_setup: false,
        #[cfg(target_os = "macos")]
        group_record: None,
        place: Default::default(),
        copy_of: None,
        attachments_dir: PathBuf::new(),
    }
}

fn text(value: &str) -> TurnInput {
    TurnInput {
        text: value.into(),
        ..Default::default()
    }
}

#[tokio::test]
async fn turns_page_in_order_and_only_focus_receives_deltas() {
    let (tx, mut rx) = mpsc::channel(512);
    let host = AgentHost::new(HostConfig::Fake, tx);
    let first = spec(1).id;
    let second = spec(2).id;
    host.start(spec(1)).await.unwrap();
    host.start(spec(2)).await.unwrap();
    host.clone().focus(Some(&first));
    assert_eq!(
        host.send(&first, text("hello")),
        Ok(SendDisposition::Started)
    );
    host.send(&second, text("other")).unwrap();
    let page = host.items(&first, None, 1);
    assert!(matches!(&page[0].body, ItemBody::Agent { .. }));
    let previous = host.items(&first, Some(page[0].seq), 100);
    assert!(
        matches!(&previous[..], [Item { body: ItemBody::User { text, .. }, .. }] if text == "hello")
    );
    let mut deltas = Vec::new();
    let mut ends = Vec::new();
    while ends.len() != 2 {
        match rx.recv().await.unwrap() {
            HostEvent::Session {
                id,
                event: SessionEvent::Delta { .. },
            } => deltas.push(id),
            HostEvent::Session {
                id,
                event:
                    SessionEvent::TurnEnded {
                        outcome: TurnOutcome::Completed,
                        ..
                    },
            } => ends.push(id),
            _ => {}
        }
    }
    assert_eq!(deltas.as_slice(), std::slice::from_ref(&first));
    assert_eq!(ends, [first.clone(), second]);
    host.stop(&first).await;
    assert_eq!(
        host.send(&first, text("late")),
        Err(SessionRefusal::NotFound)
    );
    host.shutdown(Duration::from_secs(1)).await;
    let mut stops = Vec::new();
    while let Some(event) = rx.recv().await {
        if let HostEvent::Session {
            event: SessionEvent::State(State::Stopped(reason)),
            ..
        } = event
        {
            stops.push(reason);
        }
    }
    assert_eq!(stops, [StopReason::Person, StopReason::AppClosed]);
    assert_eq!(host.start(spec(3)).await, Err(StartRefusal::Unavailable));
}

#[tokio::test]
async fn admission_refuses_duplicate_sixth_and_unsupported_starts() {
    let (tx, _rx) = mpsc::channel(512);
    assert_eq!(
        AgentHost::new(HostConfig::default(), tx.clone())
            .start(spec(1))
            .await,
        Err(StartRefusal::Unavailable)
    );
    let host = AgentHost::new(HostConfig::Fake, tx);
    assert_eq!(host.providers(false).await.len(), 2);
    for n in 1..=5 {
        host.start(spec(n)).await.unwrap();
    }
    assert_eq!(host.start(spec(1)).await, Err(StartRefusal::AlreadyStarted));
    assert_eq!(host.start(spec(6)).await, Err(StartRefusal::Full));
    host.stop(&spec(1).id).await;
    let mut unsupported = spec(6);
    unsupported.launch = Launch::Fork(NativeId("source".into()));
    assert_eq!(
        host.start(unsupported).await,
        Err(StartRefusal::Unavailable)
    );
    host.start(spec(6)).await.unwrap();
}

#[tokio::test]
async fn full_event_queue_refuses_before_mutating_and_shutdown_releases_it() {
    let (tx, mut rx) = mpsc::channel(1);
    let host = AgentHost::new(HostConfig::Fake, tx);
    let id = spec(1).id;
    host.start(spec(1)).await.unwrap();
    assert_eq!(
        host.send(&id, text(&"x".repeat(TEXT_LIMIT + 1))),
        Err(SessionRefusal::Invalid)
    );
    assert!(host.items(&id, None, 100).is_empty());
    while host.send(&id, text("hello")).is_ok() {}
    let before = host.items(&id, None, 100);
    assert_eq!(host.send(&id, text("lost?")), Err(SessionRefusal::Busy));
    assert_eq!(before, host.items(&id, None, 100));
    host.shutdown(Duration::ZERO).await;
    while rx.recv().await.is_some() {}
    assert!(host.items(&id, None, 100).is_empty());
}

#[test]
fn fake_history_evicts_at_the_item_and_byte_limits() {
    let mut session = Session::default();
    for _ in 0..=ITEM_LIMIT / 2 {
        session.turn(text("x"), false, &mut Vec::new());
    }
    assert_eq!(session.items.len(), ITEM_LIMIT);
    assert_eq!(session.items[0].0.seq, 3);
    let mut largest = 0;
    let full = "x".repeat(TEXT_LIMIT);
    for _ in 0..100 {
        session.turn(text(&full), false, &mut Vec::new());
        largest = largest.max(session.retained_bytes());
    }
    eprintln!("Peak retained fixture history: {largest} bytes");
    assert!(largest <= HISTORY_BYTES);
    assert!(session.items.len() < ITEM_LIMIT);
}

#[test]
fn codex_endpoint_arguments_are_toml_values_and_prompt_stays_off_argv() {
    let mut spec = spec(1);
    spec.launch = Launch::New {
        prompt: Some(text("person prompt")),
    };
    spec.mcp = Some(zephium_control::grants::ScopedMcpEndpoint {
        work: false,
        grant: zephium_control::grants::GrantId("g".into()),
        program: "/test/a b".into(),
        args: vec!["quote\"slash\\".into()],
        env: vec![("ZEPHIUM_GRANT".into(), "grant with space".into())],
    });
    let args = crate::codex::args(&spec).unwrap();
    assert_eq!(args.last().unwrap(), "app-server");
    assert!(!args.iter().any(|a| a.contains("person prompt")));
    let parsed: toml::Table = toml::from_str(
        &args[..args.len() - 1]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|p| p[1].as_str())
            .collect::<Vec<_>>()
            .join("\n"),
    )
    .unwrap();
    let allowed = &parsed["mcp_servers"]["zephium"]["tools"];
    assert_eq!(allowed["look"]["approval_mode"].as_str(), Some("approve"));
    assert!(allowed.get("put").is_none());
    assert_eq!(
        parsed["mcp_servers"]["zephium"]["args"][0].as_str(),
        Some("quote\"slash\\")
    );
    assert_eq!(
        parsed["mcp_servers"]["zephium"]["env"]["ZEPHIUM_GRANT"].as_str(),
        Some("grant with space")
    );
}

fn endpoint() -> zephium_control::grants::ScopedMcpEndpoint {
    zephium_control::grants::ScopedMcpEndpoint {
        work: false,
        grant: zephium_control::grants::GrantId("g".into()),
        program: "/Applications/Zephium.app/Contents/MacOS/zephium-cli".into(),
        args: vec!["mcp".into(), "--grant".into(), "/grants/g.json".into()],
        env: vec![("ZEPHIUM_GRANT".into(), "/grants/g.json".into())],
    }
}

#[test]
fn claude_and_acp_receive_the_scoped_cli_as_their_zephium_server() {
    let mut spec = spec(2);
    spec.provider = ProviderSel::Claude;
    spec.mcp = Some(endpoint());
    let args = crate::claude::args(&spec, &NativeId("native".into()), false).unwrap();
    let config = |args: &[String]| -> serde_json::Value {
        let at = args.iter().position(|a| a == "--mcp-config").unwrap();
        serde_json::from_str(&args[at + 1]).unwrap()
    };
    assert_eq!(
        config(&args)["mcpServers"]["zephium"],
        serde_json::json!({
            "type": "stdio",
            "command": "/Applications/Zephium.app/Contents/MacOS/zephium-cli",
            "args": ["mcp", "--grant", "/grants/g.json"],
            "env": {"ZEPHIUM_GRANT": "/grants/g.json"},
        })
    );
    let allowed = &args[args.iter().position(|v| v == "--allowedTools").unwrap() + 1];
    assert!(allowed.split(',').any(|s| s == "mcp__zephium__look"));
    assert!(!allowed.contains("put") && !allowed.contains('*'));
    let fallback = crate::claude::args(&spec, &NativeId("native".into()), true).unwrap();
    assert!(fallback
        .windows(2)
        .any(|p| p[0] == "--permission-prompt-tool" && p[1] == "mcp__zephium__permission"));
    assert_eq!(
        crate::acp::servers(&spec),
        vec![serde_json::json!({
            "name": "zephium",
            "command": "/Applications/Zephium.app/Contents/MacOS/zephium-cli",
            "args": ["mcp", "--grant", "/grants/g.json"],
            "env": [{"name": "ZEPHIUM_GRANT", "value": "/grants/g.json"}],
        })]
    );
    spec.mcp = None;
    let args = crate::claude::args(&spec, &NativeId("native".into()), false).unwrap();
    assert_eq!(config(&args)["mcpServers"], serde_json::json!({}));
    assert!(crate::acp::servers(&spec).is_empty());
}
