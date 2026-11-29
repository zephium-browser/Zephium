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
                grant: GrantId("fixture".into()),
                env: vec![("ZEPHIUM_GRANT".into(), "fixture".into())],
                program: self.program.clone(),
                args: vec![],
            }),
            attachments_dir: self.dir.path().into(),
            env_extra: vec![],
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
    CODEX.lines().take(5).collect::<Vec<_>>().join("\n")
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
async fn stop_during_initialization_settles_start() {
    let mut f = Fixture::new(
        Provider::Codex,
        r#"{"read":{"/method":"initialize"},"sleep":true}"#,
    );
    let host = f.host.clone();
    let spec = f.spec();
    let starting = tokio::spawn(async move { host.start(spec).await });
    while !matches!(
        f.next().await,
        SessionEvent::State(State::Starting(Phase::Initializing))
    ) {}
    tokio::time::timeout(Duration::from_secs(6), f.host.stop(&f.id))
        .await
        .unwrap();
    assert_eq!(starting.await.unwrap(), Err(StartRefusal::Unavailable));
    assert_eq!(f.next().await, SessionEvent::State(State::Stopping));
    assert_eq!(
        f.next().await,
        SessionEvent::State(State::Stopped(StopReason::Person))
    );
}
#[tokio::test]
async fn sleeping_process_releases_slot_and_resumes_native_id() {
    let mut f = Fixture::new(Provider::Codex, &codex_init());
    f.start().await;
    while !matches!(
        f.next().await,
        SessionEvent::State(State::Ready { awake: true })
    ) {}
    tokio::time::pause();
    tokio::time::advance(bounds::IDLE + Duration::from_secs(1)).await;
    // The idle and termination deadlines are driven by the paused clock.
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
    let script = CODEX.replace(
        "\"/method\":\"thread/start\"",
        "\"/method\":\"thread/resume\",\"/params/threadId\":\"native\"",
    );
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
            if matches!(
                event,
                HostEvent::Session {
                    event: SessionEvent::State(State::Stopped(StopReason::AppClosed)),
                    ..
                }
            ) {
                stops += 1;
                if stops == 5 {
                    break;
                }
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
#[tokio::test]
async fn discovery_reuses_server_and_pages_by_opaque_cursor() {
    let head = CODEX.lines().take(2).collect::<Vec<_>>().join("\n");
    let script = format!(
        "{head}\n{}",
        r#"{"read":{"/method":"thread/list","/params/limit":50,"/params/sortKey":"updated_at"},"reply":{"data":[{"id":"saved","name":"Saved","cwd":"/fixture","updatedAt":1}],"nextCursor":"opaque"}}
{"read":{"/method":"thread/list","/params/cursor":"opaque"},"reply":{"data":[]}}
{"read":{"/method":"thread/read","/params/threadId":"saved","/params/includeTurns":true},"reply":{"thread":{"turns":[{"id":"turn","items":[{"id":"message","type":"agentMessage","text":"history"}]}]}}}"#
    );
    let f = Fixture::new(Provider::Codex, &script);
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
    assert_eq!(f.host.start(spec).await, Err(StartRefusal::Unavailable));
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
