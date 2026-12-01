use super::*;
use crate::control::{self as port, AgentActions, Caller, Refusal as Deny};
use zephium_control::Scope as Right;

pub(super) struct Pending {
    pub(super) owner: Scope,
    pub(super) need: AgentNeedV1,
    action: Action,
    expires: Option<tokio::time::Instant>,
}
enum Action {
    Start(port::StartRequest, Option<String>),
    Stop(String, String),
    Send(String, String),
    ChooseFolder(ProviderSel, String),
    Permission(
        GrantId,
        tokio::sync::oneshot::Sender<port::PermissionDecision>,
        serde_json::Value,
    ),
}
impl Action {
    fn client(&self) -> Option<&str> {
        match self {
            Self::Start(_, Some(id)) | Self::Stop(_, id) => Some(id),
            _ => None,
        }
    }
}
fn permit(c: &Caller, right: Right, task: Option<&str>) -> std::result::Result<(), Deny> {
    if c.task.as_deref().is_some_and(|bound| Some(bound) != task) {
        return Err(Deny::Bound);
    }
    if !c.scopes.allows(right, task) {
        return Err(Deny::Scope);
    }
    Ok(())
}
pub(super) fn map(e: R) -> Deny {
    match e {
        R::Private => Deny::Private,
        R::Full | R::Busy => Deny::Busy,
        R::Invalid => Deny::Invalid,
        R::NotFound => Deny::NotFound,
        _ => Deny::Unavailable,
    }
}
fn summary(s: AgentSessionV1) -> port::SessionSummary {
    let t = s.tile;
    let finished = t.attention_reason == Some(AgentAttentionReasonV1::Finished)
        && matches!(t.state.0, State::Ready { .. });
    port::SessionSummary {
        id: t.session,
        task: t.task,
        provider: t.provider.kind,
        title: t.title,
        state: t.state,
        folder_name: t.folder_name,
        model: (!t.model_label.is_empty()).then_some(t.model_label),
        line: t.line,
        updated_at: t.updated_at,
        finished,
    }
}
fn choice(native: &str, label: &str, kind: OptionKind) -> RequestOption {
    RequestOption {
        native: native.into(),
        label: label.into(),
        kind,
    }
}
impl AgentSessions {
    pub async fn execute_control(
        self: Arc<Self>,
        gate: crate::control::Gate,
    ) -> std::result::Result<serde_json::Value, zephium_control::wire::Error> {
        use serde_json::json;
        use zephium_control::{
            catalog::{types::Mode, Action as A},
            wire::Error,
        };
        let caller = gate.execution.caller()?;
        let owner = Scope {
            profile: ProfileId::parse(&caller.profile.id).ok_or(Error::Bound)?,
            space: gate
                .target
                .space
                .as_deref()
                .and_then(zephium_core::ids::SpaceId::parse)
                .ok_or(Error::Bound)?,
        };
        let _lifecycle = self.lifecycle.lock().await;
        match gate.action.clone() {
            A::AgentsStart(p) => {
                let provider = match p.provider.as_str() {
                    "codex" => ProviderSel::Codex,
                    "claude" => ProviderSel::Claude,
                    s => ProviderSel::Acp {
                        preset_or_custom: s.strip_prefix("acp:").ok_or(Error::Invalid)?.into(),
                    },
                };
                let mode = match p.mode {
                    None | Some(Mode::Ask) => "ask",
                    Some(Mode::Plan) => "plan",
                    Some(Mode::ReadOnly) => "read_only",
                    Some(Mode::Edits) => "edits",
                };
                let folder =
                    admission::folder(Path::new(p.folder.as_str())).map_err(|_| Error::Invalid)?;
                let text = p.text.as_str();
                let start = Start {
                    owner,
                    area: StartSite::Control,
                    folder,
                    title: title(text, &provider),
                    provider,
                    launch: Launch::New {
                        prompt: Some(TurnInput {
                            text: text.into(),
                            ..Default::default()
                        }),
                    },
                    model: p.model.map(|v| v.as_str().into()),
                    effort: None,
                    mode: mode.into(),
                    confirm_full_access: false,
                };
                let session = self
                    .launch_checked(start, None, None, Some((gate, self.clone())), None)
                    .await
                    .map_err(LaunchFailure::control)?;
                Ok(json!({"session":session}))
            }
            A::AgentsSend(p) => {
                let id = gate.target.session.clone().ok_or(Error::NotFound)?;
                let row = self.record(owner, &id).map_err(|_| Error::NotFound)?;
                if matches!(row.state, State::Ready { awake: false }) {
                    self.preflight(
                        owner,
                        Path::new(&row.folder),
                        &from_row(&row),
                        &row.mode,
                        false,
                    )
                    .await
                    .map_err(|_| Error::Unavailable)?;
                    self.validate_home(owner, &row)
                        .await
                        .map_err(|_| Error::Bound)?;
                }
                let sessions = self.clone();
                gate.commit(Some(Box::new(move || {
                    let sent = sessions
                        .send_now(
                            owner,
                            &id,
                            TurnInput {
                                text: p.text.as_str().into(),
                                ..Default::default()
                            },
                        )
                        .map_err(|r| crate::shell::control_actions::error(map(r)))?;
                    Ok(json!({"disposition":sent}))
                })))
                .await
            }
            A::AgentsStop(_) => {
                let id = gate.target.session.clone().ok_or(Error::NotFound)?;
                let sid = session_id(&id).map_err(|_| Error::Invalid)?;
                let sessions = self.clone();
                let (finished, stopped) = tokio::sync::oneshot::channel();
                gate.commit(Some(Box::new(move || {
                    let durable = sessions.mark_stopping(owner, &id);
                    let runtime = sessions.runtime.clone();
                    runtime.spawn(async move {
                        sessions.revoke_grant(owner, &id);
                        sessions.host.stop(&sid).await;
                        let _ = finished.send(durable);
                    });
                    Ok(json!(null))
                })))
                .await?;
                stopped
                    .await
                    .map_err(|_| Error::Unavailable)?
                    .map_err(|r| crate::shell::control_actions::error(map(r)))?;
                Ok(json!({"ok":true}))
            }
            _ => Err(Error::Invalid),
        }
    }
    fn wait_control<T>(
        &self,
        future: impl Future<Output = Result<T>>,
    ) -> std::result::Result<T, Deny> {
        match tokio::runtime::Handle::try_current() {
            Ok(handle) if handle.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread => {
                tokio::task::block_in_place(|| self.runtime.block_on(future))
            }
            Ok(_) => return Err(Deny::Busy),
            Err(_) => self.runtime.block_on(future),
        }
        .map_err(map)
    }
    fn caller_scope(&self, c: &Caller) -> std::result::Result<Scope, Deny> {
        let profile = ProfileId::parse(&c.profile)
            .filter(|p| p.to_string() == c.profile)
            .ok_or(Deny::Bound)?;
        if let Some(space) = &c.space {
            let space = zephium_core::ids::SpaceId::parse(space)
                .filter(|s| s.to_string() == *space)
                .ok_or(Deny::Bound)?;
            return Ok(Scope { profile, space });
        }
        let scope = self.wait_control(self.desk.active())?;
        if scope.profile != profile {
            return Err(Deny::Bound);
        }
        Ok(scope)
    }
    fn confirm(
        &self,
        owner: Scope,
        session: String,
        task: String,
        summary: String,
        accept: &str,
        action: Action,
    ) -> std::result::Result<String, Deny> {
        let mut b = self.book();
        if b.closed || b.confirms.len() >= 64 {
            return Err(Deny::Busy);
        }
        let expires = if let Some(client) = action.client() {
            if b.confirms.values().filter(|p| p.expires.is_some()).count() >= 16
                || b.confirms
                    .values()
                    .filter(|p| p.action.client() == Some(client))
                    .count()
                    >= 2
            {
                return Err(Deny::Busy);
            }
            Some(tokio::time::Instant::now() + Duration::from_secs(120))
        } else {
            None
        };
        if let Action::Permission(grant, ..) = &action {
            if !b
                .live
                .get(&session)
                .is_some_and(|l| l.owner == owner && l.grant.as_ref() == Some(grant))
            {
                return Err(Deny::Unauthorized);
            }
        }
        let id = new_id();
        let session = if session.is_empty() {
            id.clone()
        } else {
            session
        };
        let need = AgentNeedV1 {
            session: session.clone(),
            task,
            request: id.clone(),
            kind: RequestKind::Permission {
                summary: summary.clone(),
            },
            summary,
            created_at: now(),
            options: vec![
                choice("allow", accept, OptionKind::AllowOnce),
                choice("deny", "Dismiss", OptionKind::Deny),
            ],
        };
        if let Some(pair) = b.live.get(&session).and_then(|l| l.row.pair.clone()) {
            self.pair_signal(&mut b, &pair, &session, pairs::Signal::Pause)
                .map_err(map)?;
        }
        b.confirms.insert(
            id.clone(),
            Pending {
                owner,
                need,
                expires,
                action,
            },
        );
        self.dirty(&mut b, owner, &session);
        Ok(id)
    }
    pub fn proposal_cards(
        &self,
        profile: ProfileId,
    ) -> Vec<zephium_ipc::control::ControlConfirmV1> {
        self.book()
            .confirms
            .values()
            .filter(|p| {
                p.owner.profile == profile
                    && p.need.session == p.need.request
                    && matches!(p.action, Action::ChooseFolder(..) | Action::Send(..))
            })
            .map(|p| zephium_ipc::control::ControlConfirmV1 {
                id: format!("proposal:{}", p.need.request),
                client_label: String::new(),
                action_label: if matches!(p.action, Action::ChooseFolder(..)) {
                    "agents.handoff.folder"
                } else {
                    "agents.handoff"
                }
                .into(),
                detail: p.need.summary.clone(),
                danger: false,
                created_at: p.need.created_at.clone(),
            })
            .collect()
    }
    pub fn proposal_folder(&self, owner: Scope, id: &str) -> Result<bool> {
        let b = self.book();
        let p = b
            .confirms
            .get(id)
            .filter(|p| p.owner == owner && p.need.session == p.need.request)
            .ok_or(R::NotFound)?;
        Ok(matches!(p.action, Action::ChooseFolder(..)))
    }
    pub fn choose_proposal_folder(&self, owner: Scope, id: &str, grant: &str) -> Result<()> {
        let folder = self.folder(owner, grant)?;
        if !self.trusted(owner, &folder)? {
            return Err(R::NeedsTrust);
        }
        let mut b = self.book();
        let p = b
            .confirms
            .get_mut(id)
            .filter(|p| p.owner == owner && p.need.session == p.need.request)
            .ok_or(R::NotFound)?;
        let Action::ChooseFolder(provider, text) = &p.action else {
            return Err(R::Invalid);
        };
        p.action = Action::Start(
            port::StartRequest {
                provider: provider.clone(),
                folder,
                task: None,
                text: text.clone(),
                mode: None,
                model: None,
            },
            None,
        );
        Ok(())
    }
    pub fn next_confirm_expiry(&self) -> Option<tokio::time::Instant> {
        self.book()
            .confirms
            .values()
            .filter_map(|p| p.expires)
            .min()
    }
    pub fn expire_confirms(&self) {
        let at = tokio::time::Instant::now();
        let mut b = self.book();
        let removed = b
            .confirms
            .extract_if(|_, p| p.expires.is_some_and(|e| e <= at))
            .map(|(_, p)| (p.owner, p.need.session))
            .collect::<Vec<_>>();
        for (owner, id) in removed {
            let _ = self.deliver_links(&mut b, owner, &id);
            self.dirty(&mut b, owner, &id);
        }
    }
    pub async fn answer(
        &self,
        owner: Scope,
        id: &str,
        request: &str,
        answer: Answer,
    ) -> Result<()> {
        self.answer_generation(owner, id, request, None, answer)
            .await
    }

    pub(crate) async fn answer_generation(
        &self,
        owner: Scope,
        id: &str,
        request: &str,
        generation: Option<&str>,
        answer: Answer,
    ) -> Result<()> {
        self.expire_confirms();
        let pending = {
            let mut b = self.book();
            if let Some(p) = b.confirms.get(request) {
                if p.owner != owner
                    || p.need.session != id
                    || generation.is_some_and(|g| g != request)
                {
                    return Err(R::NotFound);
                }
                if matches!(p.action, Action::ChooseFolder(..))
                    && matches!(&answer,Answer::Option(a) if a=="allow")
                {
                    return Err(R::Folder);
                }
                if !matches!(&answer, Answer::Cancel)
                    && !matches!(&answer,Answer::Option(a) if a=="allow" || a=="deny")
                {
                    return Err(R::Invalid);
                }
                self.dirty(&mut b, owner, id);
                b.confirms.remove(request)
            } else {
                None
            }
        };
        if let Some(p) = pending {
            let accepted = matches!(answer,Answer::Option(s) if s=="allow");
            match p.action {
                Action::Permission(_, done, input) => {
                    let _ = done.send(if accepted {
                        port::PermissionDecision::Allow {
                            updated_input: input,
                        }
                    } else {
                        port::PermissionDecision::Deny
                    });
                }
                Action::Send(target, text) if accepted => {
                    self.send(
                        owner,
                        &target,
                        TurnInput {
                            text,
                            ..Default::default()
                        },
                        false,
                    )
                    .await?;
                }
                Action::Stop(target, _) if accepted => self.stop(owner, &target).await?,
                Action::Start(start, _) if accepted => {
                    let mode = match start.mode {
                        Some(port::StartMode::ReadOnly) => "read_only",
                        Some(port::StartMode::Plan) => "plan",
                        Some(port::StartMode::Edits) => "edits",
                        _ => "ask",
                    };
                    self.preflight(owner, &start.folder, &start.provider, mode, false)
                        .await?;
                    let title = short(start.text.lines().next().unwrap_or("Session"), 80);
                    let _gate = self.lifecycle.lock().await;
                    let area = match start.task.as_deref() {
                        Some(id) => {
                            let home = ResourceId::parse(id).ok_or(R::Invalid)?;
                            self.task_record(owner, home)?;
                            StartSite::Task(home)
                        }
                        None => {
                            StartSite::Desk(self.desk.area(owner, None, None, &title).await?, None)
                        }
                    };
                    self.launch(
                        Start {
                            owner,
                            area,
                            folder: start.folder,
                            provider: start.provider,
                            launch: Launch::New {
                                prompt: Some(TurnInput {
                                    text: start.text,
                                    ..Default::default()
                                }),
                            },
                            title,
                            model: start.model,
                            effort: None,
                            mode: mode.into(),
                            confirm_full_access: false,
                        },
                        None,
                        None,
                    )
                    .await?;
                }
                _ => {}
            }
            return self.deliver_links(&mut self.book(), owner, id);
        }
        let mut b = self.book();
        let l = b
            .live
            .get_mut(id)
            .filter(|l| l.owner == owner)
            .ok_or(R::NotFound)?;
        let (current, n) = l
            .needs
            .iter()
            .find(|(_, n)| n.request == request)
            .ok_or(R::NotFound)?;
        if generation.is_some_and(|g| ResourceId::parse(g) != Some(*current)) {
            return Err(R::NotFound);
        }
        match &answer {
            Answer::Option(opt) if !n.options.iter().any(|a| a.native == *opt) => {
                return Err(R::Invalid)
            }
            Answer::Answers(answers) if !matches!(&n.kind,RequestKind::Question{questions} if answers.len()==questions.len()) => {
                return Err(R::Invalid)
            }
            _ => {}
        }
        self.host
            .answer(&session_id(id)?, &RequestId(request.into()), answer)
            .map_err(refusal)?;
        l.row.attention = None;
        self.dirty(&mut b, owner, id);
        Ok(())
    }
}
impl AgentActions for AgentSessions {
    fn inbox(&self, c: &Caller) -> std::result::Result<Vec<zephium_core::inbox::InboxItem>, Deny> {
        permit(c, Right::NeedsRead, c.task.as_deref())?;
        let profile = ProfileId::parse(&c.profile).ok_or(Deny::Bound)?;
        let mut items = self.inbox(profile);
        items.retain(|i| {
            c.task
                .as_deref()
                .is_none_or(|id| i.task.is_some_and(|t| t.to_string() == id))
                && c.space
                    .as_deref()
                    .is_none_or(|id| i.area.is_some_and(|a| a.to_string() == id))
        });
        Ok(items)
    }
    fn needs(&self, c: &Caller) -> std::result::Result<Vec<AgentNeedV1>, Deny> {
        permit(c, Right::NeedsRead, c.task.as_deref())?;
        Ok(self
            .needs(self.caller_scope(c)?)
            .into_iter()
            .filter(|n| c.task.as_ref().is_none_or(|t| t == &n.task))
            .collect())
    }
    fn list(
        &self,
        c: &Caller,
        task: Option<&str>,
    ) -> std::result::Result<Vec<port::SessionSummary>, Deny> {
        let filter = task.or(c.task.as_deref());
        permit(c, Right::AgentsRead, filter)?;
        Ok(self
            .control_sessions(self.caller_scope(c)?)
            .map_err(map)?
            .into_iter()
            .filter(|s| filter.is_none_or(|t| t == s.tile.task))
            .map(summary)
            .collect())
    }
    fn read(
        &self,
        c: &Caller,
        id: &str,
        last: usize,
    ) -> std::result::Result<port::SessionDetail, Deny> {
        if last > 50 {
            return Err(Deny::TooLarge);
        }
        let owner = self.caller_scope(c)?;
        let r = self.record(owner, id).map_err(map)?;
        permit(c, Right::AgentsRead, r.home_task.as_deref())?;
        let s = self
            .control_sessions(owner)
            .map_err(map)?
            .into_iter()
            .find(|s| s.tile.session == id)
            .ok_or(Deny::NotFound)?;
        let items = if last == 0 {
            vec![]
        } else {
            self.items(owner, id, None, last).map_err(map)?
        };
        Ok(port::SessionDetail {
            session: summary(s),
            items: items
                .into_iter()
                .map(|i| {
                    let kind = match i.body {
                        ItemBody::User { .. } => "user",
                        ItemBody::Agent { .. } => "agent",
                        ItemBody::Reasoning { .. } => "reasoning",
                        ItemBody::Command { .. } => "command",
                        ItemBody::FileChange { .. } => "file_change",
                        ItemBody::Tool { .. } => "tool",
                        ItemBody::Search { .. } => "search",
                        ItemBody::Plan { .. } => "plan",
                        ItemBody::Subagent { .. } => "subagent",
                        ItemBody::Notice { .. } => "notice",
                    };
                    port::SessionItem {
                        kind: kind.into(),
                        text: clipped(projection::excerpt(&i.body), 4096).into(),
                        status: i.status,
                    }
                })
                .collect(),
        })
    }
    fn send(
        &self,
        c: &Caller,
        id: &str,
        text: &str,
    ) -> std::result::Result<port::SendOutcome, Deny> {
        if text.len() > 16384 {
            return Err(Deny::TooLarge);
        }
        let owner = self.caller_scope(c)?;
        let r = self.record(owner, id).map_err(map)?;
        permit(c, Right::AgentsWrite, r.home_task.as_deref())?;
        let input = TurnInput {
            text: text.into(),
            ..Default::default()
        };
        let disposition = if matches!(r.state, State::Ready { awake: false }) {
            self.wait_control(self.send(owner, id, input, false))?
        } else {
            self.send_now(owner, id, input).map_err(map)?
        };
        Ok(port::SendOutcome { disposition })
    }
    fn propose_handoff(
        &self,
        c: &Caller,
        to: port::HandoffTarget,
        text: &str,
        include_diff: bool,
    ) -> std::result::Result<port::ProposalId, Deny> {
        if text.len() > 16384 {
            return Err(Deny::TooLarge);
        }
        let owner = self.caller_scope(c)?;
        let source = c.session.as_deref();
        let row = source
            .map(|s| self.record(owner, s))
            .transpose()
            .map_err(map)?;
        let task = row
            .as_ref()
            .and_then(|r| r.home_task.as_deref())
            .or(c.task.as_deref());
        permit(c, Right::AgentsHandoff, task)?;
        let mut text = text.to_string();
        if include_diff {
            let b = self.book();
            if let Some((_, diff)) = source
                .and_then(|s| b.live.get(s))
                .and_then(|l| l.diff.as_ref())
            {
                text.push('\n');
                text.push_str(clipped(diff, 65536));
            }
        }
        let (target, folder, action) = match to {
            port::HandoffTarget::Session(id) => {
                let dest = self.record(owner, &id).map_err(map)?;
                permit(c, Right::AgentsHandoff, dest.home_task.as_deref())?;
                (dest.title, dest.folder, Action::Send(id, text.clone()))
            }
            port::HandoffTarget::Provider(provider) => {
                let Some(row) = row.as_ref() else {
                    if c.task.is_some() {
                        return Err(Deny::Bound);
                    }
                    let summary = format!(
                        "{} → {}\n{}",
                        clipped(&c.label, 256),
                        label(&provider).label,
                        clipped(&text, 16384)
                    );
                    return self
                        .confirm(
                            owner,
                            String::new(),
                            String::new(),
                            summary,
                            "Send",
                            Action::ChooseFolder(provider, text),
                        )
                        .map(port::ProposalId);
                };
                (
                    label(&provider).label,
                    row.folder.clone(),
                    Action::Start(
                        port::StartRequest {
                            provider,
                            folder: row.folder.clone().into(),
                            task: Some(row.home_task.clone().ok_or(Deny::NotFound)?),
                            text: text.clone(),
                            mode: None,
                            model: None,
                        },
                        None,
                    ),
                )
            }
        };
        let session = source.unwrap_or_default().to_owned();
        self.confirm(
            owner,
            session,
            task.unwrap_or_default().into(),
            format!(
                "{} wants to send this to {target}\n{folder}\n{}",
                clipped(&c.label, 256),
                clipped(&text, 16384)
            ),
            "Send",
            action,
        )
        .map(port::ProposalId)
    }
    fn request_start(
        &self,
        c: &Caller,
        s: port::StartRequest,
    ) -> std::result::Result<port::ConfirmTicket, Deny> {
        permit(c, Right::Act, s.task.as_deref())?;
        permit(c, Right::AgentsLifecycle, s.task.as_deref())?;
        if s.text.len() > 16384 || s.model.as_ref().is_some_and(|m| m.len() > 256) {
            return Err(Deny::TooLarge);
        }
        let folder = admission::folder(&s.folder).map_err(map)?;
        let summary = format!(
            "Start {} in {}?\n{}",
            label(&s.provider).label,
            folder.display(),
            s.text
        );
        self.confirm(
            self.caller_scope(c)?,
            String::new(),
            s.task.clone().unwrap_or_default(),
            summary,
            "Start",
            Action::Start(port::StartRequest { folder, ..s }, Some(c.client.clone())),
        )
        .map(port::ConfirmTicket)
    }
    fn request_stop(&self, c: &Caller, id: &str) -> std::result::Result<port::ConfirmTicket, Deny> {
        let owner = self.caller_scope(c)?;
        let r = self.record(owner, id).map_err(map)?;
        permit(c, Right::Act, r.home_task.as_deref())?;
        permit(c, Right::AgentsLifecycle, r.home_task.as_deref())?;
        self.confirm(
            owner,
            id.into(),
            r.home_task.unwrap_or_default(),
            format!("Stop {}?", r.title),
            "Stop",
            Action::Stop(id.into(), c.client.clone()),
        )
        .map(port::ConfirmTicket)
    }
    fn permission_request(
        &self,
        grant: &GrantId,
        tool: &str,
        input: &serde_json::Value,
    ) -> port::PermissionWait {
        let result = (|| {
            let mut buffer = [0; 16384];
            let mut json = std::io::Cursor::new(buffer.as_mut_slice());
            if tool.len() > 256 || serde_json::to_writer(&mut json, input).is_err() {
                return Err(Deny::TooLarge);
            }
            let (owner, id, task) = {
                let b = self.book();
                let l = b
                    .live
                    .values()
                    .find(|l| l.grant.as_ref() == Some(grant) && l.row.provider == "claude")
                    .ok_or(Deny::Unauthorized)?;
                (
                    l.owner,
                    l.row.id.clone(),
                    l.row.home_task.clone().unwrap_or_default(),
                )
            };
            let (tx, rx) = tokio::sync::oneshot::channel();
            self.confirm(
                owner,
                id,
                task,
                format!("Allow {tool}?\n{input}"),
                "Allow",
                Action::Permission(grant.clone(), tx, input.clone()),
            )?;
            Ok(rx)
        })();
        Box::pin(async move { result?.await.map_err(|_| Deny::ProfileClosed) })
    }
}
