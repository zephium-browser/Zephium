use super::*;
use crate::control::AgentActions;
use tokio::sync::mpsc;
use zephium_core::{
    ids::SpaceId,
    ports::store::Store,
    profiles::ProfileKind,
    session::{PersistedProfile, PersistedSpace, SessionState},
};
struct Desk(
    Mutex<Option<Scope>>,
    ResourceId,
    std::sync::atomic::AtomicUsize,
    Mutex<Vec<ResourceId>>,
);
impl DeskAdmission for Desk {
    fn home(
        &self,
        owner: Scope,
        desk: Option<WorkEnvironmentId>,
        area: WorkAreaId,
    ) -> DeskReply<'_, ResourceId> {
        Box::pin(async move {
            self.area(owner, desk, Some(&area.to_string()), "").await?;
            Ok(self.1)
        })
    }
    fn active(&self) -> DeskReply<'_, Scope> {
        Box::pin(std::future::ready(self.0.lock().unwrap().ok_or(R::Private)))
    }
    fn existing_task<'a>(
        &'a self,
        owner: Scope,
        desk: Option<WorkEnvironmentId>,
        wanted: &'a str,
    ) -> DeskReply<'a, (WorkAreaId, String)> {
        Box::pin(async move {
            let area = self.area(owner, desk, Some(wanted), "").await?;
            Ok((area, "Review: weather".into()))
        })
    }
    fn area<'a>(
        &'a self,
        owner: Scope,
        _desk: Option<WorkEnvironmentId>,
        wanted: Option<&'a str>,
        _: &'a str,
    ) -> DeskReply<'a, WorkAreaId> {
        Box::pin(std::future::ready(
            if Some(owner) != *self.0.lock().unwrap() {
                Err(R::NotFound)
            } else if let Some(wanted) = wanted {
                WorkAreaId::parse(wanted).ok_or(R::Invalid)
            } else {
                self.2.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                Ok(WorkAreaId::generate())
            },
        ))
    }
    fn new_task<'a>(&'a self, owner: Scope, _: &'a str) -> DeskReply<'a, ResourceId> {
        Box::pin(std::future::ready(
            if Some(owner) == *self.0.lock().unwrap() {
                Ok(self.1)
            } else {
                Err(R::NotFound)
            },
        ))
    }
    fn drop_task(&self, _: Scope, task: ResourceId) -> DeskReply<'_, ()> {
        self.3.lock().unwrap().push(task);
        Box::pin(std::future::ready(Ok(())))
    }
}
struct Fixture {
    desk: Arc<Desk>,
    s: Arc<AgentSessions>,
    owner: Scope,
    area: WorkAreaId,
    dir: tempfile::TempDir,
    rx: mpsc::Receiver<HostEvent>,
}
impl Fixture {
    fn new() -> Self {
        Self::with_issuer(Arc::new(NoGrants))
    }
    fn with_issuer(issuer: Arc<dyn GrantIssuer>) -> Self {
        let owner = Scope {
            profile: ProfileId::generate(),
            space: SpaceId::generate(),
        };
        let store = Arc::new(SqliteStore::in_memory().unwrap());
        store.save_session(SessionState {
            profiles: vec![PersistedProfile {
                id: owner.profile,
                name: "Regular".into(),
                kind: ProfileKind::Default,
            }],
            spaces: vec![PersistedSpace {
                id: owner.space,
                profile: owner.profile,
                name: "Space".into(),
                look: Default::default(),
            }],
            active_space: Some(owner.space),
            ..Default::default()
        });
        assert!(store.flush());
        store
            .agent_sessions(owner.profile, |_| Ok(()))
            .expect("registered profile database");
        let (tx, rx) = mpsc::channel(512);
        let dir = tempfile::tempdir().unwrap();
        let shared: crate::SharedStore = store.clone();
        let sys = crate::system::ProfileSystem {
            profile: owner.profile,
            store: &shared,
        };
        let reading = zephium_core::capture::parse(
            "Build",
            crate::system::today(),
            0,
            &zephium_core::capture::CaptureContext {
                area: Some(owner.space),
                ..Default::default()
            },
            &Default::default(),
        )
        .unwrap();
        let draft = crate::system::tasks::capture_draft(&reading, &Default::default()).unwrap();
        use zephium_core::resources::{ResourceCommand, ResourceIntent, ResourceResponse};
        let ResourceResponse::Applied { record, .. } = sys
            .admit(
                ResourceCommand {
                    version: 1,
                    request_id: new_id(),
                    intent: ResourceIntent::Create { draft },
                },
                crate::system::tasks::Authority::person(),
                &[],
            )
            .unwrap()
        else {
            panic!("fixture task")
        };
        let desk = Arc::new(Desk(
            Mutex::new(Some(owner)),
            ResourceId::parse(&record.id).unwrap(),
            Default::default(),
            Default::default(),
        ));
        let s = Arc::new(AgentSessions::new(
            AgentHost::new(HostConfig::Fake, tx),
            store,
            issuer,
            dir.path().to_owned(),
            desk.clone(),
        ));
        Self {
            desk,
            s,
            owner,
            area: WorkAreaId::generate(),
            dir,
            rx,
        }
    }
    fn start(&self, prompt: Option<&str>) -> Start {
        Start {
            owner: self.owner,
            area: self.area,
            folder: self.dir.path().canonicalize().unwrap(),
            provider: ProviderSel::Codex,
            launch: Launch::New {
                prompt: prompt.map(|text| TurnInput {
                    text: text.into(),
                    ..Default::default()
                }),
            },
            title: "Build".into(),
            model: None,
            effort: None,
            mode: "ask".into(),
            confirm_full_access: false,
        }
    }
    fn trust(&self) {
        let f = self.s.picked(self.owner, self.dir.path()).unwrap();
        self.s.trust(self.owner, &f.grant).unwrap();
    }
    async fn until(&mut self, check: impl Fn(&SessionEvent) -> bool) {
        tokio::time::timeout(Duration::from_secs(3), async {
            while let Some(HostEvent::Session { id, event }) = self.rx.recv().await {
                let done = check(&event);
                self.s.apply(&id.0.to_string(), event).unwrap();
                if done {
                    return;
                }
            }
            panic!("host disconnected")
        })
        .await
        .unwrap();
    }
}
#[tokio::test]
async fn trust_mode_scope_and_live_cap_gate_every_start() {
    let f = Fixture::new();
    let s = &f.s;
    *f.desk.0.lock().unwrap() = None;
    assert!(matches!(s.start(f.start(None)).await, Err(R::Private)));
    *f.desk.0.lock().unwrap() = Some(f.owner);
    assert!(matches!(s.start(f.start(None)).await, Err(R::NeedsTrust)));
    f.trust();
    let mut full = f.start(None);
    full.mode = "full_access".into();
    assert!(matches!(
        s.start(full).await,
        Err(R::FullAccessConfirmationRequired)
    ));
    assert_eq!(
        admission::space_matches(f.owner, &SpaceId::generate().to_string()),
        Err(R::NotFound)
    );
    assert_eq!(admission::folder(Path::new("/")), Err(R::Folder));
    assert_eq!(
        admission::folder(Path::new(r"\\server\share")),
        Err(R::Folder)
    );
    let mut ids = Vec::new();
    for _ in 0..5 {
        ids.push(s.start(f.start(None)).await.unwrap())
    }
    assert!(matches!(s.start(f.start(None)).await, Err(R::Full)));
    let other = Scope {
        profile: f.owner.profile,
        space: SpaceId::generate(),
    };
    assert_eq!(s.interrupt(other, &ids[0]), Err(R::NotFound));
    let start = std::time::Instant::now();
    s.shutdown().await;
    println!(
        "five fake sessions shutdown_us={}",
        start.elapsed().as_micros()
    );
    assert!(start.elapsed() < Duration::from_secs(7));
}
#[tokio::test]
async fn admitted_start_projects_the_archived_sign_in_recovery() {
    let f = Fixture::new();
    f.trust();
    let id = f.s.start(f.start(None)).await.unwrap();
    f.s.apply(&id, SessionEvent::State(State::Failed(Failure::SignedOut)))
        .unwrap();
    assert!(!f.s.book().live.contains_key(&id));
    let failed =
        f.s.sessions(f.owner)
            .unwrap()
            .pop()
            .unwrap()
            .failure
            .unwrap();
    assert_eq!(failed.kind, Failure::SignedOut);
    assert_eq!(failed.action, Some(AgentRecoveryV1::SignIn));
}

#[tokio::test]
async fn an_untouched_session_restarts_fresh_in_a_new_folder_and_a_used_one_resumes() {
    let mut f = Fixture::new();
    f.trust();
    let elsewhere = tempfile::tempdir().unwrap();
    let grant = f.s.picked(f.owner, elsewhere.path()).unwrap();
    f.s.trust(f.owner, &grant.grant).unwrap();
    let folder = f.s.folder(f.owner, &grant.grant).unwrap();
    for asked in [None, Some("build")] {
        let id = f.s.start(f.start(asked)).await.unwrap();
        f.until(|e| matches!(e, SessionEvent::State(State::Ready { .. })))
            .await;
        assert!(f.s.record(f.owner, &id).unwrap().native.is_some());
        f.s.stop(f.owner, &id).await.unwrap();
        f.until(|e| matches!(e, SessionEvent::State(State::Stopped(_))))
            .await;
        let restarted =
            f.s.restart_at(f.owner, &id, false, Some(folder.clone()))
                .await;
        if asked.is_none() {
            restarted.unwrap();
            assert_eq!(Path::new(&f.s.record(f.owner, &id).unwrap().folder), folder);
            f.s.stop(f.owner, &id).await.unwrap();
            f.until(|e| matches!(e, SessionEvent::State(State::Stopped(_))))
                .await;
        } else {
            // The fake host only starts new conversations: a resume is refused.
            assert!(restarted.is_err());
        }
    }
}
#[tokio::test]
async fn retry_before_a_native_id_replays_the_full_request_in_the_same_session() {
    let mut f = Fixture::new();
    f.trust();
    let text = "original message ".repeat(154);
    let id = f.s.start(f.start(Some(&text))).await.unwrap();
    f.s.host.stop(&session_id(&id).unwrap()).await;
    while let Some(HostEvent::Session { event, .. }) = f.rx.recv().await {
        if matches!(event, SessionEvent::State(State::Stopped(_))) {
            break;
        }
    }
    f.s.apply(
        &id,
        SessionEvent::State(State::Failed(Failure::HandshakeTimeout)),
    )
    .unwrap();
    let other = Scope {
        space: SpaceId::generate(),
        ..f.owner
    };
    assert_eq!(f.s.restart(other, &id, false).await, Err(R::NotFound));
    f.s.restart(f.owner, &id, false).await.unwrap();
    f.until(|e| matches!(e, SessionEvent::TurnEnded { .. }))
        .await;
    assert!(f
        .s
        .items(f.owner, &id, None, 10)
        .unwrap()
        .iter()
        .any(|i| matches!(&i.body, ItemBody::User{text: replay, ..} if replay == &text)));
    let space = f.owner.space.to_string();
    let replay =
        f.s.store
            .agent_sessions(f.owner.profile, move |db| db.startup_draft(&space, &id));
    assert!(replay.unwrap().is_none());
    assert_eq!(f.s.sessions(f.owner).unwrap().len(), 1);
}

#[tokio::test]
async fn normalized_history_and_handoffs_preserve_task_and_provider() {
    let mut f = Fixture::new();
    f.trust();
    let id = f.s.start(f.start(Some("build"))).await.unwrap();
    f.until(|e| matches!(e, SessionEvent::TurnEnded { .. }))
        .await;
    let session = f.s.sessions(f.owner).unwrap().pop().unwrap();
    assert_eq!(session.tile.request, "build");
    assert_eq!(
        session.tile.started_at,
        f.s.record(f.owner, &id).unwrap().created_at
    );
    assert!(session
        .tile
        .tail
        .iter()
        .any(|entry| entry.text == "Fake reply"));
    let items = f.s.items(f.owner, &id, None, 10).unwrap();
    assert_eq!(items.len(), 3);
    assert!(matches!(items[0].body, ItemBody::Notice { .. }));
    let source = HandoffRef {
        session: session_id(&id).unwrap(),
        source: HandoffSource::Item {
            item: items[2].id.clone(),
        },
    };
    let chip = f.s.handoff(f.owner, source).unwrap();
    assert_eq!(chip.excerpt, "Fake reply");
    assert_eq!(chip.task, f.area.to_string());
    let c = crate::control::Caller {
        client: "fixture".into(),
        kind: zephium_ipc::control::ControlClientKindV1::Session,
        label: "Codex".into(),
        profile: f.owner.profile.to_string(),
        space: Some(f.owner.space.to_string()),
        task: Some(f.desk.1.to_string()),
        session: Some(id.clone()),
        scopes: ScopeSet::agent_session(Some(&f.desk.1.to_string())),
    };
    let proposal =
        f.s.propose_handoff(
            &c,
            crate::control::HandoffTarget::Session(id.clone()),
            "review",
            false,
        )
        .unwrap();
    assert!(f.s.needs(f.owner).iter().any(|n| n.request == proposal.0));
    assert_eq!(f.s.items(f.owner, &id, None, 10).unwrap().len(), 3);
    assert!(matches!(
        AgentActions::send(&*f.s, &c, &id, "extra"),
        Err(crate::control::Refusal::Scope)
    ));
    f.s.stop(f.owner, &id).await.unwrap();
    f.until(|e| matches!(e, SessionEvent::State(State::Stopped(_))))
        .await;
    assert_eq!(f.s.items(f.owner, &id, None, 10).unwrap().len(), 3);
}

#[tokio::test]
async fn start_intent_provisions_an_area_and_uses_the_bounded_first_line() {
    let f = Fixture::new();
    let folder = f.s.picked(f.owner, f.dir.path()).unwrap();
    f.s.trust(f.owner, &folder.grant).unwrap();
    let first = "🦀".repeat(94);
    let intent = AgentStartV1 {
        desk: None,
        at: None,
        space: f.owner.space.to_string(),
        task: None,
        folder: AgentStartFolderV1::Grant {
            grant: folder.grant,
        },
        provider: AgentProviderKindV1::Codex,
        acp_agent: None,
        model: None,
        effort: None,
        mode: "ask".into(),
        confirm_full_access: false,
        text: format!("{first}\nLater"),
        attachments: vec![],
        handoff: None,
    };
    let id =
        f.s.start_intent(f.owner, intent, || panic!("chosen folder"))
            .await
            .unwrap()
            .session;
    let row = f.s.record(f.owner, &id).unwrap();
    assert!(row
        .desk_area
        .as_deref()
        .and_then(WorkAreaId::parse)
        .is_some());
    assert_eq!(row.title, "🦀".repeat(80));
}

#[tokio::test]
async fn a_review_starts_in_the_folder_of_the_session_it_follows() {
    let f = Fixture::new();
    let folder = f.s.picked(f.owner, f.dir.path()).unwrap();
    f.s.trust(f.owner, &folder.grant).unwrap();
    let mut input = new_folder_intent(&f);
    input.task = None;
    input.folder = AgentStartFolderV1::Grant {
        grant: folder.grant,
    };
    let builder =
        f.s.start_intent(f.owner, input.clone(), || panic!("chosen folder"))
            .await
            .unwrap()
            .session;
    input.folder = AgentStartFolderV1::Session { session: new_id() };
    assert_eq!(
        f.s.start_intent(f.owner, input.clone(), || panic!("chosen folder"))
            .await,
        Err(R::NotFound)
    );
    input.folder = AgentStartFolderV1::Session {
        session: builder.clone(),
    };
    input.provider = AgentProviderKindV1::Claude;
    let reviewer =
        f.s.start_intent(f.owner, input, || panic!("chosen folder"))
            .await
            .unwrap()
            .session;
    assert_eq!(
        f.s.record(f.owner, &reviewer).unwrap().folder,
        f.s.record(f.owner, &builder).unwrap().folder
    );
}

fn new_folder_intent(f: &Fixture) -> AgentStartV1 {
    AgentStartV1 {
        desk: None,
        at: None,
        space: f.owner.space.to_string(),
        task: Some(f.area.to_string()),
        folder: AgentStartFolderV1::NewFolder,
        provider: AgentProviderKindV1::Codex,
        acp_agent: None,
        model: None,
        effort: None,
        mode: "ask".into(),
        confirm_full_access: false,
        text: "Check tomorrow".into(),
        attachments: vec![],
        handoff: None,
    }
}

#[test]
fn built_in_agents_use_their_display_names() {
    assert_eq!(label(&ProviderSel::Codex).label, "Codex");
    assert_eq!(label(&ProviderSel::Claude).label, "Claude Code");
    assert_eq!(
        label(&ProviderSel::Acp {
            preset_or_custom: "gemini".into()
        })
        .label,
        "Gemini"
    );
}

#[tokio::test]
async fn default_folder_uses_the_task_then_the_profile_and_skips_missing_paths() {
    let f = Fixture::new();
    let task = f.area.to_string();
    assert_eq!(
        f.s.default_folder(f.owner, Some(task.clone())).await,
        Ok(None)
    );
    assert!(!f.dir.path().join("Zephium").exists());
    assert_eq!(
        f.s.default_folder(f.owner, Some("../other".into())).await,
        Err(R::Invalid)
    );
    let id =
        f.s.start_intent(f.owner, new_folder_intent(&f), || {
            Some(f.dir.path().to_owned())
        })
        .await
        .unwrap()
        .session;
    let old = f.s.record(f.owner, &id).unwrap();
    let path = f
        .dir
        .path()
        .join("Zephium/Tasks/Review_ weather")
        .canonicalize()
        .unwrap();
    assert_eq!(Path::new(&old.folder), path);
    let other = f.dir.path().join("Other");
    std::fs::create_dir(&other).unwrap();
    let other = other.canonicalize().unwrap();
    let other_path = other.to_str().unwrap().to_owned();
    let stale = f.dir.path().join("Missing");
    let mut latest = old.clone();
    latest.id = new_id();
    latest.native = None;
    latest.space = SpaceId::generate().to_string();
    latest.home_task = None;
    latest.folder = other_path.clone();
    latest.last_turn_at = Some("2999-01-01T00:00:00Z".into());
    let mut missing = old.clone();
    missing.id = new_id();
    missing.native = None;
    missing.folder = stale.to_str().unwrap().into();
    missing.last_turn_at = Some("2999-01-02T00:00:00Z".into());
    f.s.store
        .agent_sessions(f.owner.profile, move |db| {
            db.insert(&latest)?;
            db.update(&latest)?;
            db.insert(&missing)?;
            db.update(&missing)?;
            Ok(())
        })
        .unwrap();

    let chosen =
        f.s.default_folder(f.owner, Some(task))
            .await
            .unwrap()
            .unwrap();
    assert_eq!(f.s.folder(f.owner, &chosen.grant).unwrap(), path);
    assert!(chosen.trusted);
    let fallback =
        f.s.default_folder(f.owner, Some(new_id()))
            .await
            .unwrap()
            .unwrap();
    assert_eq!(fallback.display, other_path);
    assert!(!fallback.trusted);
    let mut input = new_folder_intent(&f);
    input.folder = AgentStartFolderV1::Grant {
        grant: fallback.grant,
    };
    assert_eq!(
        f.s.start_intent(f.owner, input, || panic!("chosen folder"))
            .await,
        Err(R::NeedsTrust)
    );
}

#[tokio::test]
async fn failed_task_folder_creation_does_not_admit_or_provision_a_session() {
    let f = Fixture::new();
    let base = f.dir.path().join("Zephium");
    std::fs::write(&base, b"occupied").unwrap();
    let mut input = new_folder_intent(&f);
    input.task = None;
    assert_eq!(
        f.s.start_intent(f.owner, input.clone(), || Some(f.dir.path().to_owned()))
            .await,
        Err(R::CreateFolder)
    );
    input.task = Some("bad-task".into());
    assert_eq!(
        f.s.start_intent(f.owner, input, || panic!("invalid task"))
            .await,
        Err(R::Invalid)
    );
    assert!(f.s.rows(f.owner).unwrap().is_empty());
    assert_eq!(std::fs::read(&base).unwrap(), b"occupied");
}
#[derive(Default)]
struct Issuer {
    grants: Mutex<HashMap<GrantId, ScopeSet>>,
}
impl GrantIssuer for Issuer {
    fn issue(
        &self,
        request: SessionGrantRequest,
    ) -> std::result::Result<ScopedMcpEndpoint, GrantRefusal> {
        let grant = GrantId(request.session);
        self.grants
            .lock()
            .unwrap()
            .insert(grant.clone(), request.scopes);
        Ok(ScopedMcpEndpoint {
            grant,
            program: "fixture".into(),
            args: vec![],
            env: vec![],
        })
    }
    fn update(&self, id: &GrantId, scopes: ScopeSet) -> std::result::Result<(), GrantRefusal> {
        *self
            .grants
            .lock()
            .unwrap()
            .get_mut(id)
            .ok_or(GrantRefusal::Disabled)? = scopes;
        Ok(())
    }
    fn revoke(&self, id: &GrantId) {
        self.grants.lock().unwrap().remove(id);
    }
}
#[tokio::test]
async fn browser_scopes_change_live_and_only_the_person_settles_permission() {
    use zephium_control::Scope as Right;
    let issuer = Arc::new(Issuer::default());
    let mut f = Fixture::with_issuer(issuer.clone());
    f.trust();
    let mut s = f.start(None);
    s.provider = ProviderSel::Claude;
    let id = f.s.start(s).await.unwrap();
    let grant = GrantId(id.clone());
    assert!(!issuer.grants.lock().unwrap()[&grant].allows(Right::PagesRead, None));
    for on in [true, false] {
        f.s.browser_access(f.owner, &id, on).unwrap();
        let scopes = issuer.grants.lock().unwrap()[&grant].clone();
        assert_eq!(scopes.allows(Right::PagesRead, None), on);
        assert!(!scopes.allows(Right::AgentsWrite, None));
    }
    let input = serde_json::json!({"name":"file"});
    assert!(matches!(
        f.s.permission_request(&GrantId("unknown".into()), "read", &input)
            .await,
        Err(crate::control::Refusal::Unauthorized)
    ));
    let wait = f.s.permission_request(&grant, "read", &input);
    let ask = f.s.needs(f.owner).pop().unwrap();
    assert!(matches!(
        f.s.answer(f.owner, &id, &ask.request, Answer::Option("unknown".into()))
            .await,
        Err(R::Invalid)
    ));
    f.s.answer(f.owner, &id, &ask.request, Answer::Option("allow".into()))
        .await
        .unwrap();
    assert!(
        matches!(wait.await,Ok(crate::control::PermissionDecision::Allow{updated_input}) if updated_input==input)
    );
    let cancelled = f.s.permission_request(&grant, "second", &input);
    f.s.retire(f.owner.profile).await.unwrap();
    assert!(issuer.grants.lock().unwrap().is_empty());
    assert!(cancelled.await.is_err());
    assert!(f.s.needs(f.owner).is_empty());
    assert_eq!(
        f.s.record(f.owner, &id).unwrap().state,
        State::Stopped(StopReason::ProfileDeleted)
    );
    assert!(matches!(f.rx.recv().await, Some(HostEvent::Session { .. })));
}
struct Refusing(GrantRefusal);
impl GrantIssuer for Refusing {
    fn issue(
        &self,
        _: SessionGrantRequest,
    ) -> std::result::Result<ScopedMcpEndpoint, GrantRefusal> {
        Err(self.0)
    }
    fn update(&self, _: &GrantId, _: ScopeSet) -> std::result::Result<(), GrantRefusal> {
        Err(self.0)
    }
    fn revoke(&self, _: &GrantId) {}
}
#[tokio::test]
async fn a_refused_grant_says_in_words_why_the_tools_are_missing() {
    for refusal in [
        GrantRefusal::CliMissing,
        GrantRefusal::Capacity,
        GrantRefusal::Store,
    ] {
        let f = Fixture::with_issuer(Arc::new(Refusing(refusal)));
        f.trust();
        let id = f.s.start(f.start(None)).await.unwrap();
        let items = f.s.items(f.owner, &id, None, 10).unwrap();
        let ItemBody::Notice { level, text } = &items[0].body else {
            panic!("no notice for {refusal:?}");
        };
        assert_eq!(*level, Level::Warning);
        assert_eq!(text, without_tools(refusal));
        assert!(!text.contains("unavailable") && text.ends_with('.'));
    }
    let f = Fixture::with_issuer(Arc::new(Issuer::default()));
    f.trust();
    let id = f.s.start(f.start(None)).await.unwrap();
    assert!(!f
        .s
        .items(f.owner, &id, None, 10)
        .unwrap()
        .iter()
        .any(|i| matches!(i.body, ItemBody::Notice { .. })));
}
#[tokio::test]
async fn disabled_tasks_still_count_this_profiles_agent_and_control_requests() {
    use zephium_core::inbox::InboxCounts;
    let f = Fixture::with_issuer(Arc::new(Issuer::default()));
    f.trust();
    let mut start = f.start(None);
    start.provider = ProviderSel::Claude;
    let id = f.s.start(start).await.unwrap();
    let store: crate::SharedStore = f.s.store.clone();
    let sys = crate::system::ProfileSystem {
        store: &store,
        profile: f.owner.profile,
    };
    assert!(store.set_app_setting("tasks.enabled".into(), "false".into()));
    let controls = crate::control::ControlNeeds::new(|_| {});
    let card = || zephium_ipc::control::ControlConfirmV1 {
        id: new_id(),
        client_label: "Tool".into(),
        action_label: "Confirm".into(),
        detail: "Apply?".into(),
        danger: false,
        created_at: now(),
    };
    let _mine = controls.confirm(f.owner.profile, new_id(), card()).unwrap();
    let _foreign = controls
        .confirm(ProfileId::generate(), new_id(), card())
        .unwrap();
    let grant = GrantId(id);
    let input = serde_json::json!({"name":"file"});
    let _ask = f.s.permission_request(&grant, "read", &input);
    let expected = InboxCounts {
        needs_you: 2,
        ..Default::default()
    };
    assert_eq!(sys.inbox_counts(&controls, &f.s).unwrap(), expected);
    controls.expire(std::time::Instant::now() + Duration::from_secs(3600));
    assert_eq!(sys.inbox_counts(&controls, &f.s).unwrap().needs_you, 1);
}

#[tokio::test]
async fn provider_request_pauses_a_pair_and_keeps_native_option_order() {
    let mut f = Fixture::new();
    f.trust();
    let ids =
        f.s.start_pair(
            f.owner,
            f.area,
            f.dir.path().canonicalize().unwrap(),
            "00000000000000000000000001",
            "build".into(),
        )
        .await
        .unwrap();
    f.until(|e| matches!(e, SessionEvent::TurnEnded { .. }))
        .await;
    let option = |native: &str| RequestOption {
        native: native.into(),
        label: native.into(),
        kind: OptionKind::AllowOnce,
    };
    let options = vec![option("acceptWithExecpolicyAmendment"), option("cancel")];
    f.s.apply(
        &ids[0],
        SessionEvent::RequestOpened(Request {
            id: RequestId("provider-id".into()),
            item: None,
            kind: RequestKind::Permission {
                summary: "Run command".into(),
            },
            options: options.clone(),
        }),
    )
    .unwrap();
    let first =
        f.s.inbox(f.owner.profile)
            .into_iter()
            .find(|i| i.title == "Run command")
            .unwrap();
    f.s.apply(
        &ids[0],
        SessionEvent::RequestOpened(Request {
            id: RequestId("provider-id".into()),
            item: None,
            kind: RequestKind::Permission {
                summary: "Changed command".into(),
            },
            options: options.clone(),
        }),
    )
    .unwrap();
    let replacement =
        f.s.inbox(f.owner.profile)
            .into_iter()
            .find(|i| i.id == first.id)
            .unwrap();
    assert_ne!(replacement.generation, first.generation);
    assert_eq!(
        f.s.answer_generation(
            f.owner,
            &ids[0],
            "provider-id",
            Some(&first.generation),
            Answer::Option(options[0].native.clone())
        )
        .await,
        Err(R::NotFound)
    );
    let needs = f.s.needs(f.owner);
    assert!(needs.iter().any(|n| n.options == options));
    assert!(needs.iter().any(|n| n.summary == "Pair paused"));
    let tiles = f.s.sessions(f.owner).unwrap();
    let builder = &tiles
        .iter()
        .find(|session| session.tile.session == ids[0])
        .unwrap()
        .tile;
    assert_eq!(builder.requests, 2);
    assert_eq!(builder.pair_progress.as_ref().unwrap().limit, 3);
    assert!(matches!(
        f.s.pause_pair(f.owner, &ids[0], false),
        Err(R::Busy)
    ));
}

#[tokio::test]
async fn turn_handoff_bounds_excerpt_diff_and_files_at_utf8_boundaries() {
    let f = Fixture::new();
    f.trust();
    let id = f.s.start(f.start(None)).await.unwrap();
    let turn = TurnId("turn".into());
    let item = |seq, body| Item {
        id: ItemId(format!("item-{seq}")),
        turn: turn.clone(),
        seq,
        rev: 1,
        status: ItemStatus::Done,
        body,
    };
    let files = (0..80)
        .map(|i| FileDiff {
            path: format!("file-{i}"),
            kind: FileChangeKind::Update,
            diff: String::new(),
            added: 0,
            removed: 0,
        })
        .collect();
    let data = vec![
        item(
            5,
            ItemBody::Agent {
                markdown: "🦀".repeat(5000),
            },
        ),
        item(6, ItemBody::FileChange { files }),
    ];
    let key = id.clone();
    f.s.store
        .agent_sessions(f.owner.profile, move |db| db.write_items(&key, data))
        .unwrap();
    f.s.apply(
        &id,
        SessionEvent::TurnDiff {
            turn: turn.clone(),
            diff: "🦀".repeat(17000),
        },
    )
    .unwrap();
    let chip =
        f.s.handoff(
            f.owner,
            HandoffRef {
                session: session_id(&id).unwrap(),
                source: HandoffSource::Turn { turn },
            },
        )
        .unwrap();
    assert_eq!(
        (
            chip.excerpt.len(),
            chip.diff.unwrap().len(),
            chip.files.len()
        ),
        (16384, 65536, 64)
    );
}

#[tokio::test]
async fn custom_acp_registration_is_visible_without_claiming_a_successful_probe() {
    let f = Fixture::new();
    let id = new_id();
    let program = f.dir.path().join("fixture.exe");
    std::fs::write(&program, []).unwrap();
    let mut config = AgentAcpV1 {
        id: id.clone(),
        name: "Fixture ACP".into(),
        program: "relative.exe".into(),
        args: vec!["--acp".into()],
    };
    assert_eq!(f.s.add_acp(f.owner, config.clone()), Err(R::Invalid));
    config.program = program.to_str().unwrap().into();
    f.s.add_acp(f.owner, config).unwrap();
    let registration = f.s.registered_acp(f.owner, &id).unwrap();
    assert_eq!(registration.program, program);
    assert_eq!(registration.args, ["--acp"]);
    let foreign = Scope {
        profile: ProfileId::generate(),
        ..f.owner
    };
    assert!(f.s.registered_acp(foreign, &id).is_err());
    let list = f.s.providers(f.owner, false).await.unwrap();
    let p = list
        .iter()
        .find(|p| p.provider.acp_agent.as_ref() == Some(&id))
        .unwrap();
    assert_eq!(p.provider.label, "Fixture ACP");
    assert!(p.path.is_none());
    f.s.remove_acp(f.owner, id.clone()).unwrap();
    assert!(f.s.registered_acp(f.owner, &id).is_err());
    assert_eq!(f.s.remove_acp(f.owner, id), Err(R::NotFound));
}

#[tokio::test]
async fn waking_a_full_access_session_requires_fresh_person_confirmation() {
    let f = Fixture::new();
    f.trust();
    let mut start = f.start(None);
    start.mode = "full_access".into();
    start.confirm_full_access = true;
    let id = f.s.start(start).await.unwrap();
    f.s.apply(&id, SessionEvent::State(State::Ready { awake: false }))
        .unwrap();
    let message = || TurnInput {
        text: "continue".into(),
        ..Default::default()
    };
    assert_eq!(
        f.s.send(f.owner, &id, message(), false).await,
        Err(R::FullAccessConfirmationRequired)
    );
    assert_eq!(
        f.s.send(f.owner, &id, message(), true).await.unwrap(),
        SendDisposition::Started
    );
}

#[tokio::test]
async fn attachment_handles_are_scoped_and_validated_before_start() {
    let f = Fixture::new();
    let kind = AttachmentKind::Selection;
    let picked =
        f.s.attach(
            f.owner,
            kind,
            "Example".into(),
            AttachmentSource::Text("Selected text".into()),
        )
        .unwrap();
    let other = Scope {
        space: SpaceId::generate(),
        ..f.owner
    };
    assert!(matches!(
        f.s.message(other, String::new(), vec![picked.clone()], None),
        Err(R::NotFound)
    ));
    assert!(matches!(
        f.s.message(
            f.owner,
            String::new(),
            vec![picked.clone(), picked.clone()],
            None
        ),
        Err(R::Invalid)
    ));
    let mut forged = picked.clone();
    forged.0.label = "Spoof".into();
    assert!(matches!(
        f.s.message(f.owner, String::new(), vec![forged], None),
        Err(R::NotFound)
    ));
    let mut input =
        f.s.message(f.owner, "Read".into(), vec![picked], None)
            .unwrap();
    let session = session_id(&new_id()).unwrap();
    assert!(matches!(
        f.s.prepare_attachments(f.owner, &ProviderSel::Codex, &session, &mut input)
            .await,
        Err(R::PageAttachmentUnsupported)
    ));
    let _lease =
        f.s.prepare_attachments(f.owner, &ProviderSel::Claude, &session, &mut input)
            .await
            .unwrap();
    assert_eq!(input.text, "Read");
    assert_eq!(input.attachments[0].kind, AttachmentKind::Selection);
}

#[tokio::test]
async fn refused_images_release_files_and_the_full_staging_budget() {
    let f = Fixture::new();
    f.trust();
    let id = f.s.start(f.start(None)).await.unwrap();
    let sid = session_id(&id).unwrap();
    let image = f.dir.path().join("source.png");
    std::fs::write(&image, b"\x89PNG\r\n\x1a\n").unwrap();
    let source = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&image)
        .unwrap();
    source
        .set_len(zephium_agents::bounds::IMAGE as u64)
        .unwrap();
    let picked =
        f.s.attach(
            f.owner,
            AttachmentKind::Image,
            "image".into(),
            AttachmentSource::Image(Arc::new(Mutex::new(source))),
        )
        .unwrap();
    let input = TurnInput {
        text: "image".into(),
        attachments: vec![picked.0],
        handoff: None,
    };
    let dir = f.dir.path().join(f.owner.profile.to_string()).join(&id);
    for _ in 0..2 {
        assert!(f.s.send(f.owner, &id, input.clone(), false).await.is_err());
        assert_eq!(dir.read_dir().unwrap().count(), 0);
    }
    let mut full = input.clone();
    full.attachments = vec![input.attachments[0].clone(); 8];
    let leases =
        f.s.prepare_attachments(f.owner, &ProviderSel::Claude, &sid, &mut full)
            .await
            .unwrap();
    let bytes: u64 = dir
        .read_dir()
        .unwrap()
        .map(|e| e.unwrap().metadata().unwrap().len())
        .sum();
    assert_eq!(bytes, STAGED_ATTACHMENT_BYTES as u64);
    assert_eq!(f.s.attachment_budget.available_permits(), 0);
    assert!(matches!(
        f.s.prepare_attachments(f.owner, &ProviderSel::Claude, &sid, &mut input.clone())
            .await,
        Err(R::Full)
    ));
    drop(leases);
    std::fs::write(image, b"malformed").unwrap();
    assert!(matches!(
        f.s.prepare_attachments(f.owner, &ProviderSel::Claude, &sid, &mut input.clone())
            .await,
        Err(R::Invalid)
    ));
    assert_eq!(
        f.s.attachment_budget.available_permits(),
        STAGED_ATTACHMENT_BYTES
    );
    assert_eq!(dir.read_dir().unwrap().count(), 0);
}

#[tokio::test]
async fn external_provider_handoff_waits_for_a_person_and_a_trusted_folder() {
    let f = Fixture::new();
    let caller = crate::control::Caller {
        client: new_id(),
        kind: zephium_ipc::control::ControlClientKindV1::Mcp,
        label: "Editor".into(),
        profile: f.owner.profile.to_string(),
        space: Some(f.owner.space.to_string()),
        task: None,
        session: None,
        scopes: ScopeSet::command_line(true),
    };
    let proposal =
        f.s.propose_handoff(
            &caller,
            crate::control::HandoffTarget::Provider(ProviderSel::Codex),
            "Review this",
            false,
        )
        .unwrap()
        .0;
    assert_eq!(f.s.proposal_cards(f.owner.profile).len(), 1);
    assert!(f.s.sessions(f.owner).unwrap().is_empty());
    assert!(f.s.proposal_folder(f.owner, &proposal).unwrap());
    assert!(matches!(
        f.s.answer(
            f.owner,
            &proposal,
            &proposal,
            Answer::Option("allow".into())
        )
        .await,
        Err(R::Folder)
    ));
    let folder = f.s.picked(f.owner, f.dir.path()).unwrap();
    assert!(matches!(
        f.s.choose_proposal_folder(f.owner, &proposal, &folder.grant),
        Err(R::NeedsTrust)
    ));
    f.s.answer(f.owner, &proposal, &proposal, Answer::Cancel)
        .await
        .unwrap();
    assert!(f.s.proposal_cards(f.owner.profile).is_empty());
    assert!(f.s.sessions(f.owner).unwrap().is_empty());
}

#[tokio::test]
async fn task_start_requires_folder_trust_and_binds_grant_without_opening_a_desk() {
    use zephium_core::{
        areas::{AreaConnections, AreaField, FolderConnection},
        resources::{ResourceCommand, ResourceIntent, TaskField},
        tasks::{AgentProviderKind, TaskAgent, TaskOwner},
    };
    let issuer = Arc::new(Issuer::default());
    let f = Fixture::with_issuer(issuer.clone());
    let store: crate::SharedStore = f.s.store.clone();
    let sys = crate::system::ProfileSystem {
        profile: f.owner.profile,
        store: &store,
    };
    let home = f.desk.1;
    let path = f.dir.path().canonicalize().unwrap();
    let connection = ResourceId::generate();
    let settings = sys.area(f.owner.space).unwrap();
    sys.update_area(
        f.owner.space,
        settings.revision,
        vec![AreaField::Connections(AreaConnections {
            folders: vec![FolderConnection {
                id: connection,
                path: path.to_str().unwrap().into(),
                name: "Workspace".into(),
            }],
            repos: vec![],
        })],
    )
    .unwrap();
    sys.admit(
        ResourceCommand {
            version: 1,
            request_id: new_id(),
            intent: ResourceIntent::UpdateTask {
                id: home.to_string(),
                set: vec![TaskField::Owner {
                    owner: TaskOwner::Both,
                    agent: Some(TaskAgent {
                        provider: AgentProviderKind::Codex,
                        model: None,
                        acp_agent: None,
                        folder: Some(connection),
                    }),
                }],
                expect: vec![],
            },
        },
        crate::system::tasks::Authority::person(),
        &[],
    )
    .unwrap();
    let start = || f.s.start_for_task(f.owner, home, "Workspace", None);
    assert_eq!(start().await, Err(R::NeedsTrust));
    f.trust();
    *f.desk.0.lock().unwrap() = None;
    let id = start().await.unwrap();
    let row = f.s.record(f.owner, &id).unwrap();
    assert_eq!(row.home_task, Some(home.to_string()));
    assert!(row
        .desk_area
        .as_deref()
        .and_then(WorkAreaId::parse)
        .is_none());
    assert_eq!(Path::new(&row.folder), path);
    let grants = issuer.grants.lock().unwrap();
    let scopes = &grants[&GrantId(id)];
    assert!(scopes.allows(zephium_control::Scope::TasksWrite, Some(&home.to_string())));
    assert!(!scopes.allows(
        zephium_control::Scope::TasksWrite,
        Some(&f.area.to_string())
    ));
}

#[tokio::test]
async fn task_worker_picks_up_folds_confirms_and_finishes_once() {
    use crate::system::{coordinator, events, tasks::Authority, ProfileSystem};
    use zephium_core::{
        areas::{AreaConnections, AreaField, FolderConnection, RepoConnection},
        inbox::{InboxId, InboxKind},
        resources::{
            ResourceCommand, ResourceIntent, ResourceResponse, TaskField, TaskOwner, TaskState,
        },
        tasks::{AgentProviderKind, TaskAgent},
    };
    for review in [false, true] {
        let f = Fixture::new();
        let store: crate::SharedStore = f.s.store.clone();
        let sys = ProfileSystem {
            profile: f.owner.profile,
            store: &store,
        };
        let task = f.desk.1;
        let path = f.dir.path().canonicalize().unwrap();
        let folder = ResourceId::generate();
        let settings = sys.area(f.owner.space).unwrap();
        let mut rules = settings.rules;
        rules.review_finished = review;
        sys.update_area(
            f.owner.space,
            settings.revision,
            vec![
                AreaField::Rules(rules),
                AreaField::Connections(AreaConnections {
                    repos: vec![RepoConnection {
                        id: ResourceId::generate(),
                        owner: "org".into(),
                        repo: "project".into(),
                    }],
                    folders: vec![FolderConnection {
                        id: folder,
                        path: path.to_str().unwrap().into(),
                        name: "Build".into(),
                    }],
                }),
            ],
        )
        .unwrap();
        f.trust();
        sys.admit(
            ResourceCommand {
                version: 1,
                request_id: new_id(),
                intent: ResourceIntent::UpdateTask {
                    id: task.to_string(),
                    expect: vec![],
                    set: vec![TaskField::Owner {
                        owner: TaskOwner::Agent,
                        agent: Some(TaskAgent {
                            provider: AgentProviderKind::Codex,
                            acp_agent: None,
                            model: None,
                            folder: Some(folder),
                        }),
                    }],
                },
            },
            Authority::person(),
            &[],
        )
        .unwrap();
        let mut events = events::EVENTS.subscribe();
        let controls = Arc::new(crate::control::ControlNeeds::new(|_| {}));
        let (profiles, rx) = tokio::sync::watch::channel(
            vec![coordinator::WorkerProfile {
                profile: f.owner.profile,
                areas: vec![(f.owner.space, "Build".into())],
            }]
            .into(),
        );
        let (settled, mut settlement) = tokio::sync::mpsc::unbounded_channel();
        let worker = tokio::spawn(coordinator::run(
            store.clone(),
            f.s.clone(),
            controls.clone(),
            rx,
            None,
            |_, _, _| panic!("no reminder"),
            move |_, op| match op {
                coordinator::Settlement::Receipt(op) => settled.send(op).unwrap(),
                coordinator::Settlement::Operation(_) => panic!("unexpected shell operation"),
            },
        ));
        wait_for_state(&mut events, task, TaskState::Running).await;
        let id = sys.detail(&task.to_string()).unwrap().sessions[0]
            .session
            .clone();
        assert_eq!(
            f.s.sessions(f.owner)
                .unwrap()
                .into_iter()
                .find(|s| s.tile.session == id)
                .unwrap()
                .tile
                .home_task,
            Some(task)
        );
        let turn = TurnId("first".into());
        f.s.apply(
            &id,
            SessionEvent::State(State::Working { turn: turn.clone() }),
        )
        .unwrap();
        let confirm = controls
            .confirm_for_task(
                f.owner.profile,
                new_id(),
                zephium_ipc::control::ControlConfirmV1 {
                    id: new_id(),
                    client_label: "Tool".into(),
                    action_label: "Confirm".into(),
                    detail: "Apply?".into(),
                    danger: false,
                    created_at: now(),
                },
                Some((f.owner.space, task)),
            )
            .unwrap();
        wait_for_state(&mut events, task, TaskState::NeedsYou).await;
        controls.expire(std::time::Instant::now() + Duration::from_secs(3600));
        assert!(confirm.await.is_err());
        wait_for_state(&mut events, task, TaskState::Running).await;
        let repo = if review { "project" } else { "unconnected" };
        f.s.apply(&id, SessionEvent::Item(Item {
            id: ItemId("message".into()), turn: turn.clone(), seq: 8, rev: 1, status: ItemStatus::Done,
            body: ItemBody::Agent { markdown: format!("Work finished.\n\n- First follow-up\n- Second follow-up\nhttps://github.com/elsewhere/unconnected/pull/1\n[Pull request](https://github.com/org/{repo}/pull/5)") },
        })).unwrap();
        f.s.apply(
            &id,
            SessionEvent::TurnEnded {
                turn: turn.clone(),
                outcome: TurnOutcome::Completed,
            },
        )
        .unwrap();
        f.s.apply(&id, SessionEvent::State(State::Ready { awake: true }))
            .unwrap();
        wait_for_state(
            &mut events,
            task,
            if review {
                TaskState::NeedsYou
            } else {
                TaskState::Done
            },
        )
        .await;
        f.s.apply(&id, SessionEvent::State(State::Ready { awake: true }))
            .unwrap();
        let counts = sys.durable_inbox_counts().unwrap();
        assert_eq!((counts.results, counts.needs_you), (1, u32::from(review)));
        let result = sys
            .inbox_items(Some(InboxKind::Result), None, 10)
            .unwrap()
            .0
            .remove(0);
        assert!(result.detail.starts_with("Work finished."));
        assert_eq!(
            result
                .detail
                .contains("https://github.com/org/project/pull/5"),
            review
        );
        assert_eq!(
            sys.detail(&task.to_string()).unwrap().github.len(),
            usize::from(review)
        );
        assert!(result.options.iter().any(|o| o.id == "make_tasks"));
        if review {
            let item = sys
                .inbox_items(Some(InboxKind::NeedsYou), None, 10)
                .unwrap()
                .0
                .remove(0);
            let InboxId::Durable(key) = item.id else {
                panic!("durable decision")
            };
            let pending = sys.durable_answer(key, &item.generation, "accept", false);
            assert!(pending.is_ok());
            f.s.apply(&id, SessionEvent::State(State::Stopped(StopReason::Person)))
                .unwrap();
            wait_for_state(&mut events, task, TaskState::Done).await;
            assert_eq!(sys.durable_inbox_counts().unwrap().needs_you, 0);
        } else {
            let record = sys.record(&task.to_string()).unwrap();
            let cmd = ResourceCommand {
                version: 1,
                request_id: new_id(),
                intent: ResourceIntent::Trash {
                    id: record.id,
                    expected_revision: record.revision,
                },
            };
            assert!(matches!(
                sys.admit(cmd.clone(), Authority::person(), &[]).unwrap(),
                ResourceResponse::Deferred { .. }
            ));
            assert!(!sys.record(&task.to_string()).unwrap().trashed);
            f.s.apply(&id, SessionEvent::State(State::Stopped(StopReason::Person)))
                .unwrap();
            let disposition = tokio::time::timeout(Duration::from_secs(8), settlement.recv())
                .await
                .expect("the coordinator settled the trash request")
                .unwrap();
            assert_eq!(disposition.operation_id, cmd.request_id);
            assert_eq!(disposition.outcome, zephium_ipc::OperationOutcome::Applied);
            assert!(
                matches!(sys.admit(cmd,Authority::person(),&[]).unwrap(),ResourceResponse::Applied{record,..} if record.trashed)
            );
        }
        drop(profiles);
        worker.await.unwrap().unwrap();
        f.s.shutdown().await;
    }
}

async fn wait_for_state(
    events: &mut crate::system::events::Subscription,
    task: ResourceId,
    status: zephium_core::tasks::TaskState,
) {
    tokio::time::timeout(Duration::from_secs(8),async {
        loop {
            if matches!(events.recv().await,Some((_,zephium_core::tasks::SystemEvent::TaskStateChanged{task:id,to,..})) if id==task && to==status){break}
        }
    }).await.expect("worker committed the expected state");
}

#[tokio::test]
async fn task_worker_caps_concurrent_starts_and_disarms_the_queue_when_agents_turn_off() {
    use crate::system::{coordinator, events, tasks::Authority, ProfileSystem};
    use zephium_core::{
        ports::store::{SystemStoreCall, SystemStoreReply, TaskClock, TaskStoreCall},
        resources::*,
        tasks::{AgentProviderKind, SystemEvent},
    };
    let f = Fixture::new();
    let store: crate::SharedStore = f.s.store.clone();
    let sys = ProfileSystem {
        store: &store,
        profile: f.owner.profile,
    };
    let original = sys.record(&f.desk.1.to_string()).unwrap();
    let mut tasks = vec![];
    for priority in [
        TaskPriority::Low,
        TaskPriority::High,
        TaskPriority::Urgent,
        TaskPriority::Medium,
    ] {
        let mut draft = original.draft.clone();
        let ResourceContent::Task {
            owner,
            agent,
            details,
            ..
        } = &mut draft.content
        else {
            unreachable!()
        };
        *owner = TaskOwner::Agent;
        *agent = Some(TaskAgent {
            provider: AgentProviderKind::Codex,
            acp_agent: None,
            model: None,
            folder: None,
        });
        details.priority = priority;
        let cmd = ResourceCommand {
            version: 1,
            request_id: new_id(),
            intent: ResourceIntent::Create { draft },
        };
        let ResourceResponse::Applied { record, .. } =
            sys.admit(cmd, Authority::person(), &[]).unwrap()
        else {
            unreachable!()
        };
        tasks.push(ResourceId::parse(&record.id).unwrap());
    }
    let mut events = events::EVENTS.subscribe();
    let (profiles, rx) = tokio::sync::watch::channel(
        vec![coordinator::WorkerProfile {
            profile: f.owner.profile,
            areas: vec![(f.owner.space, "Home".into())],
        }]
        .into(),
    );
    let worker = tokio::spawn(coordinator::run(
        store.clone(),
        f.s.clone(),
        Arc::new(crate::control::ControlNeeds::new(|_| {})),
        rx,
        Some(f.dir.path().canonicalize().unwrap()),
        |_, _, _| {},
        |_, _| {},
    ));
    for target in [tasks[2], tasks[1], tasks[3]] {
        let started = tokio::time::timeout(Duration::from_secs(8), async {
            loop {
                if let Some((
                    _,
                    SystemEvent::TaskStateChanged {
                        task,
                        to: TaskState::Running,
                        ..
                    },
                )) = events.recv().await
                {
                    break task;
                }
            }
        })
        .await
        .expect("coordinator started a task");
        assert_eq!(started, target);
    }
    assert_eq!(f.s.coordinated_count(f.owner.profile), 3);
    let waiting = sys.detail(&tasks[0].to_string()).unwrap();
    assert!(waiting.sessions.is_empty());
    assert_eq!(waiting.row.live.unwrap().state, AgentPhase::Planning);
    assert_eq!(
        waiting.row.next_action.as_deref(),
        Some("Starts when an agent is free")
    );
    assert!(store.set_app_setting("ai.enabled".into(), "false".into()));
    assert_eq!(
        sys.detail(&tasks[0].to_string())
            .unwrap()
            .row
            .next_action
            .as_deref(),
        Some("Agents are off")
    );
    coordinator::wake();
    tokio::task::yield_now().await;
    drop(profiles);
    worker.await.unwrap().unwrap();
    assert!(matches!(
        sys.system(SystemStoreCall::Tasks(TaskStoreCall::Earliest(
            TaskClock::Pickup
        ))),
        Ok(SystemStoreReply::Earliest(None))
    ));
    f.s.shutdown().await;
}

#[tokio::test]
async fn area_trash_waits_for_the_home_session_before_disposing_any_task() {
    use crate::system::{area_stops, coordinator, events, ProfileSystem};
    use zephium_core::{areas::AreaDisposal, resources::TaskState};

    let f = Fixture::new();
    f.trust();
    let mut events = events::EVENTS.subscribe();
    let id = f.s.start(f.start(None)).await.unwrap();
    f.s.apply(
        &id,
        SessionEvent::State(State::Working {
            turn: TurnId("work".into()),
        }),
    )
    .unwrap();
    let profile = f.owner.profile;
    let area = f.owner.space;
    let store: crate::SharedStore = f.s.store.clone();
    let sys = ProfileSystem {
        store: &store,
        profile,
    };
    let (profiles, rx) = tokio::sync::watch::channel(
        vec![coordinator::WorkerProfile {
            profile,
            areas: vec![(area, "Home".into())],
        }]
        .into(),
    );
    let worker = tokio::spawn(coordinator::run(
        store.clone(),
        f.s.clone(),
        Arc::new(crate::control::ControlNeeds::new(|_| {})),
        rx,
        None,
        |_, _, _| {},
        |_, _| {},
    ));
    wait_for_state(&mut events, f.desk.1, TaskState::Running).await;
    let sessions = sys.try_dispose(area, AreaDisposal::Trash).unwrap();
    assert_eq!(sessions, [(area, id.clone())]);
    let (done, received) = tokio::sync::oneshot::channel();
    let copy = store.clone();
    assert!(area_stops::submit(area_stops::AreaStop {
        profile,
        sessions,
        operation: None,
        resume: Box::new(move || done
            .send(
                ProfileSystem {
                    store: &copy,
                    profile
                }
                .dispose(area, AreaDisposal::Trash)
            )
            .is_ok()),
    }));
    tokio::time::timeout(Duration::from_secs(8), async {
        while f.s.live_state(f.owner, &id) != Some(State::Stopping) {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the coordinator requested a stop");
    assert!(!sys.record(&f.desk.1.to_string()).unwrap().trashed);
    f.s.apply(&id, SessionEvent::State(State::Stopped(StopReason::Person)))
        .unwrap();
    tokio::time::timeout(Duration::from_secs(8), received)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert!(sys.record(&f.desk.1.to_string()).unwrap().trashed);
    drop(profiles);
    worker.await.unwrap().unwrap();
    f.s.shutdown().await;
}

#[test]
fn idle_coordinator_parks_until_an_external_wake_and_observes_retirement() {
    use crate::system::coordinator::{self, Roster, WorkerProfile};
    use std::{
        future::Future,
        sync::atomic::{AtomicUsize, Ordering},
        task::{Context, Wake, Waker},
    };

    #[derive(Default)]
    struct Wakes(AtomicUsize);
    impl Wake for Wakes {
        fn wake(self: Arc<Self>) {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
    }

    // An idle coordinator must also work on an executor without a timer driver.
    tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(async {
            let f = Fixture::new();
            let (profiles, rx) = tokio::sync::watch::channel(Arc::from([WorkerProfile {
                profile: f.owner.profile,
                areas: vec![(f.owner.space, "Home".into())],
            }]));
            let (roster, observed) = Roster::watched(rx);
            let mut worker = Box::pin(coordinator::run(
                f.s.store.clone(),
                f.s.clone(),
                Arc::new(crate::control::ControlNeeds::new(|_| {})),
                roster,
                None,
                |_, _, _| panic!("unexpected reminder"),
                |_, _| panic!("unexpected settlement"),
            ));
            let wakes = Arc::new(Wakes::default());
            let waker = Waker::from(wakes.clone());
            assert!(worker
                .as_mut()
                .poll(&mut Context::from_waker(&waker))
                .is_pending());
            assert_eq!(observed.borrow()[0].profile, f.owner.profile);
            for _ in 0..32 {
                tokio::task::yield_now().await;
            }
            assert_eq!(wakes.0.load(Ordering::Relaxed), 0);
            coordinator::wake();
            assert_eq!(wakes.0.load(Ordering::Relaxed), 1);
            profiles.send_replace(Arc::from([]));
            assert!(worker
                .as_mut()
                .poll(&mut Context::from_waker(&waker))
                .is_pending());
            assert!(observed.borrow().is_empty());
            drop(profiles);
            assert!(worker.await.is_ok());
        });
}

mod desks;
