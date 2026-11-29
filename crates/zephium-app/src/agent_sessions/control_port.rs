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
fn map(e: R) -> Deny {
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
        self.expire_confirms();
        let pending = {
            let mut b = self.book();
            if let Some(p) = b.confirms.get(request) {
                if p.owner != owner || p.need.session != id {
                    return Err(R::NotFound);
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
                    let area = self.desk.area(owner, start.task.as_deref(), &title).await?;
                    self.start(Start {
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
                    })
                    .await?;
                }
                _ => {}
            }
            return Ok(());
        }
        let mut b = self.book();
        let l = b
            .live
            .get_mut(id)
            .filter(|l| l.owner == owner)
            .ok_or(R::NotFound)?;
        let n = l
            .needs
            .iter()
            .find(|n| n.request == request)
            .ok_or(R::NotFound)?;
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
    fn list(
        &self,
        c: &Caller,
        task: Option<&str>,
    ) -> std::result::Result<Vec<port::SessionSummary>, Deny> {
        let filter = task.or(c.task.as_deref());
        permit(c, Right::AgentsRead, filter)?;
        Ok(self
            .sessions(self.caller_scope(c)?)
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
        permit(c, Right::AgentsRead, Some(&r.task))?;
        let s = self
            .sessions(owner)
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
        permit(c, Right::AgentsWrite, Some(&r.task))?;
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
        let task = row.as_ref().map(|r| r.task.as_str()).or(c.task.as_deref());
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
                (dest.title, dest.folder, Action::Send(id, text.clone()))
            }
            port::HandoffTarget::Provider(provider) => {
                let row = row.as_ref().ok_or(Deny::Bound)?;
                (
                    label(&provider).label,
                    row.folder.clone(),
                    Action::Start(
                        port::StartRequest {
                            provider,
                            folder: row.folder.clone().into(),
                            task: Some(row.task.clone()),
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
        permit(c, Right::AgentsWrite, s.task.as_deref())?;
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
        permit(c, Right::Act, Some(&r.task))?;
        permit(c, Right::AgentsWrite, Some(&r.task))?;
        self.confirm(
            owner,
            id.into(),
            r.task,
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
                (l.owner, l.row.id.clone(), l.row.task.clone())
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
