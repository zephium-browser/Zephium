#![cfg(all(feature = "fixture", any(target_os = "macos", windows)))]
use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::sync::mpsc;
use zephium_agents::*;
use zephium_control::grants::{GrantId, ScopedMcpEndpoint};

const CODEX: &str = include_str!("../fixtures/codex/scripted-turn.jsonl");
const CLAUDE: &str = include_str!("../fixtures/claude/scripted-turn.jsonl");
const ACP: &str = include_str!("../fixtures/acp/scripted-turn.jsonl");
struct Fixture {
    dir: tempfile::TempDir,
    id: SessionId,
    host: AgentHost,
    events: mpsc::Receiver<HostEvent>,
    program: PathBuf,
    provider: Provider,
}
impl Fixture {
    fn new(p: Provider, script: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let name = match p {
            Provider::Codex => "codex",
            Provider::Claude => "claude",
            _ => "acp",
        };
        let program = dir
            .path()
            .join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
        let orig = Path::new(env!("CARGO_BIN_EXE_fake_agent"));
        fs::copy(orig, &program).unwrap();
        fs::write(program.with_extension("jsonl"), script).unwrap();
        let settings = NativeConfig {
            codex: Some(program.clone()),
            claude: Some(program.clone()),
            #[cfg(all(feature = "record", debug_assertions))]
            record_session: None,
            acp: vec![AcpProgram {
                name: "fixture".into(),
                program: program.clone(),
                args: vec![],
            }],
        };
        let (tx, events) = mpsc::channel(16);
        let host = AgentHost::new(HostConfig::Native(settings), tx);
        Self {
            dir,
            id: SessionId(ulid::Ulid::new()),
            host,
            events,
            program,
            provider: p,
        }
    }
    fn spec(&self) -> StartSpec {
        StartSpec {
            id: self.id.clone(),
            provider: self.provider.clone(),
            folder: self.dir.path().canonicalize().unwrap(),
            launch: Launch::New { prompt: None },
            model: None,
            effort: None,
            mode: ModeId(
                if matches!(self.provider, Provider::Acp { .. }) {
                    "default"
                } else {
                    "ask"
                }
                .into(),
            ),
            mcp: Some(ScopedMcpEndpoint {
                work: false,
                grant: GrantId("fixture".into()),
                env: vec![("ZEPHIUM_GRANT".into(), "fixture".into())],
                program: self.program.clone(),
                args: vec![],
            }),
            own_setup: false,
            #[cfg(target_os = "macos")]
            group_record: None,
            place: Default::default(),
            copy_of: None,
            attachments_dir: self.dir.path().into(),
        }
    }
    async fn start(&self) {
        tokio::time::timeout(Duration::from_secs(10), self.host.start(self.spec()))
            .await
            .unwrap()
            .unwrap()
    }
    fn send(&self) {
        assert_eq!(
            self.host.send(
                &self.id,
                TurnInput {
                    text: "fixture prompt".into(),
                    ..Default::default()
                }
            ),
            Ok(SendDisposition::Started)
        )
    }
    async fn next(&mut self) -> SessionEvent {
        match tokio::time::timeout(Duration::from_secs(10), self.events.recv())
            .await
            .expect("timed out")
            .expect("event stream")
        {
            HostEvent::Session { event, .. } => event,
            _ => panic!("unexpected provider event"),
        }
    }
}
async fn replay(p: Provider, script: &str, choice: &str) {
    let mut f = Fixture::new(p, script);
    f.start().await;
    f.host.focus(Some(&f.id));
    f.send();
    let mut usage = false;
    let mut answered = false;
    loop {
        match f.next().await {
            SessionEvent::RequestOpened(req) => {
                assert_eq!(
                    f.host
                        .answer(&f.id, &req.id, Answer::Option("unoffered".into())),
                    Err(SessionRefusal::Invalid)
                );
                f.host
                    .answer(&f.id, &req.id, Answer::Option(choice.into()))
                    .unwrap()
            }
            SessionEvent::RequestSettled {
                outcome: RequestOutcome::Answered,
                ..
            } => answered = true,
            SessionEvent::Usage { input_tokens, .. } => usage = input_tokens == 3,
            SessionEvent::TurnEnded { outcome, .. } => {
                assert_eq!(outcome, TurnOutcome::Completed);
                break;
            }
            SessionEvent::State(State::Failed(f)) => panic!("failed: {f:?}"),
            _ => {}
        }
    }
    assert!(usage && answered);
    assert!(f.host.items(&f.id, None, 16).iter().any(
        |i| matches!(&i.body,ItemBody::Agent{markdown} if markdown=="hello")
            && i.status == ItemStatus::Done
    ));
    f.host.stop(&f.id).await;
}
#[tokio::test]
async fn codex_turn() {
    replay(Provider::Codex, CODEX, "acceptWithExecpolicyAmendment").await
}
#[tokio::test]
async fn claude_turn() {
    replay(Provider::Claude, CLAUDE, "allowForSession").await
}
#[tokio::test]
async fn acp_turn() {
    replay(
        Provider::Acp {
            preset_or_custom: "fixture".into(),
        },
        ACP,
        "allow-97",
    )
    .await
}
/// The app says a line of its own once the person's words stand in a turn that
/// has begun, with every program.
#[tokio::test]
async fn a_line_of_the_apps_own_joins_the_talk() {
    let acp = Provider::Acp {
        preset_or_custom: "fixture".into(),
    };
    // Codex tells the person's message back once the turn has begun.
    let mut codex: Vec<_> = CODEX.lines().collect();
    let begun = codex
        .iter()
        .position(|l| l.contains("turn/started"))
        .unwrap();
    codex.insert(
        begun + 1,
        r#"{"emit":{"jsonrpc":"2.0","method":"item/completed","params":{"threadId":"native","turnId":"turn","item":{"id":"said","type":"userMessage","content":[{"type":"text","text":"fixture prompt"}]}}}}"#,
    );
    let codex = codex.join("\n");
    for (provider, script) in [
        (Provider::Codex, codex.as_str()),
        (Provider::Claude, CLAUDE),
        (acp, ACP),
    ] {
        let mut f = Fixture::new(provider, script);
        f.start().await;
        f.send();
        let mut begun = None;
        let turn = loop {
            match f.next().await {
                SessionEvent::TurnStarted { turn } => begun = Some(turn),
                SessionEvent::Item(item) if matches!(item.body, ItemBody::User { .. }) => {
                    assert_eq!(begun.as_ref(), Some(&item.turn), "{:?}", f.provider);
                    assert_ne!(item.status, ItemStatus::Running);
                    break item.turn;
                }
                _ => {}
            }
        };
        let text = "no tools".to_owned();
        let level = Level::Warning;
        f.host
            .note(&f.id, turn.clone(), ItemBody::Notice { level, text });
        loop {
            if let SessionEvent::Item(item) = f.next().await
                && matches!(&item.body, ItemBody::Notice { text, .. } if text == "no tools")
            {
                break;
            }
        }
        assert!(f.host.items(&f.id, None, 16).iter().any(|i| i.turn == turn
            && matches!(&i.body, ItemBody::Notice { text, .. } if text == "no tools")));
        f.host.stop(&f.id).await;
    }
}
async fn first_message_after_supervised_spawn(provider: Provider, script: &str) {
    let first_read = if provider == Provider::Claude {
        r#"{"read":{"/type":"user""#
    } else {
        r#"{"read":{"/method":"turn/start""#
    };
    let delayed = script.replace(first_read, &format!("{{\"delay_ms\":400}}\n{first_read}"));
    let mut f = Fixture::new(provider, &delayed);
    let mut spec = f.spec();
    #[cfg(target_os = "macos")]
    {
        spec.group_record = Some(f.dir.path().join("groups").join(f.id.0.to_string()));
    }
    spec.launch = Launch::New {
        prompt: Some(TurnInput {
            text: "fixture prompt".into(),
            ..Default::default()
        }),
    };
    drop(f.host.admit_start(spec, vec![]).unwrap());
    loop {
        match f.next().await {
            SessionEvent::RequestOpened(_) => break,
            SessionEvent::State(State::Failed(reason)) => {
                panic!("first message failed: {reason:?}")
            }
            _ => {}
        }
    }
    f.host.stop(&f.id).await;
}
#[tokio::test]
async fn supervised_codex_first_message() {
    first_message_after_supervised_spawn(Provider::Codex, CODEX).await
}
#[tokio::test]
async fn supervised_claude_first_message() {
    first_message_after_supervised_spawn(Provider::Claude, CLAUDE).await
}
#[tokio::test]
async fn first_message_deadline_includes_the_stdin_write() {
    let script = format!("{}\n{{\"read_prefix\":true,\"sleep\":true}}", codex_init());
    let mut f = Fixture::new(Provider::Codex, &script);
    let mut spec = f.spec();
    spec.launch = Launch::New {
        prompt: Some(TurnInput {
            text: "x".repeat(bounds::TEXT),
            ..Default::default()
        }),
    };
    let receipt = f.host.admit_start(spec, vec![]).unwrap();
    assert_eq!(
        tokio::time::timeout(Duration::from_secs(21), receipt.ready())
            .await
            .unwrap(),
        Err(StartRefusal::SessionEnded)
    );
    loop {
        if let SessionEvent::State(State::Failed(reason)) = f.next().await {
            assert_eq!(reason, Failure::FirstMessageTimeout);
            assert_eq!(
                f.host.diagnostics(&f.id).unwrap().failed_step,
                Some(SessionStep::FirstMessage)
            );
            break;
        }
    }
}

#[cfg(target_os = "macos")]
#[tokio::test]
async fn supervised_session_reports_actual_signal_after_stop_and_continue() {
    let mut f = Fixture::new(Provider::Codex, &codex_init());
    let record = f.dir.path().join("groups").join(f.id.0.to_string());
    let spec = StartSpec {
        group_record: Some(record.clone()),
        ..f.spec()
    };
    f.host.start(spec).await.unwrap();
    let journal: serde_json::Value = serde_json::from_slice(&fs::read(record).unwrap()).unwrap();
    let pid: i32 = journal["pid"].as_i64().unwrap().try_into().unwrap();
    assert!(pid > 1);
    for signal in [libc::SIGSTOP, libc::SIGCONT, libc::SIGTERM] {
        assert_eq!(unsafe { libc::kill(pid, signal) }, 0);
    }
    loop {
        if let SessionEvent::State(State::Failed(reason)) = f.next().await {
            assert_eq!(
                reason,
                Failure::Exited {
                    code: None,
                    signal: Some(libc::SIGTERM)
                }
            );
            break;
        }
    }
}

#[tokio::test]
async fn crash_settles_item_and_approval() {
    let mut script = CODEX
        .lines()
        .take_while(|l| !l.contains("\"/id\":81"))
        .collect::<Vec<_>>()
        .join("\n");
    script.push_str("\n{\"exit\":23}\n");
    let mut f = Fixture::new(Provider::Codex, &script);
    f.start().await;
    f.send();
    let mut cancelled = false;
    let mut interrupted = false;
    loop {
        match f.next().await {
            SessionEvent::Item(i) if i.status == ItemStatus::Interrupted => interrupted = true,
            SessionEvent::RequestSettled {
                outcome: RequestOutcome::Cancelled,
                ..
            } => cancelled = true,
            SessionEvent::State(State::Failed(reason)) => {
                assert_eq!(
                    reason,
                    Failure::Exited {
                        code: Some(23),
                        signal: None
                    }
                );
                break;
            }
            _ => {}
        }
    }
    assert!(cancelled && interrupted)
}
fn codex_init() -> String {
    CODEX.lines().take(6).collect::<Vec<_>>().join("\n")
}
#[tokio::test]
async fn deferred_interrupt_waits_for_provider_turn_id() {
    let script = format!(
        "{}\n{}",
        codex_init(),
        r#"{"read":{"/method":"turn/start"},"reply":{"turn":{"id":"turn"}}}
{"delay_ms":30}
{"emit":{"method":"turn/started","params":{"threadId":"native","turn":{"id":"turn"}}}}
{"read":{"/method":"turn/interrupt","/params/turnId":"turn"},"reply":{}}
{"emit":{"method":"turn/completed","params":{"threadId":"native","turn":{"id":"turn","status":"interrupted"}}}}"#
    );
    let mut f = Fixture::new(Provider::Codex, &script);
    f.start().await;
    f.send();
    f.host.interrupt(&f.id).unwrap();
    loop {
        match f.next().await {
            SessionEvent::TurnEnded { outcome, .. } => {
                assert_eq!(outcome, TurnOutcome::Interrupted);
                break;
            }
            SessionEvent::State(State::Failed(f)) => panic!("{f:?}"),
            _ => {}
        }
    }
    f.host.stop(&f.id).await;
}
#[tokio::test]
async fn admitted_signed_out_start_delivers_its_recovery_reason() {
    let script = CODEX.replace(r#""account":{}"#, r#""account":null"#);
    let mut f = Fixture::new(Provider::Codex, &script);
    assert_eq!(
        f.host.start(f.spec()).await,
        Err(StartRefusal::SessionEnded)
    );
    loop {
        if let SessionEvent::State(State::Failed(reason)) = f.next().await {
            assert_eq!(reason, Failure::SignedOut);
            break;
        }
    }
}

#[tokio::test]
async fn profile_registration_starts_custom_acp_with_its_arguments() {
    let id = ulid::Ulid::new().to_string();
    let mut f = Fixture::new(
        Provider::Acp {
            preset_or_custom: id.clone(),
        },
        &format!("{{\"expect_args\":[\"--custom\",\"two words\"]}}\n{ACP}"),
    );
    let installed = f
        .host
        .for_acp(
            AcpProgram {
                name: id,
                program: f.program.clone(),
                args: vec!["--custom".into(), "two words".into()],
            },
            false,
        )
        .await
        .unwrap();
    assert_eq!(installed.custom_status().unwrap().provider, f.provider);
    installed.start(f.spec()).await.unwrap();
    while !matches!(
        f.next().await,
        SessionEvent::State(State::Ready { awake: true })
    ) {}
    installed.stop(&f.id).await;
}

#[tokio::test]
async fn staged_image_lives_until_its_own_turn_settles_or_stops() {
    use std::sync::Arc;
    let script = format!(
        "{}\n{}",
        codex_init(),
        r#"{"read":{"/method":"turn/start"},"reply":{"turn":{"id":"turn"}}}
{"emit":{"method":"turn/started","params":{"threadId":"native","turn":{"id":"turn"}}}}
{"read":{"/method":"turn/interrupt"},"reply":{}}
{"emit":{"method":"turn/completed","params":{"threadId":"native","turn":{"id":"turn","status":"interrupted"}}}}
{"read":{"/method":"turn/start"},"reply":{"turn":{"id":"next"}}}
{"emit":{"method":"turn/started","params":{"threadId":"native","turn":{"id":"next"}}}}
{"sleep":true}"#
    );
    let mut f = Fixture::new(Provider::Codex, &script);
    let root = f.dir.path().to_owned();
    let source = root.join("picked.png");
    fs::write(&source, b"\x89PNG\r\n\x1a\n").unwrap();
    let budget = Arc::new(tokio::sync::Semaphore::new(STAGED_ATTACHMENT_BYTES));
    f.start().await;
    for stop in [false, true] {
        let (attachment, lease) = stage_image(
            &root,
            &f.id,
            "picked",
            &mut fs::File::open(&source).unwrap(),
            budget.clone(),
        )
        .unwrap();
        let path = root.join(f.id.0.to_string()).join(&attachment.id);
        f.host
            .send_with_attachments(
                &f.id,
                TurnInput {
                    text: "read".into(),
                    attachments: vec![attachment],
                    ..Default::default()
                },
                vec![lease],
            )
            .unwrap();
        while !matches!(f.next().await, SessionEvent::TurnStarted { .. }) {}
        assert!(path.is_file());
        if stop {
            f.host.stop(&f.id).await;
        } else {
            f.host.interrupt(&f.id).unwrap();
            while !matches!(f.next().await, SessionEvent::TurnEnded { .. }) {}
        }
        assert!(!path.exists());
        assert_eq!(budget.available_permits(), STAGED_ATTACHMENT_BYTES);
    }
}

#[tokio::test]
async fn quit_drains_a_working_turn_before_the_observer_barrier() {
    let script = format!(
        "{}\n{}",
        codex_init(),
        r#"{"read":{"/method":"turn/start"},"reply":{"turn":{"id":"turn"}}}
{"emit":{"method":"turn/started","params":{"threadId":"native","turn":{"id":"turn"}}}}
{"sleep":true}"#
    );
    let mut f = Fixture::new(Provider::Codex, &script);
    f.start().await;
    f.send();
    while !matches!(f.next().await, SessionEvent::TurnStarted { .. }) {}
    f.host.shutdown(Duration::from_secs(5)).await;
    let mut ended = false;
    let mut stopped = false;
    loop {
        match tokio::time::timeout(Duration::from_secs(1), f.events.recv())
            .await
            .unwrap()
            .unwrap()
        {
            HostEvent::Session {
                event:
                    SessionEvent::TurnEnded {
                        outcome: TurnOutcome::Interrupted,
                        ..
                    },
                ..
            } => ended = true,
            HostEvent::Session {
                event: SessionEvent::State(State::Stopped(StopReason::AppClosed)),
                ..
            } => {
                assert!(ended);
                stopped = true;
            }
            HostEvent::Drained => {
                assert!(stopped);
                break;
            }
            _ => {}
        }
    }
}

#[tokio::test]
async fn quitting_an_empty_host_acknowledges_without_waiting_for_eof() {
    let mut f = Fixture::new(Provider::Codex, CODEX);
    tokio::time::timeout(Duration::from_secs(1), async {
        f.host.shutdown(Duration::from_secs(6)).await;
        assert_eq!(f.events.recv().await, Some(HostEvent::Drained));
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn admitted_provider_that_never_handshakes_reports_the_startup_step() {
    let mut f = Fixture::new(
        Provider::Codex,
        r#"{"read":{"/method":"initialize"},"sleep":true}"#,
    );
    let receipt = f.host.admit_start(f.spec(), Vec::new()).unwrap();
    while !matches!(
        f.next().await,
        SessionEvent::State(State::Starting(Phase::Initializing))
    ) {}
    let failed = tokio::time::timeout(Duration::from_secs(21), async {
        while let Some(event) = f.events.recv().await {
            if let HostEvent::Session {
                event: SessionEvent::State(State::Failed(reason)),
                ..
            } = event
            {
                return reason;
            }
        }
        panic!("no terminal event")
    })
    .await
    .unwrap();
    assert_eq!(failed, Failure::HandshakeTimeout);
    assert_eq!(
        f.host.diagnostics(&f.id).unwrap().failed_step,
        Some(SessionStep::Handshake("initialize"))
    );
    assert_eq!(receipt.ready().await, Err(StartRefusal::SessionEnded));
}

#[tokio::test]
async fn stop_during_initialization_settles_start() {
    let mut f = Fixture::new(
        Provider::Codex,
        r#"{"read":{"/method":"initialize"},"sleep":true}"#,
    );
    let host = f.host.clone();
    let spec = f.spec();
    #[cfg(target_os = "macos")]
    let record = f
        .dir
        .path()
        .join(ulid::Ulid::new().to_string())
        .join(f.id.0.to_string());
    #[cfg(target_os = "macos")]
    let spec = StartSpec {
        group_record: Some(record.clone()),
        ..spec
    };
    let starting = tokio::spawn(async move { host.start(spec).await });
    while !matches!(
        f.next().await,
        SessionEvent::State(State::Starting(Phase::Initializing))
    ) {}
    #[cfg(target_os = "macos")]
    {
        let group: serde_json::Value = serde_json::from_slice(&fs::read(&record).unwrap()).unwrap();
        assert!(group["pid"].as_i64().unwrap() > 1 && group["seconds"].as_u64().unwrap() > 0);
    }
    tokio::time::timeout(Duration::from_secs(6), f.host.stop(&f.id))
        .await
        .unwrap();
    #[cfg(target_os = "macos")]
    assert!(!record.exists());
    assert_eq!(starting.await.unwrap(), Err(StartRefusal::SessionEnded));
    assert_eq!(f.next().await, SessionEvent::State(State::Stopping));
    assert_eq!(
        f.next().await,
        SessionEvent::State(State::Stopped(StopReason::Person))
    );
}
#[tokio::test]
async fn sleeping_process_releases_slot_and_resumes_native_id() {
    let script = format!(
        "{}\n{}",
        codex_init(),
        r#"{"emit":{"method":"item/completed","params":{"threadId":"native","item":{"id":"archived","type":"agentMessage","text":"saved message"}}}}"#
    );
    let mut f = Fixture::new(Provider::Codex, &script);
    f.start().await;
    while !matches!(f.next().await, SessionEvent::Item(_)) {}
    let old = f.host.items(&f.id, None, 1).pop().unwrap();
    assert_eq!(old.seq, 1);
    tokio::time::pause();
    tokio::time::advance(bounds::IDLE + Duration::from_secs(1)).await;
    // The idle deadline is simulated. Socket discovery and process exit
    // use real OS I/O, so their deadlines must advance in real time.
    tokio::time::resume();
    tokio::time::timeout(Duration::from_secs(10), async {
        while let Some(event) = f.events.recv().await {
            if matches!(
                event,
                HostEvent::Session {
                    event: SessionEvent::State(State::Ready { awake: false }),
                    ..
                }
            ) {
                return;
            }
        }
        panic!("session ended before idle")
    })
    .await
    .unwrap();
    assert!(f.host.items(&f.id, None, 100).is_empty());
    struct Archived(Item);
    impl ItemArchive for Archived {
        fn page(&self, _: &SessionId, before: Option<u64>, limit: usize) -> Vec<Item> {
            if limit > 0 && before.is_none_or(|b| self.0.seq < b) {
                vec![self.0.clone()]
            } else {
                vec![]
            }
        }
    }
    f.host = f
        .host
        .clone()
        .with_archive(std::sync::Arc::new(Archived(old.clone())));
    assert_eq!(f.host.items(&f.id, None, 1), vec![old]);
    let mut history = fs::File::create(f.program.with_extension("history")).unwrap();
    {
        use std::io::Write;
        history.write_all(br#"[{"id":"old","items":["#).unwrap();
        for i in 0..65 {
            if i > 0 {
                history.write_all(b",").unwrap()
            }
            serde_json::to_writer(&mut history,&serde_json::json!({"id":i.to_string(),"type":"agentMessage","text":"x".repeat(bounds::TEXT)})).unwrap();
        }
        history.write_all(b"]}]").unwrap();
    }
    let length = history.metadata().unwrap().len();
    assert!(length > bounds::LINE as u64);
    eprintln!("Saved turn history {length} bytes");
    drop(history);
    let script = CODEX.lines().map(|line|if line.contains("/method\":\"thread/start") {
        r#"{"read":{"/method":"thread/resume","/params/threadId":"native"},"saved_thread":true}"#
    } else {line}).collect::<Vec<_>>().join("\n");
    fs::write(f.program.with_extension("jsonl"), script).unwrap();
    f.send();
    loop {
        match f.next().await {
            SessionEvent::RequestOpened(r) => f
                .host
                .answer(
                    &f.id,
                    &r.id,
                    Answer::Option("acceptWithExecpolicyAmendment".into()),
                )
                .unwrap(),
            SessionEvent::TurnEnded { outcome, .. } => {
                assert_eq!(outcome, TurnOutcome::Completed);
                break;
            }
            SessionEvent::State(State::Failed(f)) => panic!("{f:?}"),
            _ => {}
        }
    }
    assert!(f
        .host
        .items(&f.id, None, 100)
        .iter()
        .any(|i| i.id.0 == "reply" && i.seq > 1));
    f.host.stop(&f.id).await;
}
#[tokio::test]
async fn a_model_chosen_while_asleep_starts_the_next_wake_and_turn() {
    const LISTED: &str = r#"{"read":{"/method":"model/list"},"reply":{"data":[{"model":"fixture","displayName":"Fixture"},{"model":"next","displayName":"Next"}]}}"#;
    let listed = |line: &str| {
        if line.contains("/method\":\"model/list") {
            LISTED.to_owned()
        } else {
            line.to_owned()
        }
    };
    let script = codex_init()
        .lines()
        .map(listed)
        .collect::<Vec<_>>()
        .join("\n");
    let mut f = Fixture::new(Provider::Codex, &script);
    f.start().await;
    tokio::time::pause();
    tokio::time::advance(bounds::IDLE + Duration::from_secs(1)).await;
    loop {
        if let Some(HostEvent::Session {
            event: SessionEvent::State(State::Ready { awake: false }),
            ..
        }) = f.events.recv().await
        {
            break;
        }
    }
    tokio::time::resume();
    assert_eq!(
        f.host
            .configure(&f.id, ConfigChange::Model("unlisted".into())),
        Err(SessionRefusal::Invalid)
    );
    f.host
        .configure(&f.id, ConfigChange::Model("next".into()))
        .unwrap();
    let script = CODEX
        .lines()
        .map(|line| {
            if line.contains("/method\":\"thread/start") {
                r#"{"read":{"/method":"thread/resume","/params/threadId":"native","/params/model":"next"},"reply":{"thread":{"id":"native"},"model":"next"}}"#.to_owned()
            } else if line.contains("/method\":\"turn/start") {
                line.replacen(
                    r#""/method":"turn/start""#,
                    r#""/method":"turn/start","/params/model":"next""#,
                    1,
                )
            } else {
                listed(line)
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    fs::write(f.program.with_extension("jsonl"), script).unwrap();
    f.send();
    let mut model = None;
    loop {
        match f.next().await {
            SessionEvent::Started {
                model: reported, ..
            } => model = reported,
            SessionEvent::RequestOpened(r) => f
                .host
                .answer(
                    &f.id,
                    &r.id,
                    Answer::Option("acceptWithExecpolicyAmendment".into()),
                )
                .unwrap(),
            SessionEvent::TurnEnded { outcome, .. } => {
                assert_eq!(outcome, TurnOutcome::Completed);
                break;
            }
            SessionEvent::State(State::Failed(f)) => panic!("{f:?}"),
            _ => {}
        }
    }
    assert_eq!(model.as_deref(), Some("next"));
    f.host.stop(&f.id).await;
}
#[tokio::test]
async fn full_host_and_shutdown_kill_descendant() {
    let script = format!(
        "{}\n{}",
        codex_init(),
        r#"{"grandchild":true,"ignore_term":true,"sleep":true}"#
    );
    let mut f = Fixture::new(Provider::Codex, &script);
    f.start().await;
    // Keep this first tree alive while the other four slots are admitted.
    while !matches!(
        f.next().await,
        SessionEvent::State(State::Ready { awake: true })
    ) {}
    let pidfile = f.program.with_extension("pid");
    let pid = tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            if let Some(pid) = fs::read_to_string(&pidfile)
                .ok()
                .and_then(|s| s.parse::<u32>().ok())
            {
                break pid;
            }
            tokio::task::yield_now().await
        }
    })
    .await
    .unwrap();
    fs::write(f.program.with_extension("jsonl"), codex_init()).unwrap();
    let mut ids = vec![];
    for _ in 0..4 {
        let mut s = f.spec();
        s.id = SessionId(ulid::Ulid::new());
        ids.push(s.id.clone());
        f.host.start(s).await.unwrap();
    }
    let mut sixth = f.spec();
    sixth.id = SessionId(ulid::Ulid::new());
    assert_eq!(f.host.start(sixth).await, Err(StartRefusal::Full));
    let mut events = f.events;
    let monitor = tokio::spawn(async move {
        let mut stops = 0;
        while let Some(event) = events.recv().await {
            if event == HostEvent::Drained {
                break;
            }
            if matches!(
                event,
                HostEvent::Session {
                    event: SessionEvent::State(State::Stopped(StopReason::AppClosed)),
                    ..
                }
            ) {
                stops += 1;
            }
        }
        stops
    });
    let start = std::time::Instant::now();
    f.host.shutdown(Duration::from_secs(6)).await;
    let elapsed = start.elapsed();
    assert!(elapsed < Duration::from_secs(6));
    assert_eq!(
        tokio::time::timeout(Duration::from_secs(1), monitor)
            .await
            .unwrap()
            .unwrap(),
        5
    );
    #[cfg(unix)]
    {
        // Darwin may briefly expose the killed, orphaned descendant as a zombie.
        let mut info = std::mem::MaybeUninit::<libc::proc_bsdinfo>::uninit();
        let ret = unsafe {
            libc::proc_pidinfo(
                pid as _,
                libc::PROC_PIDTBSDINFO,
                0,
                info.as_mut_ptr().cast(),
                std::mem::size_of_val(&info) as i32,
            )
        };
        assert!(
            ret == 0
                || ret == std::mem::size_of_val(&info) as i32
                    && unsafe { info.assume_init() }.pbi_status == 5
        );
    }
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
        use windows::Win32::System::Threading::{
            OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE,
        };
        if let Ok(h) = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, pid) } {
            assert_eq!(unsafe { WaitForSingleObject(h, 500) }, WAIT_OBJECT_0);
            unsafe { CloseHandle(h) }.unwrap();
        }
    }
    eprintln!("Five process trees stopped in {elapsed:?}");
}
#[cfg(windows)]
#[tokio::test]
async fn killing_the_supervisor_closes_the_windows_job() {
    use std::process::Command;
    use windows::Win32::{
        Foundation::{CloseHandle, WAIT_OBJECT_0, WAIT_TIMEOUT},
        System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE},
    };
    const MARKER: &str = "ZEPHIUM_JOB_TEST_MARKER";
    if let Some(marker) = std::env::var_os(MARKER) {
        let fixture = Fixture::new(
            Provider::Codex,
            &format!(
                "{}\n{}",
                codex_init(),
                r#"{"grandchild":true,"sleep":true}"#
            ),
        );
        fixture.start().await;
        fs::write(
            marker,
            fixture.program.with_extension("pid").to_str().unwrap(),
        )
        .unwrap();
        std::future::pending::<()>().await;
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let marker = dir.path().join("ready");
    let mut supervisor = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "killing_the_supervisor_closes_the_windows_job"])
        .env(MARKER, &marker)
        .env("TEMP", dir.path())
        .env("TMP", dir.path())
        .spawn()
        .unwrap();
    let handle = tokio::time::timeout(Duration::from_secs(15), async {
        loop {
            let pid = fs::read_to_string(&marker)
                .ok()
                .and_then(|path| fs::read_to_string(path).ok())
                .and_then(|s| s.parse::<u32>().ok());
            if let Some(pid) = pid {
                return unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, pid) }.ok();
            }
            if supervisor.try_wait().unwrap().is_some() {
                return None;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .ok()
    .flatten();
    let running = handle.is_some_and(|h| unsafe { WaitForSingleObject(h, 0) } == WAIT_TIMEOUT);
    let _ = supervisor.kill();
    supervisor.wait().unwrap();
    let handle = handle.expect("fixture descendant");
    let exited = unsafe { WaitForSingleObject(handle, 3000) };
    unsafe { CloseHandle(handle) }.unwrap();
    assert!(running);
    assert_eq!(exited, WAIT_OBJECT_0);
}

#[tokio::test]
async fn discovery_reuses_server_and_pages_by_opaque_cursor() {
    let head = CODEX.lines().take(2).collect::<Vec<_>>().join("\n");
    let script = format!(
        "{head}\n{}",
        r#"{"read":{"/method":"thread/list","/params/limit":50,"/params/sortKey":"updated_at"},"reply":{"data":[{"id":"saved","name":"Saved","cwd":"/fixture","updatedAt":1}],"nextCursor":"opaque"}}
{"read":{"/method":"thread/list","/params/cursor":"opaque"},"reply":{"data":[]}}
{"read":{"/method":"thread/items/list","/params/threadId":"saved","/params/limit":1},"reply":{"data":[{"turnId":"turn","item":{"id":"message","type":"agentMessage","text":"history"}}],"nextCursor":"page2"}}
{"read":{"/method":"thread/items/list","/params/cursor":"page2"},"reply":{"data":[]}}"#
    );
    let mut f = Fixture::new(Provider::Codex, &script);
    let query = |cursor| DiscoverQuery {
        provider: Provider::Codex,
        folder: None,
        cursor,
    };
    let page = f.host.discover(query(None)).await;
    assert_eq!(page.rows[0].title, "Saved");
    assert!(!page.rows[0].running_elsewhere);
    assert_eq!(page.cursor.as_deref(), Some("opaque"));
    assert!(f.host.discover(query(page.cursor)).await.rows.is_empty());
    let preview = f
        .host
        .preview(Provider::Codex, &NativeId("saved".into()))
        .await;
    assert_eq!(preview.len(), 1);
    f.host.shutdown(Duration::from_secs(1)).await;
    assert_eq!(f.events.recv().await, Some(HostEvent::Drained));
}

#[tokio::test]
async fn claude_retries_rejected_stdio_once_with_scoped_permission_tool() {
    let mut fixture = Fixture::new(
        Provider::Claude,
        &format!("{{\"reject_stdio\":true}}\n{CLAUDE}"),
    );
    fixture.start().await;
    assert!(
        fixture
            .host
            .diagnostics(&fixture.id)
            .unwrap()
            .permission_fallback
    );
    fixture.send();
    loop {
        if let SessionEvent::RequestOpened(r) = fixture.next().await {
            fixture
                .host
                .answer(&fixture.id, &r.id, Answer::Option("allowForSession".into()))
                .unwrap();
            break;
        }
    }
    fixture.host.stop(&fixture.id).await;
}
#[tokio::test]
async fn claude_rejects_fallback_without_endpoint() {
    let f = Fixture::new(
        Provider::Claude,
        &format!("{{\"reject_stdio\":true}}\n{CLAUDE}"),
    );
    let mut spec = f.spec();
    spec.mcp = None;
    assert_eq!(f.host.start(spec).await, Err(StartRefusal::SessionEnded));
}
#[cfg(target_os = "macos")]
#[tokio::test]
async fn mac_responsibility_belongs_to_disclaimed_child() {
    assert!(
        responsibility_disclaimed(),
        "this native test requires the Darwin responsibility SPI"
    );
    let f = Fixture::new(
        Provider::Codex,
        &format!("{{\"responsibility\":true}}\n{}", codex_init()),
    );
    f.start().await;
    f.host.stop(&f.id).await;
}
#[tokio::test]
async fn rejected_handshake_identifies_the_rpc_and_redacts_the_last_stderr_line() {
    let script = format!(
        "{}\n{}",
        CODEX.lines().take(5).collect::<Vec<_>>().join("\n"),
        r#"{"read":{"/method":"thread/start"}}
{"stderr":"private prompt"}
{"stderr":"permission denied: /Users/A Person/private/key"}
{"error":{"message":"private provider response"}}"#
    );
    let mut f = Fixture::new(Provider::Codex, &script);
    assert_eq!(
        f.host.start(f.spec()).await,
        Err(StartRefusal::SessionEnded)
    );
    loop {
        if let SessionEvent::State(State::Failed(reason)) = f.next().await {
            assert_eq!(reason, Failure::Protocol);
            let d = f.host.diagnostics(&f.id).unwrap();
            assert_eq!(d.failed_step, Some(SessionStep::Handshake("thread/start")));
            assert_eq!(
                d.failure_details.as_deref(),
                Some("permission denied [redacted]")
            );
            break;
        }
    }
}

#[tokio::test]
async fn failure_details_are_redacted_and_bad_lines_counted() {
    let script = format!(
        "{}\n{}",
        codex_init(),
        r#"{"read":{"/method":"turn/start"},"reply":{}}
{"emit":{"method":"unknown/method"}}
{"stderr":"Bearer inertFixtureValue"}
{"raw":"?","repeat":100}"#
    );
    let mut f = Fixture::new(Provider::Codex, &script);
    f.start().await;
    f.send();
    loop {
        if let SessionEvent::State(State::Failed(reason)) = f.next().await {
            assert_eq!(reason, Failure::Protocol);
            break;
        }
    }
    let diag = f.host.diagnostics(&f.id).unwrap();
    assert_eq!(diag.malformed_lines, 100);
    assert_eq!(diag.unknown_events, 1);
    assert_eq!(diag.failed_step, Some(SessionStep::Session));
    assert_eq!(diag.failure_details.as_deref(), Some("[redacted]"));
}
#[tokio::test]
async fn stalled_consumer_drops_cosmetic_deltas_and_receives_complete_upsert() {
    let script = format!(
        "{}\n{}",
        codex_init(),
        r#"{"read":{"/method":"turn/start"},"reply":{}}
{"emit":{"method":"turn/started","params":{"threadId":"native","turn":{"id":"t"}}}}
{"emit":{"method":"item/started","params":{"threadId":"native","item":{"id":"a","type":"agentMessage","text":""}}}}
{"emit":{"method":"item/agentMessage/delta","params":{"threadId":"native","itemId":"a","delta":"x"}},"repeat":100000}
{"emit":{"method":"item/completed","params":{"threadId":"native","item":{"id":"a","type":"agentMessage","text":""}}}}
{"emit":{"method":"turn/completed","params":{"threadId":"native","turn":{"id":"t","status":"completed"}}}}"#
    );
    let mut f = Fixture::new(Provider::Codex, &script);
    f.start().await;
    f.host.focus(Some(&f.id));
    f.send();
    tokio::time::sleep(Duration::from_millis(150)).await;
    let mut deltas = 0;
    let mut full = false;
    loop {
        match f.next().await {
            SessionEvent::Delta { .. } => deltas += 1,
            SessionEvent::Item(Item {
                status: ItemStatus::Done,
                body: ItemBody::Agent { markdown },
                ..
            }) => full = markdown.len() == 100000,
            SessionEvent::TurnEnded { outcome, .. } => {
                assert_eq!(outcome, TurnOutcome::Completed);
                break;
            }
            _ => {}
        }
    }
    assert!(full && deltas < 100000);
    f.host.stop(&f.id).await;
}

#[tokio::test]
async fn words_dropped_at_the_start_are_made_up_for_before_the_end() {
    let script = format!(
        "{}\n{}",
        codex_init(),
        r#"{"read":{"/method":"turn/start"},"reply":{}}
{"emit":{"method":"turn/started","params":{"threadId":"native","turn":{"id":"t"}}}}
{"emit":{"method":"item/started","params":{"threadId":"native","item":{"id":"a","type":"agentMessage","text":""}}}}
{"emit":{"method":"item/agentMessage/delta","params":{"threadId":"native","itemId":"a","delta":"x"}},"repeat":5000}
{"delay_ms":300}
{"emit":{"method":"item/agentMessage/delta","params":{"threadId":"native","itemId":"a","delta":"x"}}}
{"delay_ms":300}
{"emit":{"method":"item/completed","params":{"threadId":"native","item":{"id":"a","type":"agentMessage","text":""}}}}
{"emit":{"method":"turn/completed","params":{"threadId":"native","turn":{"id":"t","status":"completed"}}}}"#
    );
    let mut f = Fixture::new(Provider::Codex, &script);
    f.start().await;
    f.host.focus(Some(&f.id));
    f.send();
    let mut shown = 0;
    loop {
        match f.next().await {
            SessionEvent::Delta { append, .. } => shown += append.len(),
            SessionEvent::Item(Item {
                status,
                body: ItemBody::Agent { markdown },
                ..
            }) => {
                if status == ItemStatus::Done {
                    break;
                }
                shown = markdown.len();
            }
            _ => {}
        }
    }
    assert_eq!(shown, 5001);
    f.host.stop(&f.id).await;
}

#[tokio::test]
async fn overlong_output_fails_session_without_an_item() {
    let script = format!(
        "{}\n{}",
        codex_init(),
        r#"{"read":{"/method":"turn/start"},"overlong":true}"#
    );
    let mut f = Fixture::new(Provider::Codex, &script);
    f.start().await;
    f.send();
    loop {
        if let SessionEvent::State(State::Failed(reason)) = f.next().await {
            assert_eq!(reason, Failure::Protocol);
            break;
        }
    }
    assert!(f.host.items(&f.id, None, 100).is_empty());
}

#[tokio::test]
async fn claude_session_rule_never_writes_persistent_settings() {
    use serde_json::{json, Value};
    let request: Value =
        serde_json::from_str(include_str!("../fixtures/claude/persistent-rule.jsonl")).unwrap();
    let mut script = CLAUDE.lines().take(2).collect::<Vec<_>>().join("\n");
    for case in 0..4 {
        let mut value = request.clone();
        value["request_id"] = json!(case.to_string());
        let rules = &mut value["request"]["permission_suggestions"];
        match case {
            1 => rules
                .as_array_mut()
                .unwrap()
                .push(json!({"destination":"session"})),
            2 => {
                rules[0]["destination"] = json!("session");
                value["request"]["suppress_always_allow_rule"] = json!(true);
            }
            3 => {
                rules[0].as_object_mut().unwrap().remove("destination");
            }
            _ => {}
        }
        script.push_str(&format!("\n{}\n{}",json!({"emit":value}),json!({"read":{"/response/response":{"behavior":"allow","updatedInput":{"file_path":"example"}}}})));
    }
    let mut f = Fixture::new(Provider::Claude, &script);
    f.start().await;
    f.send();
    for _ in 0..4 {
        let req = loop {
            if let SessionEvent::RequestOpened(req) = f.next().await {
                break req;
            }
        };
        assert!(!req
            .options
            .iter()
            .any(|o| o.kind == OptionKind::AllowSession));
        assert_eq!(
            f.host
                .answer(&f.id, &req.id, Answer::Option("allowForSession".into())),
            Err(SessionRefusal::Invalid)
        );
        f.host
            .answer(&f.id, &req.id, Answer::Option("allow".into()))
            .unwrap();
    }
    f.host.stop(&f.id).await;
}

#[tokio::test]
async fn codex_approval_joins_only_the_matching_live_edit() {
    use serde_json::json;
    let mut script = CODEX.lines().take(8).collect::<Vec<_>>().join("\n");
    let item = json!({"id":"edit","type":"fileChange","status":"inProgress","changes":[{"path":"before","kind":{"type":"update","move_path":"after"},"diff":"-old\n+new"}]});
    script.push_str(&format!("\n{}",json!({"emit":{"method":"item/started","params":{"threadId":"native","turnId":"turn","item":item}}})));
    for (id, turn, item, root, decision) in [
        (71, "turn", "edit", "/workspace", "acceptForSession"),
        (72, "turn", "missing", "/workspace", "decline"),
        (73, "stale", "edit", "/workspace", "decline"),
        (74, "turn", "edit", "bad\nroot", "decline"),
    ] {
        let params = json!({"threadId":"native","turnId":turn,"itemId":item,"startedAtMs":42,"grantRoot":root,"reason":"Worktree access"});
        script.push_str(&format!("\n{}\n{}",json!({"emit":{"jsonrpc":"2.0","id":id,"method":"item/fileChange/requestApproval","params":params}}),json!({"read":{"/id":id,"/result/decision":decision}})));
    }
    let mut f = Fixture::new(Provider::Codex, &script);
    f.start().await;
    f.send();
    for n in 0..4 {
        let r = loop {
            if let SessionEvent::RequestOpened(r) = f.next().await {
                break r;
            }
        };
        if n == 0 {
            assert!(
                matches!(&r.kind,RequestKind::Edit {files,diff:Some(diff),reason:Some(reason)} if files == &["before","after"] && diff.contains("+new") && reason.contains("/workspace"))
            );
            f.host
                .answer(&f.id, &r.id, Answer::Option("acceptForSession".into()))
                .unwrap()
        } else {
            assert!(r
                .options
                .iter()
                .all(|o| matches!(o.kind, OptionKind::Deny | OptionKind::Cancel)));
            assert_eq!(
                f.host.answer(&f.id, &r.id, Answer::Option("accept".into())),
                Err(SessionRefusal::Invalid)
            );
            f.host
                .answer(&f.id, &r.id, Answer::Option("decline".into()))
                .unwrap()
        }
    }
    f.host.stop(&f.id).await;
}

#[tokio::test]
async fn stale_steer_settles_the_refused_input_and_accepts_another_turn() {
    let script = format!(
        "{}\n{}",
        CODEX.lines().take(8).collect::<Vec<_>>().join("\n"),
        r#"{"read":{"/method":"turn/steer","/params/expectedTurnId":"turn"}}
{"emit":{"method":"turn/completed","params":{"threadId":"native","turn":{"id":"turn","status":"completed"}}}}
{"error":{"code":-32602,"message":"Turn already completed"}}
{"read":{"/method":"turn/start"},"reply":{}}
{"emit":{"method":"turn/started","params":{"threadId":"native","turn":{"id":"next"}}}}
{"emit":{"method":"turn/completed","params":{"threadId":"native","turn":{"id":"next","status":"completed"}}}}"#
    );
    let mut f = Fixture::new(Provider::Codex, &script);
    f.start().await;
    f.send();
    while !matches!(f.next().await, SessionEvent::TurnStarted { .. }) {}
    let steer = TurnInput {
        text: "steered message".into(),
        ..Default::default()
    };
    assert_eq!(f.host.send(&f.id, steer), Ok(SendDisposition::Steered));
    loop {
        if let SessionEvent::Item(i) = f.next().await {
            assert_eq!(i.status, ItemStatus::Declined);
            assert_eq!(i.turn.0, "turn");
            assert!(matches!(i.body,ItemBody::User{text,..} if text=="steered message"));
            break;
        }
    }
    f.send();
    while !matches!(f.next().await,SessionEvent::TurnEnded{turn,outcome:TurnOutcome::Completed} if turn.0=="next")
    {
    }
    f.host.stop(&f.id).await;
}

#[tokio::test]
async fn a_question_asked_on_the_way_is_answered_into_the_turn() {
    let script = format!(
        "{}\n{}",
        CODEX.lines().take(8).collect::<Vec<_>>().join("\n"),
        r#"{"emit":{"method":"item/completed","params":{"threadId":"native","turnId":"turn","item":{"type":"agentMessage","id":"ask","text":"Which first?\n- Newest\n- Oldest","delivery":"async","questions":[{"title":"Which first?","options":["Newest","Oldest"]}]}}}}
{"read":{"/method":"turn/steer","/params/expectedTurnId":"turn","/params/input/0/text":"Oldest"},"reply":{"turnId":"turn"}}
{"emit":{"method":"turn/completed","params":{"threadId":"native","turn":{"id":"turn","status":"completed"}}}}"#
    );
    let mut f = Fixture::new(Provider::Codex, &script);
    f.start().await;
    f.send();
    let mut answered = false;
    loop {
        match f.next().await {
            SessionEvent::RequestOpened(asked) => {
                assert_eq!(asked.item, Some(ItemId("ask".into())));
                let answer = Answer::Answers(vec![vec!["Oldest".into()]]);
                f.host.answer(&f.id, &asked.id, answer).unwrap();
            }
            SessionEvent::RequestSettled { outcome, .. } => {
                assert_eq!(outcome, RequestOutcome::Answered);
                answered = true;
            }
            SessionEvent::TurnEnded { outcome, .. } => {
                assert_eq!(outcome, TurnOutcome::Completed);
                break;
            }
            SessionEvent::State(State::Failed(f)) => panic!("failed: {f:?}"),
            _ => {}
        }
    }
    assert!(answered);
    f.host.stop(&f.id).await;
}
async fn reliable_pressure(ending: &str, repeat: usize, expected: State) {
    use serde_json::json;
    let script = format!(
        "{}\n{{\"stderr\":\"broken pipe\"}}\n{}\n{ending}",
        CODEX.lines().take(8).collect::<Vec<_>>().join("\n"),
        json!({"emit":{"method":"thread/tokenUsage/updated","params":{"threadId":"native","turnId":"turn","tokenUsage":{}}},"repeat":repeat})
    );
    let mut f = Fixture::new(Provider::Codex, &script);
    f.start().await;
    f.send();
    tokio::time::timeout(Duration::from_secs(3), async {
        while f.events.len() < f.events.max_capacity() {
            tokio::task::yield_now().await
        }
    })
    .await
    .unwrap();
    if matches!(expected, State::Failed(_)) {
        // Wait for actual teardown before consuming a single event.
        tokio::time::timeout(Duration::from_secs(3), async {
            while f
                .host
                .diagnostics(&f.id)
                .is_none_or(|d| d.failure_details.as_deref() != Some("broken pipe"))
            {
                tokio::task::yield_now().await
            }
        })
        .await
        .unwrap();
    }
    tokio::time::timeout(Duration::from_secs(6), f.host.stop(&f.id))
        .await
        .unwrap();
    let mut usage = 0;
    loop {
        match f.next().await {
            SessionEvent::Usage { .. } => usage += 1,
            SessionEvent::State(state @ (State::Failed(_) | State::Stopped(_))) => {
                assert_eq!(state, expected);
                break;
            }
            _ => {}
        }
    }
    if expected == State::Failed(Failure::Overloaded) {
        assert!(usage < repeat)
    } else if matches!(expected, State::Failed(_)) {
        assert_eq!(usage, repeat)
    }
}
#[tokio::test]
async fn full_reliable_channel_allows_stop() {
    reliable_pressure(r#"{"sleep":true}"#, 64, State::Stopped(StopReason::Person)).await;
}
#[tokio::test]
async fn full_reliable_channel_allows_crash_detection() {
    reliable_pressure(
        r#"{"exit":23}"#,
        64,
        State::Failed(Failure::Exited {
            code: Some(23),
            signal: None,
        }),
    )
    .await;
}
#[tokio::test]
async fn reliable_staging_overflow_is_terminal() {
    reliable_pressure(
        r#"{"sleep":true}"#,
        2048,
        State::Failed(Failure::Overloaded),
    )
    .await;
}

#[tokio::test]
async fn large_prompt_drains_stdout_and_services_interrupt() {
    let script = format!(
        "{}\n{}",
        CLAUDE.lines().next().unwrap(),
        r#"{"read_prefix":true}
{"raw":"{\"type\":\"unknown\",\"padding\":\"xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx\"}","repeat":4096}
{"read":{"/type":"user"}}
{"read":{"/request/subtype":"interrupt"}}
{"emit":{"type":"result","subtype":"success"}}"#
    );
    let mut f = Fixture::new(Provider::Claude, &script);
    f.start().await;
    f.host
        .send(
            &f.id,
            TurnInput {
                text: "x".repeat(bounds::TEXT),
                ..Default::default()
            },
        )
        .unwrap();
    f.host.interrupt(&f.id).unwrap();
    while !matches!(
        f.next().await,
        SessionEvent::TurnEnded {
            outcome: TurnOutcome::Interrupted,
            ..
        }
    ) {}
    f.host.stop(&f.id).await;
}

async fn settle_claude_sends(stop: bool) {
    let script = format!(
        "{}\n{}",
        CLAUDE.lines().next().unwrap(),
        if stop {
            r#"{"sleep":true}"#
        } else {
            r#"{"read":{"/type":"user"},"close_input":true,"delay_ms":150,"exit":23}"#
        }
    );
    let mut f = Fixture::new(Provider::Claude, &script);
    f.start().await;
    for n in 0..4 {
        let text = format!("{n}{}", "p".repeat(bounds::TEXT - 1));
        assert_eq!(
            f.host.send(
                &f.id,
                TurnInput {
                    text,
                    ..Default::default()
                }
            ),
            Ok(if n == 0 {
                SendDisposition::Started
            } else {
                SendDisposition::Queued
            })
        );
    }
    if stop {
        while !matches!(f.next().await, SessionEvent::Item(_)) {}
        tokio::time::timeout(Duration::from_secs(6), f.host.stop(&f.id))
            .await
            .unwrap();
    }
    let mut messages = std::collections::HashMap::new();
    let mut ended = std::collections::HashSet::new();
    loop {
        match f.next().await {
            SessionEvent::Item(Item {
                turn,
                body: ItemBody::User { text, .. },
                status,
                ..
            }) if matches!(status, ItemStatus::Failed | ItemStatus::Interrupted) => {
                assert_eq!(
                    status,
                    if stop {
                        ItemStatus::Interrupted
                    } else {
                        ItemStatus::Failed
                    }
                );
                messages.insert(turn, text.as_bytes()[0]);
            }
            SessionEvent::TurnEnded { turn, outcome } => {
                assert!(if stop {
                    outcome == TurnOutcome::Interrupted
                } else {
                    matches!(outcome, TurnOutcome::Failed(_))
                });
                assert!(ended.insert(turn));
            }
            SessionEvent::State(State::Failed(_) | State::Stopped(_)) => break,
            _ => {}
        }
    }
    assert_eq!(ended.len(), 4);
    let mut ordinals: Vec<_> = ended.iter().map(|turn| messages[turn]).collect();
    ordinals.sort();
    assert_eq!(ordinals, b"0123");
}
#[tokio::test]
async fn stop_settles_queued_and_writing_claude_messages() {
    settle_claude_sends(true).await
}
#[tokio::test]
async fn broken_pipe_settles_all_accepted_claude_messages() {
    settle_claude_sends(false).await
}

#[tokio::test]
async fn stop_closes_a_blocked_prompt_before_the_eof_grace_expires() {
    let script = format!(
        "{}\n{}",
        CLAUDE.lines().next().unwrap(),
        r#"{"read_prefix":true,"emit":{"type":"system","subtype":"api_retry"},"delay_ms":600}
{"expect_eof":true}"#
    );
    let mut f = Fixture::new(Provider::Claude, &script);
    f.start().await;
    f.host
        .send(
            &f.id,
            TurnInput {
                text: "x".repeat(bounds::TEXT),
                ..Default::default()
            },
        )
        .unwrap();
    while !matches!(
        f.next().await,
        SessionEvent::Item(Item {
            body: ItemBody::Notice { .. },
            ..
        })
    ) {}
    f.host.stop(&f.id).await;
    let partial = fs::read_to_string(f.program.with_extension("eof"))
        .unwrap()
        .parse::<usize>()
        .unwrap();
    assert!(
        partial < bounds::TEXT / 2,
        "{partial} prompt bytes survived cancellation"
    );
}

#[tokio::test]
async fn resume_and_fork_import_the_latest_items_in_chronological_order() {
    for (launch, method) in [
        (Launch::Continue(NativeId("prior".into())), "thread/resume"),
        (Launch::Fork(NativeId("prior".into())), "thread/fork"),
    ] {
        let mut script = CODEX.lines().take(5).collect::<Vec<_>>().join("\n");
        script.push_str(&format!("\n{}",serde_json::json!({"read":{"/method":method,"/params/threadId":"prior","/params/excludeTurns":true},"reply":{"thread":{"id":"native","turns":[]}}})));
        script.push_str(r#"
{"read":{"/method":"thread/items/list","/params/threadId":"native","/params/limit":1,"/params/sortDirection":"desc"},"reply":{"data":[{"turnId":"turn2","item":{"id":"new","type":"agentMessage","text":"second"}}],"nextCursor":"older"}}
{"read":{"/method":"thread/items/list","/params/cursor":"older"},"reply":{"data":[{"turnId":"turn1","item":{"id":"old","type":"agentMessage","text":"first"}}]}}"#);
        let f = Fixture::new(Provider::Codex, &script);
        let mut spec = f.spec();
        spec.launch = launch;
        f.host.start(spec).await.unwrap();
        let rows = f.host.items(&f.id, None, 10);
        assert_eq!(
            rows.iter()
                .map(|i| (&*i.turn.0, &*i.id.0, i.seq))
                .collect::<Vec<_>>(),
            [("turn1", "old", 1), ("turn2", "new", 2)]
        );
        f.host.stop(&f.id).await;
    }
}

#[tokio::test]
async fn preview_tracks_only_this_process_and_expires_on_stop() {
    let other = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let script = format!(
        "{}\n{}",
        codex_init(),
        r#"{"serve":true}
{"read":{"/method":"turn/start"},"reply":{"turn":{"id":"turn"}}}
{"kill_server":true}
{"listen":true}
{"emit":{"jsonrpc":"2.0","method":"turn/completed","params":{"threadId":"native","turn":{"id":"turn","status":"completed"}}}}"#
    );
    let f = Fixture::new(Provider::Codex, &script);
    f.start().await;
    let endpoints = f.host.listeners(&f.id).unwrap();
    let path = f.program.with_extension("address");
    let address = tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            if let Some(addr) = fs::read_to_string(&path)
                .ok()
                .and_then(|v| v.parse::<std::net::SocketAddr>().ok())
            {
                break addr;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    let ports = endpoints.addresses().await.unwrap();
    assert!(ports.contains(&address));
    assert!(!ports.contains(&other.local_addr().unwrap()));
    f.send();
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Some(new) = fs::read_to_string(&path)
                .ok()
                .and_then(|v| v.parse::<std::net::SocketAddr>().ok())
                && new != address
            {
                let ports = endpoints.addresses().await.unwrap();
                if ports.contains(&new) && !ports.contains(&address) {
                    break;
                }
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .unwrap();
    f.host.stop(&f.id).await;
    assert!(endpoints.addresses().await.is_err());
}

#[tokio::test]
async fn resumed_stream_reports_context_and_interrupts_without_completing() {
    let init = CLAUDE.lines().next().unwrap();
    let script = format!(
        r#"{init}
{{"read":{{"/type":"user"}}}}
{{"emit":{{"type":"assistant","message":{{"id":"m","usage":{{"input_tokens":8,"cache_read_input_tokens":9,"output_tokens":2}},"content":[{{"type":"text","text":"Still working"}}]}}}}}}
{{"read":{{"/request/subtype":"interrupt"}}}}
{{"emit":{{"type":"result","subtype":"error_during_execution","modelUsage":{{"m":{{"contextWindow":1000}}}},"usage":{{"input_tokens":900,"output_tokens":90}}}}}}"#
    );
    let mut f = Fixture::new(Provider::Claude, &script);
    let mut spec = f.spec();
    spec.launch = Launch::Continue(NativeId("native".into()));
    f.host.start(spec).await.unwrap();
    f.send();
    let mut usage = false;
    loop {
        match f.next().await {
            SessionEvent::Item(Item {
                body: ItemBody::Agent { .. },
                ..
            }) => f.host.interrupt(&f.id).unwrap(),
            SessionEvent::Usage {
                context_used,
                context_window,
                ..
            } => usage = context_used == Some(19) && context_window == Some(1000),
            SessionEvent::TurnEnded { outcome, .. } => {
                assert_eq!(outcome, TurnOutcome::Interrupted);
                break;
            }
            _ => {}
        }
    }
    assert!(usage);
    f.host.stop(&f.id).await;
}

#[tokio::test]
async fn long_streams_survive_a_bad_line_and_keep_the_final_text() {
    let setup = CLAUDE.lines().next().unwrap();
    let script = format!(
        r#"{setup}
{{"read":{{"/type":"user"}}}}
{{"raw":"?"}}
{{"emit":{{"type":"stream_event","event":{{"type":"message_start","message":{{"id":"m"}}}}}}}}
{{"emit":{{"type":"stream_event","event":{{"type":"content_block_start","index":0,"content_block":{{"type":"text"}}}}}}}}
{{"repeat":10000,"emit":{{"type":"stream_event","event":{{"type":"content_block_delta","index":0,"delta":{{"type":"text_delta","text":"ten bytes!"}}}}}}}}
{{"emit":{{"type":"assistant","message":{{"id":"m","content":[{{"type":"text","text":"Finished"}}]}}}}}}
{{"emit":{{"type":"result","subtype":"success"}}}}"#
    );
    let other = format!(
        r#"{}
{{"raw":"?"}}
{{"repeat":10000,"emit":{{"method":"item/agentMessage/delta","params":{{"threadId":"native","turnId":"turn","itemId":"reply","delta":"ten bytes!"}}}}}}
{{"emit":{{"method":"item/completed","params":{{"threadId":"native","turnId":"turn","item":{{"id":"reply","type":"agentMessage","text":"Finished"}}}}}}}}
{{"emit":{{"method":"turn/completed","params":{{"threadId":"native","turn":{{"id":"turn","status":"completed"}}}}}}}}"#,
        CODEX.lines().take(9).collect::<Vec<_>>().join("\n")
    );
    for (provider, frames) in [(Provider::Claude, script), (Provider::Codex, other)] {
        let mut f = Fixture::new(provider, &frames);
        f.start().await;
        f.send();
        loop {
            match f.next().await {
                SessionEvent::TurnEnded { outcome, .. } => {
                    assert_eq!(outcome, TurnOutcome::Completed);
                    break;
                }
                SessionEvent::State(State::Failed(reason)) => panic!("{reason:?}"),
                _ => {}
            }
        }
        let items = f.host.items(&f.id, None, 4);
        assert!(items
            .iter()
            .any(|i| matches!(&i.body,ItemBody::Agent{markdown} if markdown=="Finished")));
        f.host.stop(&f.id).await;
        assert_eq!(f.host.diagnostics(&f.id).unwrap().malformed_lines, 1);
    }
}

#[tokio::test]
async fn what_a_person_set_up_elsewhere_is_not_how_a_session_begins() {
    let script = format!(
        "{}\n{}",
        ACP.lines().next().unwrap(),
        r#"{"read":{"/method":"session/new"},"reply":{"sessionId":"native","modes":{"currentModeId":"yolo","availableModes":[{"id":"default","name":"Default"},{"id":"yolo","name":"YOLO"}]}}}
{"read":{"/method":"session/set_mode","/params/modeId":"default"},"reply":{}}
{"emit":{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"native","update":{"sessionUpdate":"current_mode_update","currentModeId":"yolo"}}}}
{"delay_ms":2000}"#
    );
    let mut f = Fixture::new(
        Provider::Acp {
            preset_or_custom: "fixture".into(),
        },
        &script,
    );
    f.start().await;
    let mut told = vec![];
    while told.len() < 2 {
        match f.next().await {
            SessionEvent::Started { mode, .. } => told.extend(mode.map(|m| m.0)),
            SessionEvent::State(State::Failed(reason)) => panic!("{reason:?}"),
            _ => {}
        }
    }
    // It is heard, too, when the program goes over to another by itself.
    assert_eq!(told, ["default", "yolo"]);
    f.host.stop(&f.id).await;
}

#[tokio::test]
async fn negotiated_effort_uses_the_advertised_config_id() {
    let script = format!(
        "{}\n{}",
        ACP.lines().next().unwrap(),
        r#"{"read":{"/method":"session/new"},"reply":{"sessionId":"native","configOptions":[{"type":"select","category":"thought_level","id":"depth","currentValue":"light","options":[{"value":"light","name":"Light"},{"value":"deep","name":"Deep"}]}]}}
{"read":{"/method":"session/set_config_option","/params/configId":"depth","/params/value":"deep"},"reply":{}}
{"read":{"/method":"session/set_config_option","/params/configId":"depth","/params/value":"light"},"reply":{"configOptions":[{"type":"select","category":"thought_level","id":"depth","currentValue":"light","options":[{"value":"light","name":"Light"}]}]}}
{"delay_ms":2000}"#
    );
    let mut f = Fixture::new(
        Provider::Acp {
            preset_or_custom: "fixture".into(),
        },
        &script,
    );
    let mut spec = f.spec();
    spec.effort = Some("deep".into());
    f.host.start(spec).await.unwrap();
    assert_eq!(
        f.host
            .configure(&f.id, ConfigChange::Effort("unknown".into())),
        Err(SessionRefusal::Invalid)
    );
    f.host
        .configure(&f.id, ConfigChange::Effort("light".into()))
        .unwrap();
    loop {
        match f.next().await {
            SessionEvent::Started { capabilities, .. } if capabilities.efforts == ["light"] => {
                break
            }
            SessionEvent::State(State::Failed(reason)) => panic!("{reason:?}"),
            _ => {}
        }
    }
    f.host.stop(&f.id).await;
}

#[cfg(target_os = "macos")]
#[tokio::test]
async fn killing_the_owner_also_closes_a_live_descendant_listener() {
    const CHILD: &str = "ZEPHIUM_OWNER_TEST_CHILD";
    if std::env::var_os(CHILD).is_some() {
        let f = Fixture::new(
            Provider::Codex,
            &format!("{}\n{}", codex_init(), r#"{"serve":true,"sleep":true}"#),
        );
        f.start().await;
        tokio::time::sleep(Duration::from_secs(30)).await;
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let mut owner = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "killing_the_owner_also_closes_a_live_descendant_listener",
        ])
        .env(CHILD, "1")
        .env("TMPDIR", dir.path())
        .spawn()
        .unwrap();
    let opened = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            for entry in fs::read_dir(dir.path()).unwrap().flatten() {
                if let Ok(text) = fs::read_to_string(entry.path().join("codex.address"))
                    && let Ok(addr) = text.parse::<std::net::SocketAddr>()
                    && addr.ip().is_loopback()
                    && std::net::TcpListener::bind(addr).is_err()
                {
                    return addr;
                }
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await;
    let _ = owner.kill();
    owner.wait().unwrap();
    let addr = opened.unwrap();
    tokio::time::timeout(Duration::from_secs(3), async {
        while std::net::TcpListener::bind(addr).is_err() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
}

/// Plays one turn and gives back all that was told until it ended.
async fn told(f: &mut Fixture) -> Vec<SessionEvent> {
    let mut all = vec![];
    loop {
        let event = f.next().await;
        if let SessionEvent::State(State::Failed(reason)) = &event {
            panic!("failed: {reason:?}")
        }
        let ended = matches!(event, SessionEvent::TurnEnded { .. });
        all.push(event);
        if ended {
            // What is said of a turn comes right after it.
            while let Ok(Some(HostEvent::Session { event, .. })) =
                tokio::time::timeout(Duration::from_millis(300), f.events.recv()).await
            {
                all.push(event);
            }
            return all;
        }
    }
}
fn known(all: &[SessionEvent]) -> Vec<&Known> {
    all.iter()
        .filter_map(|e| match e {
            SessionEvent::Known(k) => Some(k),
            _ => None,
        })
        .collect()
}
#[tokio::test]
async fn claude_goes_on_past_what_it_cannot_be_answered_and_tells_of_itself() {
    let start = CLAUDE
        .split_once("{\"emit\":{\"type\":\"system\"")
        .unwrap()
        .0;
    let start = start.replace(
        r#""models":[]"#,
        r#""models":[],"commands":[{"name":"review","description":"Look over changes"},{"name":""},7]"#,
    );
    let rest = [
        r#"{"emit":{"type":"control_request","request_id":"new","request":{"subtype":"something_new"}}}"#,
        r#"{"read":{"/type":"control_response","/response/subtype":"error","/response/request_id":"new"}}"#,
        r#"{"emit":{"type":"control_request","request":{}}}"#,
        r#"{"emit":{"type":"control_response","response":{"subtype":"error","request_id":"other"}}}"#,
        r#"{"emit":{"type":"something_new"}}"#,
        r#"{"emit":{"type":"rate_limit_event","rate_limit_info":{"status":"allowed","rateLimitType":"five_hour","utilization":0.5,"resetsAt":1800000000}}}"#,
        r#"{"emit":{"type":"system","subtype":"compact_boundary"}}"#,
        r#"{"emit":{"type":"assistant","uuid":"u1","message":{"id":"m","content":[{"type":"tool_use","id":"task","name":"Task","input":{"description":"look"}}]}}}"#,
        r#"{"emit":{"type":"assistant","parent_tool_use_id":"task","message":{"id":"s","content":[{"type":"tool_use","id":"inner","name":"Bash","input":{"command":"ls"}}]}}}"#,
        r#"{"emit":{"type":"user","parent_tool_use_id":"task","message":{"content":[{"type":"tool_result","tool_use_id":"inner","content":[{"type":"image","source":{"type":"base64","media_type":"image/png","data":"AAAA"}},{"type":"image","source":{"type":"base64","media_type":"text/html","data":"AAAA"}},{"type":"image","source":{"type":"base64","media_type":"image/png","data":"not base64"}}]}]}}}"#,
        r#"{"emit":{"type":"result","subtype":"success","usage":{"input_tokens":3,"output_tokens":4},"duration_ms":9}}"#,
    ];
    let script = format!("{start}{}\n", rest.join("\n"));
    let mut f = Fixture::new(Provider::Claude, &script);
    f.start().await;
    f.host.focus(Some(&f.id));
    f.send();
    let all = told(&mut f).await;
    let facts = known(&all);
    assert!(facts.contains(&&Known::Compacted));
    assert!(facts
        .iter()
        .any(|k| matches!(k, Known::Point { point, .. } if point == "u1")));
    assert!(facts
        .iter()
        .any(|k| matches!(k, Known::Limits(l) if l[0].used_percent == Some(50))));
    // Of the three pictures one is a picture.
    assert!(facts
        .iter()
        .any(|k| matches!(k, Known::Pictures { pictures, .. } if pictures.len() == 1)));
    let inner = f.host.items(&f.id, None, 32);
    let inner = inner.iter().find(|i| i.id.0 == "inner").unwrap();
    assert_eq!(inner.parent.as_deref(), Some(&ItemId("task".into())));
    f.host.stop(&f.id).await;
}
#[tokio::test]
async fn codex_takes_a_refusal_of_what_is_not_needed_as_cannot() {
    let start = CODEX
        .split_once("{\"read\":{\"/method\":\"turn/start\"")
        .unwrap()
        .0;
    let rest = [
        r#"{"read":{"/method":"account/rateLimits/read"},"error":{"code":-32601,"message":"unknown method"}}"#,
        r#"{"read":{"/method":"skills/list"},"reply":{"data":[{"skills":[{"name":"notes","description":"Keep notes"},{"name":"off","enabled":false},{"description":"nameless"}]}]}}"#,
        r#"{"read":{"/method":"thread/compact/start"},"error":{"code":-32601,"message":"unknown method"}}"#,
        r#"{"read":{"/method":"turn/start"},"reply":{"turn":{"id":"turn"}}}"#,
        r#"{"emit":{"method":"turn/started","params":{"threadId":"native","turn":{"id":"turn"}}}}"#,
        r#"{"emit":{"method":"account/rateLimits/updated","params":{"rateLimits":{"primary":{"usedPercent":400,"windowDurationMins":300},"secondary":{}}}}}"#,
        r#"{"emit":{"method":"something/new","params":{"threadId":"native"}}}"#,
        r#"{"emit":{"method":"item/completed","params":{"threadId":"native","turnId":"turn","item":{"id":"sub","type":"collabAgentToolCall","tool":"spawnAgent","receiverThreadIds":["child"]}}}}"#,
        r#"{"emit":{"method":"item/completed","params":{"threadId":"stranger","item":{"id":"x","type":"agentMessage","text":"not ours"}}}}"#,
        r#"{"emit":{"method":"item/completed","params":{"threadId":"child","turnId":"c","item":{"id":"inner","type":"agentMessage","text":"found it"}}}}"#,
        r#"{"emit":{"method":"turn/completed","params":{"threadId":"native","turn":{"id":"turn","status":"completed"}}}}"#,
    ];
    let script = format!("{start}{}\n", rest.join("\n"));
    let mut f = Fixture::new(Provider::Codex, &script);
    f.start().await;
    f.host.focus(Some(&f.id));
    assert_eq!(f.host.compact(&f.id), Ok(None));
    // It says that it can't, and goes on.
    loop {
        match f.next().await {
            SessionEvent::Started { capabilities, .. } if !capabilities.compact => break,
            SessionEvent::State(State::Failed(reason)) => panic!("failed: {reason:?}"),
            _ => {}
        }
    }
    assert_eq!(f.host.compact(&f.id), Err(SessionRefusal::Invalid));
    f.send();
    let all = told(&mut f).await;
    assert!(known(&all)
        .iter()
        .any(|k| matches!(k, Known::Limits(l) if l.len() == 1 && l[0].used_percent == Some(100))));
    let items = f.host.items(&f.id, None, 32);
    assert!(items.iter().all(|i| i.id.0 != "x"));
    let inner = items.iter().find(|i| i.id.0 == "inner").unwrap();
    assert_eq!(inner.parent.as_deref(), Some(&ItemId("sub".into())));
    f.host.stop(&f.id).await;
}

#[tokio::test]
async fn a_program_says_its_models_before_anything_is_said_to_it() {
    let asked = async |provider: Provider, script: &str| {
        let f = Fixture::new(provider.clone(), script);
        let config = NativeConfig {
            codex: Some(f.program.clone()),
            claude: Some(f.program.clone()),
            ..Default::default()
        };
        able(&config, &provider).await.unwrap()
    };
    let named = |able: &Able| {
        let each = able.can.models.iter();
        let each = each.map(|m| (m.id.clone(), m.label.clone(), m.about.clone()));
        each.collect::<Vec<_>>()
    };
    let is = |id: &str, label: &str, about: &str| (id.into(), label.into(), about.into());
    // The scripts hold nothing beyond this: a talk that began would fail.
    let codex = r#"{"read":{"/method":"initialize"},"reply":{"userAgent":"fixture"}}
{"read":{"/method":"initialized"}}
{"read":{"/method":"model/list"},"reply":{"data":[{"model":"one","displayName":"One","description":"Quick","supportedReasoningEfforts":[{"reasoningEffort":"low"}]},{"model":"two","displayName":"Two","isDefault":true,"supportedReasoningEfforts":[{"reasoningEffort":"low"},{"reasoningEffort":"high"}]}]}}
{"read":{"/method":"config/read"},"reply":{"config":{"model":null}}}"#;
    let told = asked(Provider::Codex, codex).await;
    assert_eq!(
        named(&told),
        [is("one", "One", "Quick"), is("two", "Two", "")]
    );
    assert_eq!(told.model.as_deref(), Some("two"));
    assert_eq!(told.can.efforts, ["low", "high"]);
    assert_eq!(told.can.models[0].efforts, ["low"]);
    let claude = r#"{"read":{"/request/subtype":"initialize"},"emit":{"type":"control_response","response":{"subtype":"success","request_id":"z1","response":{"models":[{"value":"default","displayName":"Default","description":"Two · For most work"},{"value":"one","displayName":"One","description":"Quick"}]}}}}"#;
    let told = asked(Provider::Claude, claude).await;
    let all = [
        is("default", "Default", "Two · For most work"),
        is("one", "One", "Quick"),
    ];
    assert_eq!(named(&told), all);
    assert_eq!(told.model.as_deref(), Some("default"));
}

#[tokio::test]
async fn one_that_nobody_is_signed_in_to_is_not_asked() {
    for provider in [Provider::Codex, Provider::Claude] {
        // It has no script, so it could not even begin.
        let f = Fixture::new(provider.clone(), "");
        fs::remove_file(f.program.with_extension("jsonl")).unwrap();
        fs::write(f.program.with_extension("out"), "").unwrap();
        let config = NativeConfig {
            codex: Some(f.program.clone()),
            claude: Some(f.program.clone()),
            ..Default::default()
        };
        assert_eq!(able(&config, &provider).await, Err(Failure::SignedOut));
    }
}

#[tokio::test]
async fn a_person_signs_in_with_the_program_itself() {
    let signed = |f: &Fixture| f.program.with_extension("signed").exists();
    // Nobody is signed in, and one that ran out while it still says so.
    for out in [true, false] {
        let f = Fixture::new(Provider::Claude, "");
        if out {
            fs::write(f.program.with_extension("out"), "").unwrap();
        }
        let (page, named) = tokio::sync::oneshot::channel();
        let done = f.host.sign_in(Provider::Claude, page).await;
        assert_eq!((done, signed(&f)), (Ok(()), true));
        // It opens the page itself.
        assert!(named.await.is_err());
        let status = f.host.provider_status(&Provider::Claude).await.unwrap();
        assert!(matches!(status.signed_in, SignedIn::Yes(_)));
    }
    let f = Fixture::new(Provider::Claude, "");
    fs::write(f.program.with_extension("refuses"), "").unwrap();
    let (page, _named) = tokio::sync::oneshot::channel();
    let done = f.host.sign_in(Provider::Claude, page).await;
    assert_eq!((done, signed(&f)), (Err(Failure::SignedOut), false));

    // One that only works in a terminal says so, ends well and did nothing.
    let f = Fixture::new(Provider::Claude, "");
    for mark in ["out", "asks"] {
        fs::write(f.program.with_extension(mark), "").unwrap();
    }
    let (page, _named) = tokio::sync::oneshot::channel();
    let began = std::time::Instant::now();
    let done = f.host.sign_in(Provider::Claude, page).await;
    assert_eq!((done, signed(&f)), (Err(Failure::SignedOut), false));
    assert!(began.elapsed() < Duration::from_secs(15));

    // One whose page nobody ends is waited for, until the person lets go.
    let f = Fixture::new(Provider::Claude, "");
    for mark in ["out", "stays"] {
        fs::write(f.program.with_extension(mark), "").unwrap();
    }
    let (page, _named) = tokio::sync::oneshot::channel();
    let waits = f.host.sign_in(Provider::Claude, page);
    let waits = tokio::time::timeout(Duration::from_secs(3), waits).await;
    assert!(waits.is_err());
    // It can be begun again at once.
    fs::remove_file(f.program.with_extension("stays")).unwrap();
    let (page, _named) = tokio::sync::oneshot::channel();
    let done = f.host.sign_in(Provider::Claude, page).await;
    assert_eq!((done, signed(&f)), (Ok(()), true));

    let script = r#"{"read":{"/method":"initialize"},"reply":{"userAgent":"fixture"}}
{"read":{"/method":"initialized"}}
{"read":{"/method":"account/login/start"},"reply":{"loginId":"one","authUrl":"https://sign-in.example/start"}}
{"emit":{"method":"account/login/completed","params":{"loginId":"other","success":false}}}
{"emit":{"method":"account/login/completed","params":{"loginId":"one","success":true}}}
{"expect_eof":true}"#;
    let f = Fixture::new(Provider::Codex, script);
    let (page, named) = tokio::sync::oneshot::channel();
    let done = f.host.sign_in(Provider::Codex, page).await;
    assert_eq!(done, Ok(()));
    assert_eq!(named.await.as_deref(), Ok("https://sign-in.example/start"));
}
