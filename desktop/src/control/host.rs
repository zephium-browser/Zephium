use super::*;
use tokio::sync::broadcast;
use zephium_app::control::{ControlCommand, Operation, PermissionDecision, ResultValue, Services};
use zephium_control::{
    catalog::{types::Profile, Action},
    ports::{self, Caller, Execution, ProfileEvent, Resolution, Target},
    wire::{Error, Pair, PairKind, Permission},
};

pub(super) struct Host {
    pub shell: Handle,
    pub engine: Arc<zephium_engine::WebviewEngine>,
    pub app: tauri::AppHandle,
    pub agents: Arc<zephium_app::agent_sessions::AgentSessions>,
    pub services: Services,
    pub events: broadcast::Sender<ProfileEvent>,
    pub store: Arc<SqliteStore>,
    #[cfg(all(
        feature = "work-product",
        any(target_os = "macos", target_os = "windows")
    ))]
    pub browser: Arc<super::browser::Browser>,
}

fn refusal(r: Refusal) -> Error {
    match r {
        Refusal::Busy => Error::Busy,
        Refusal::Invalid => Error::Invalid,
        Refusal::NotFound => Error::NotFound,
        Refusal::Unauthorized => Error::Unauthorized,
        Refusal::Scope => Error::Scope,
        Refusal::Bound => Error::Bound,
        Refusal::ConfirmDeclined => Error::ConfirmDeclined,
        Refusal::ConfirmTimeout => Error::ConfirmTimeout,
        Refusal::Private => Error::Private,
        Refusal::ProfileClosed => Error::ProfileClosed,
        Refusal::TooLarge => Error::TooLarge,
        Refusal::Conflict => Error::Conflict,
        Refusal::Unavailable => Error::Unavailable,
    }
}

#[async_trait::async_trait]
impl ports::Pairing for Host {
    async fn decide(
        &self,
        peer_pid: u32,
        pair: &Pair,
        profile: Option<&Profile>,
    ) -> Result<ports::PairApproval, Error> {
        let shell = self.shell.clone();
        let roster = tauri::async_runtime::spawn_blocking(move || {
            shell.profiles().recv_timeout(Duration::from_secs(2))
        })
        .await
        .map_err(|_| Error::Unavailable)?
        .ok()
        .flatten()
        .ok_or(Error::ProfileClosed)?;
        if roster.private {
            return Err(Error::Private);
        }
        let current = roster.current.ok_or(Error::ProfileClosed)?;
        if profile.is_some_and(|p| p.id != current) {
            return Err(Error::ProfileClosed);
        }
        let row = roster
            .profiles
            .into_iter()
            .find(|p| p.id == current)
            .ok_or(Error::ProfileClosed)?;
        let id = ProfileId::parse(&current).ok_or(Error::Invalid)?;
        let cli = pair.kind == PairKind::Cli;
        let card = ControlPairV1 {
            id: zephium_app::agent_sessions::new_id(),
            kind: if cli {
                ControlPairKindV1::Cli
            } else {
                ControlPairKindV1::Mcp
            },
            name: pair.name.clone(),
            parent_process: tauri::async_runtime::spawn_blocking(move || {
                zephium_control::transport::parent_process_name(peer_pid)
            })
            .await
            .ok()
            .flatten(),
            presets: vec![],
        };
        let answer = self
            .services
            .needs
            .pair(id, peer_pid.to_string(), card)
            .map_err(refusal)?
            .await
            .map_err(refusal)?;
        let ControlPairAnswerV1::Allow {
            preset,
            browser_access,
            ask_start_stop,
        } = answer
        else {
            return Err(Error::ConfirmDeclined);
        };
        let browser = if cli {
            self.store
                .control_snapshot(id)
                .map_err(|_| Error::Unavailable)?
                .cli_browser_access
        } else {
            browser_access
        };
        Ok(ports::PairApproval {
            profile: Profile {
                id: current,
                name: row.name,
            },
            scopes: client_scopes(preset, browser, ask_start_stop),
        })
    }
}

#[async_trait::async_trait]
impl ports::ActionHost for Host {
    async fn resolve(&self, within: Resolution<'_>, action: &Action) -> Result<Target, Error> {
        if action.name().is_browser() {
            #[cfg(all(
                feature = "work-product",
                any(target_os = "macos", target_os = "windows")
            ))]
            {
                use zephium_control::catalog::browser::{SessionRequest, TabRequest};
                let person_grant = matches!(action, Action::BrowserSession(p) if matches!(p.request, SessionRequest::Start { space: Some(_), .. }))
                    || matches!(action, Action::BrowserTab(p) if matches!(p.request, TabRequest::Grant { .. }));
                let scope = if person_grant {
                    match ControlCommand::submit(
                        &self.shell,
                        &self.services,
                        Operation::Resolve(within.caller.clone()),
                        action.clone(),
                    )
                    .await?
                    {
                        ResultValue::Target(scope) => scope,
                        _ => return Err(Error::Unavailable),
                    }
                } else {
                    Target::default()
                };
                return self.browser.resolve(within.caller, action, scope);
            }
            #[cfg(not(all(
                feature = "work-product",
                any(target_os = "macos", target_os = "windows")
            )))]
            return Err(Error::Unavailable);
        }
        match ControlCommand::submit(
            &self.shell,
            &self.services,
            Operation::Resolve(within.caller.clone()),
            action.clone(),
        )
        .await?
        {
            ResultValue::Target(t) => {
                #[cfg(all(
                    feature = "work-product",
                    any(target_os = "macos", target_os = "windows")
                ))]
                if matches!(action, Action::PagesRead(_))
                    && within.caller.kind != ports::ClientKind::Session
                {
                    let item = t
                        .resource
                        .as_deref()
                        .and_then(zephium_core::ids::ItemId::parse)
                        .ok_or(Error::NotFound)?;
                    self.browser.personal_access(within.caller, item)?;
                }
                Ok(t)
            }
            _ => Err(Error::Unavailable),
        }
    }
    async fn confirm(&self, c: &Caller, a: &Action, t: &Target) -> Result<(), Error> {
        if rule_candidate(c, a) {
            // These decisions travel with the execution so the actor can recheck its authority.
            return Ok(());
        }
        self.confirm_person(c, a, t).await
    }
    async fn execute(
        &self,
        e: Execution,
        a: Action,
        t: Target,
    ) -> Result<serde_json::Value, Error> {
        if a.name().is_browser() {
            #[cfg(all(
                feature = "work-product",
                any(target_os = "macos", target_os = "windows")
            ))]
            return tauri::async_runtime::spawn(self.browser.clone().execute(
                self.app.clone(),
                self.engine.clone(),
                e,
                a,
                t,
            ))
            .await
            .map_err(|_| Error::Unavailable)?;
            #[cfg(not(all(
                feature = "work-product",
                any(target_os = "macos", target_os = "windows")
            )))]
            return Err(Error::Unavailable);
        }
        let caller = e.caller()?;
        let mut services = self.services.clone();
        if rule_candidate(&caller, &a) {
            let profile = ProfileId::parse(&caller.profile.id).ok_or(Error::Invalid)?;
            let store: zephium_app::SharedStore = self.store.clone();
            let (c, action, target) = (caller.clone(), a.clone(), t.clone());
            let allowed = tauri::async_runtime::spawn_blocking(move || {
                zephium_app::system::ProfileSystem {
                    profile,
                    store: &store,
                }
                .allows_control(&c, &action, &target)
            })
            .await
            .map_err(|_| Error::Unavailable)?;
            if allowed {
                services.confirmation = zephium_app::control::Confirmation::AreaRule;
            } else {
                tokio::time::timeout(
                    zephium_app::control::CONTROL_REQUEST_TIMEOUT,
                    self.confirm_person(&caller, &a, &t),
                )
                .await
                .map_err(|_| Error::ConfirmTimeout)??;
            }
        }
        if matches!(
            a,
            Action::AgentsStart(_) | Action::AgentsSend(_) | Action::AgentsStop(_)
        ) {
            let gate = zephium_app::control::Gate {
                execution: e,
                action: a,
                target: t,
                shell: self.shell.clone(),
                services,
            };
            return tauri::async_runtime::spawn(self.agents.clone().execute_control(gate))
                .await
                .map_err(|_| Error::Unavailable)?;
        }
        let value = match ControlCommand::submit(
            &self.shell,
            &services,
            Operation::Execute(e.clone(), t.clone()),
            a.clone(),
        )
        .await?
        {
            ResultValue::Result(v) => v,
            _ => return Err(Error::Unavailable),
        };
        if matches!(a, Action::ProjectsCreate(_) | Action::ProjectsUpdate(_)) {
            if let Some(profile) = ProfileId::parse(&caller.profile.id) {
                use zephium_ipc::system::SystemTopicV1::*;
                super::super::system::invalidate(&self.app, profile, &[Projects, Areas, Tasks]);
            }
        }
        if matches!(
            a,
            Action::TasksCreate(_) | Action::TasksUpdate(_) | Action::TasksDelete(_)
        ) {
            let area = t
                .task
                .clone()
                .or_else(|| value["id"].as_str().map(str::to_owned));
            if area.is_some() {
                super::event(
                    &self.app,
                    caller.profile.id.clone(),
                    Topic::Tasks,
                    "changed",
                    area,
                    None,
                    None,
                );
            }
        }
        let result = match &a {
            Action::SearchWeb(p) => {
                let home = self
                    .app
                    .try_state::<crate::home::HomeHost>()
                    .ok_or(Error::Unavailable)?;
                let map = value["map"]
                    .as_str()
                    .and_then(zephium_core::home::MapId::parse)
                    .ok_or(Error::Invalid)?;
                let search = value["search"]
                    .as_str()
                    .and_then(zephium_core::home::SearchId::parse)
                    .ok_or(Error::Invalid)?;
                let owner = zephium_app::ImportDestination {
                    profile: ProfileId::parse(&caller.profile.id).ok_or(Error::Invalid)?,
                    space: t
                        .space
                        .as_deref()
                        .and_then(zephium_core::ids::SpaceId::parse)
                        .ok_or(Error::Bound)?,
                };
                let engine =
                    serde_json::from_value(value["engine"].clone()).map_err(|_| Error::Invalid)?;
                let results = home
                    .control_results(map, search, owner, engine, p.query.as_str().into())
                    .await
                    .ok_or(Error::Unavailable)?;
                serde_json::json!({"search":value["search"],"results":results,"untrusted":true})
            }
            Action::PagesRead(p) => {
                let id = t
                    .resource
                    .as_deref()
                    .and_then(zephium_core::ids::ItemId::parse)
                    .ok_or(Error::Invalid)?;
                self.page(&caller, id, &value, p.max_chars.0 as usize)
                    .await?
            }
            _ => return Ok(value),
        };
        let live = e.caller()?;
        if live.scopes != caller.scopes
            || self
                .resolve(Resolution::for_action(&live, a.name()), &a)
                .await?
                != t
        {
            return Err(Error::Conflict);
        }
        Ok(result)
    }
    async fn permission(
        &self,
        grant: &str,
        p: Permission,
    ) -> Result<ports::PermissionAnswer, Error> {
        let value = serde_json::Value::Object(p.input);
        self.services
            .agents
            .permission_request(
                &zephium_control::grants::GrantId(grant.into()),
                p.tool_name.as_str(),
                &value,
            )
            .await
            .map(|d| match d {
                PermissionDecision::Deny => ports::PermissionAnswer::Deny,
                PermissionDecision::Allow { updated_input } => {
                    ports::PermissionAnswer::Allow { updated_input }
                }
            })
            .map_err(refusal)
    }
    fn events(&self, _: &Caller) -> broadcast::Receiver<ProfileEvent> {
        self.events.subscribe()
    }
}

fn rule_candidate(caller: &Caller, action: &Action) -> bool {
    caller.kind == ports::ClientKind::Session
        && (matches!(
            action,
            Action::TabsNavigate(_) | Action::TabsClose(_) | Action::AgentsStart(_)
        ) || matches!(action,Action::TabsOpen(p) if !p.background))
}

impl Host {
    async fn confirm_person(&self, c: &Caller, a: &Action, t: &Target) -> Result<(), Error> {
        let detail = match a {
            Action::BrowserSession(p) => {
                use zephium_control::catalog::browser::SessionRequest;
                let SessionRequest::Start {
                    local_edits,
                    ref space,
                    ..
                } = p.request
                else {
                    return Err(Error::Invalid);
                };
                if space.is_some() {
                    let client = &c.label;
                    let name = t.label.as_deref().ok_or(Error::NotFound)?;
                    let origin = t.document.as_deref().ok_or(Error::Invalid)?;
                    format!("Allow {client} to read pages on {origin} in the {name} Space for five minutes.")
                } else if local_edits {
                    "Let this client browse public pages and edit page controls in a temporary, signed-out session for five minutes.".into()
                } else {
                    "Let this client browse public pages in a temporary, signed-out session for five minutes.".into()
                }
            }
            Action::BrowserTab(_) => {
                let client = &c.label;
                let title: String = t
                    .label
                    .as_deref()
                    .ok_or(Error::NotFound)?
                    .chars()
                    .take(120)
                    .collect();
                let origin = t
                    .document
                    .as_deref()
                    .and_then(|raw| tauri::Url::parse(raw).ok())
                    .ok_or(Error::Invalid)?
                    .origin()
                    .ascii_serialization();
                format!("Allow {client} to read the current page in “{title}” on {origin} until its browser session ends.")
            }
            Action::AgentsStart(p) => format!(
                "{} · {}\n{}",
                p.provider.as_str(),
                p.folder.as_str(),
                p.text.as_str()
            ),
            Action::TabsOpen(p) => p.url.as_str().to_owned(),
            Action::TabsNavigate(p) => format!(
                "{} → {}",
                t.label.as_deref().ok_or(Error::NotFound)?,
                p.url.as_str()
            ),
            _ => t.label.clone().ok_or(Error::NotFound)?,
        };
        let card = ControlConfirmV1 {
            id: zephium_app::agent_sessions::new_id(),
            client_label: c.label.clone(),
            action_label: match a {
                Action::BrowserSession(_) => "Start browser session".into(),
                Action::BrowserTab(_) => "Read a personal tab".into(),
                Action::TasksDelete(_) => {
                    crate::menu_text::message("control_delete_task", "Delete task")
                }
                Action::NotesDelete(_) => {
                    crate::menu_text::message("control_delete_note", "Delete note")
                }
                Action::TabsOpen(_) => crate::menu_text::message("new_tab", "New tab"),
                Action::TabsClose(_) => crate::menu_text::message("close_tab", "Close tab"),
                Action::TabsNavigate(_) => {
                    crate::menu_text::message("control_navigate_tab", "Navigate tab")
                }
                Action::AgentsStart(_) => {
                    crate::menu_text::message("control_start_agent", "Start agent")
                }
                Action::AgentsStop(_) => {
                    crate::menu_text::message("control_stop_agent", "Stop agent")
                }
                _ => return Err(Error::Invalid),
            },
            detail: detail
                .chars()
                .map(|c| if c.is_control() { ' ' } else { c })
                .take(512)
                .collect(),
            danger: matches!(a, Action::BrowserSession(p) if matches!(p.request, zephium_control::catalog::browser::SessionRequest::Start { space: Some(_), .. }))
                || matches!(
                    a,
                    Action::TasksDelete(_)
                        | Action::NotesDelete(_)
                        | Action::TabsClose(_)
                        | Action::BrowserTab(_)
                ),
            created_at: registry::now_ms().to_string(),
        };
        self.services
            .needs
            .confirm_for_task(
                ProfileId::parse(&c.profile.id).ok_or(Error::Invalid)?,
                c.client.clone(),
                card,
                c.space
                    .as_deref()
                    .and_then(zephium_core::ids::SpaceId::parse)
                    .zip(
                        c.task
                            .as_deref()
                            .and_then(zephium_core::ids::ResourceId::parse),
                    ),
            )
            .map_err(refusal)?
            .await
            .map_err(refusal)
    }

    #[cfg(feature = "work-product")]
    async fn page(
        &self,
        caller: &Caller,
        id: zephium_core::ids::ItemId,
        tab: &serde_json::Value,
        max: usize,
    ) -> Result<serde_json::Value, Error> {
        use zephium_engine::page_reader::{committed_epoch, PageRole};
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        if caller.kind != ports::ClientKind::Session {
            use super::browser::{project_personal_text, read_personal};
            let grant = self.browser.personal_access(caller, id)?;
            let read = read_personal(&self.engine, id, grant.epoch()).await?;
            grant.check()?;
            let (text, truncated) = project_personal_text(&read, max);
            return Ok(serde_json::json!({
                "tab": id, "title": "", "host": tab["host"], "text": text,
                "truncated": truncated, "untrusted": true,
            }));
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        let _ = caller;
        let epoch = committed_epoch(id).ok_or(Error::Unavailable)?;
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.engine.page_read(id, epoch, move |r| {
            let _ = tx.send(r);
        });
        let read = tokio::time::timeout(Duration::from_secs(5), rx)
            .await
            .map_err(|_| Error::Unavailable)?
            .map_err(|_| Error::Unavailable)?
            .map_err(|_| Error::Unavailable)?;
        if read.epoch != epoch || committed_epoch(id) != Some(epoch) {
            return Err(Error::Conflict);
        }
        let mut chars = read
            .passages
            .iter()
            .filter(|p| !matches!(p.role, PageRole::Field(_)))
            .flat_map(|p| p.text.chars().chain(std::iter::once('\n')));
        let text: String = chars.by_ref().take(max).collect();
        Ok(
            serde_json::json!({"tab":id,"title":read.title.as_deref().or(tab["title"].as_str()).unwrap_or_default(),"host":tab["host"],"text":text,"truncated":chars.next().is_some(),"untrusted":true}),
        )
    }
    #[cfg(not(feature = "work-product"))]
    async fn page(
        &self,
        _: &Caller,
        _: zephium_core::ids::ItemId,
        _: &serde_json::Value,
        _: usize,
    ) -> Result<serde_json::Value, Error> {
        let _ = &self.engine;
        Err(Error::Unavailable)
    }
}
