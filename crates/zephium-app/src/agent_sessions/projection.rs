use super::*;

pub(super) fn excerpt(body: &ItemBody) -> &str {
    match body {
        ItemBody::User { text, .. } | ItemBody::Notice { text, .. } => text,
        ItemBody::Agent { markdown } => markdown,
        ItemBody::Reasoning { summary } => summary,
        ItemBody::Command { command, .. } => command,
        ItemBody::Tool { name, .. } => name,
        ItemBody::Search { query } => query,
        ItemBody::Subagent { label, .. } => label,
        ItemBody::FileChange { files } => files.first().map_or("", |f| f.path.as_str()),
        ItemBody::Plan { entries } => entries.first().map_or("", |e| e.text.as_str()),
    }
}
fn update_tail(tail: &mut Vec<AgentTailEntryV1>, item: &Item) {
    use AgentTailKindV1 as Kind;
    let kind = match (&item.status, &item.body) {
        (ItemStatus::Failed, _) => Kind::Error,
        (_, ItemBody::Reasoning { .. }) => Kind::Thinking,
        (_, ItemBody::Command { .. }) => Kind::Command,
        (_, ItemBody::FileChange { .. }) => Kind::Diff,
        (_, ItemBody::Plan { .. }) => Kind::Plan,
        (_, ItemBody::Search { .. } | ItemBody::Tool { .. } | ItemBody::Subagent { .. }) => {
            Kind::Tool
        }
        _ => Kind::Message,
    };
    let text = short(excerpt(&item.body), 160);
    if text.is_empty() {
        return;
    }
    let id = if item.id.0.len() <= 128 {
        item.id.0.clone()
    } else {
        use sha2::{Digest, Sha256};
        format!("{:x}", Sha256::digest(item.id.0.as_bytes()))
    };
    tail.retain(|entry| entry.id != id);
    if tail.len() == 6 {
        tail.remove(0);
    }
    tail.push(AgentTailEntryV1 {
        id,
        kind,
        text,
        at: now(),
    });
}
fn request_summary(kind: &RequestKind) -> String {
    short(
        match kind {
            RequestKind::Command { command, .. } => command,
            RequestKind::Edit { files, .. } => files.first().map_or("Edit files", String::as_str),
            RequestKind::Permission { summary } => summary,
            RequestKind::Tool { title, .. } => title,
            RequestKind::Question { questions } => {
                questions.first().map_or("Question", |q| q.text.as_str())
            }
            RequestKind::Plan { markdown } => markdown,
            RequestKind::Elicitation { message } => message,
        },
        160,
    )
}

pub(crate) fn failure(f: &Failure) -> AgentFailureV1 {
    let (message, action) = match f {
        Failure::SignedOut => ("Signed out", AgentRecoveryV1::SignIn),
        Failure::BelowFloor => ("Update the agent", AgentRecoveryV1::Update),
        Failure::FolderMissing => ("Folder missing", AgentRecoveryV1::PickFolder),
        Failure::NotInstalled => ("Agent not installed", AgentRecoveryV1::Update),
        Failure::Exited { .. } => ("Agent exited", AgentRecoveryV1::Restart),
        Failure::Protocol => ("Invalid provider response", AgentRecoveryV1::Restart),
        Failure::Overloaded => ("Agent overloaded", AgentRecoveryV1::Restart),
        Failure::UsageLimit { .. } => ("Usage limit reached", AgentRecoveryV1::Restart),
        Failure::SpawnTimeout | Failure::FirstMessageTimeout | Failure::HandshakeTimeout => {
            ("", AgentRecoveryV1::Restart)
        }
        Failure::Spawn => ("Could not start the agent", AgentRecoveryV1::Restart),
    };
    AgentFailureV1 {
        kind: f.clone(),
        message: message.into(),
        action: Some(action),
    }
}
fn set_failure_details(failure: &mut AgentFailureV1, diagnostics: SessionDiagnostics) {
    if let Some(step) = diagnostics.failed_step {
        failure.message = match diagnostics.failure_details {
            Some(stderr) => format!("{step} · {stderr}"),
            None => step.to_string(),
        };
    }
}

fn project(
    r: &Record,
    l: Option<&Live>,
    pair: Option<&pairs::Pair>,
    needs: &[AgentNeedV1],
    host: &AgentHost,
) -> AgentSessionV1 {
    let mut failure = match &r.state {
        State::Failed(f) => Some(failure(f)),
        _ => None,
    };
    let mut requests = needs.iter().filter(|n| n.session == r.id);
    let first = requests.next();
    let count = first.map_or(0, |_| 1 + requests.count());
    let attention_reason = if first.is_some() {
        Some(AgentAttentionReasonV1::Asked)
    } else {
        r.attention.clone()
    };
    let state = if first.is_some() && matches!(r.state, State::Ready { .. }) {
        State::NeedsYou { turn: None }
    } else {
        r.state.clone()
    };
    let line = if let Some(f) = &failure {
        format!("Failed: {}", f.message)
    } else if let Some(n) = first {
        format!("Asks: {}", n.summary)
    } else {
        l.map_or("", |l| l.line.as_str()).into()
    };
    if let Some(details) = &mut failure {
        if let Some(diag) = session_id(&r.id).ok().and_then(|id| host.diagnostics(&id)) {
            set_failure_details(details, diag);
        }
    }
    AgentSessionV1 {
        tile: AgentTileV1 {
            parent: None,
            home_desk: r.home_desk.clone(),
            home_task: r
                .home_task
                .as_deref()
                .and_then(zephium_core::ids::ResourceId::parse),
            started_at: r.created_at.clone(),
            request: r.request.clone(),
            tail: r.tail.clone(),
            session: r.id.clone(),
            task: r.desk_area.clone().unwrap_or_default(),
            provider: label(&from_row(r)),
            title: r.title.clone(),
            folder_name: Path::new(&r.folder)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or_default()
                .into(),
            model_label: r.model.clone().unwrap_or_default(),
            state: AgentStateV1(state),
            line: short(&line, 80),
            last_text: r.last_text.clone(),
            requests: count as u32,
            plan: l.and_then(|l| l.plan.clone()),
            changed_files: l.map_or(0, |l| l.files),
            attention: attention_reason.is_some(),
            attention_reason,
            origin: match r.origin.as_str() {
                "forked" => AgentOriginV1::Forked,
                "continued" => AgentOriginV1::Continued,
                _ => AgentOriginV1::New,
            },
            pair_progress: pair.map(pairs::Pair::progress),
            pair_role: r.pair_role.as_ref().filter(|_| pair.is_some()).map(|p| {
                if p == "builder" {
                    AgentPairRoleV1::Builder
                } else {
                    AgentPairRoleV1::Reviewer
                }
            }),
            updated_at: r.updated_at.clone(),
        },
        folder_display: r.folder.clone(),
        program_version: r.version.clone(),
        mode: r.mode.clone(),
        effort: r.effort.clone(),
        capabilities: l.map(|l| l.caps.clone()).unwrap_or_default(),
        browser_access: r.browser_access,
        failure,
    }
}

impl AgentSessions {
    pub fn sessions(&self, owner: Scope) -> Result<Vec<AgentSessionV1>> {
        self.project_sessions(owner, false)
    }

    pub(super) fn control_sessions(&self, owner: Scope) -> Result<Vec<AgentSessionV1>> {
        self.project_sessions(owner, true)
    }

    fn project_sessions(&self, owner: Scope, control: bool) -> Result<Vec<AgentSessionV1>> {
        let rows = self.rows(owner)?;
        let parents: HashMap<_, _> = rows
            .iter()
            .filter(|r| r.provider == "codex")
            .filter_map(|r| Some((r.native.as_deref()?, &r.id)))
            .collect();
        let b = self.book();
        let needs = self.pending_needs(&b, owner);
        Ok(rows
            .iter()
            .map(|r| {
                let l = b.live.get(&r.id);
                let mut s = project(
                    l.map_or(r, |l| &l.row),
                    l,
                    r.pair.as_ref().and_then(|id| b.pairs.get(id)),
                    &needs,
                    &self.host,
                );
                s.tile.home_desk.clone_from(&r.home_desk);
                s.tile.parent = r
                    .parent_native
                    .as_deref()
                    .filter(|_| r.provider == "codex")
                    .and_then(|id| parents.get(id))
                    .filter(|id| ***id != r.id)
                    .map(|id| (*id).clone());
                if control {
                    s.tile.task = r.home_task.clone().unwrap_or_default();
                }
                s
            })
            .collect())
    }
    pub fn inbox(&self, profile: ProfileId) -> Vec<zephium_core::inbox::InboxItem> {
        let b = self.book();
        let mut result = vec![];
        for live in b.live.values().filter(|l| l.owner.profile == profile) {
            let p = label(&from_row(&live.row));
            let provider = zephium_core::tasks::AgentLabel {
                kind: match p.kind {
                    AgentProviderKindV1::Codex => zephium_core::tasks::AgentProviderKind::Codex,
                    AgentProviderKindV1::Claude => zephium_core::tasks::AgentProviderKind::Claude,
                    AgentProviderKindV1::Acp => zephium_core::tasks::AgentProviderKind::Acp,
                },
                label: p.label,
                acp_agent: p.acp_agent,
            };
            let home = live.row.home_task.as_deref().and_then(ResourceId::parse);
            for (generation, need) in live.needs.iter().map(|(g, n)| (g.to_string(), n)).chain(
                b.confirms
                    .values()
                    .filter(|p| p.owner == live.owner && p.need.session == live.row.id)
                    .map(|p| (p.need.request.clone(), &p.need)),
            ) {
                result.extend(crate::system::inbox::agent_need(
                    need,
                    generation,
                    provider.clone(),
                    live.owner.space,
                    home,
                ));
            }
        }
        result
    }
    pub fn needs(&self, owner: Scope) -> Vec<AgentNeedV1> {
        self.pending_needs(&self.book(), owner)
    }
    fn pending_needs(&self, b: &Book, owner: Scope) -> Vec<AgentNeedV1> {
        b.live
            .values()
            .filter(|l| l.owner == owner)
            .flat_map(|l| l.needs.iter().map(|(_, n)| n.clone()))
            .chain(
                b.confirms
                    .values()
                    .filter(|p| p.owner == owner)
                    .map(|p| p.need.clone()),
            )
            .chain(self.pair_needs(b, owner))
            .collect()
    }
    fn flush(&self, l: &mut Live) -> Result<()> {
        if l.pending.is_empty() {
            return Ok(());
        }
        let id = l.row.id.clone();
        let items = l.pending.clone();
        saved(
            self.store
                .agent_sessions(l.owner.profile, move |db| db.write_finished(&id, &items)),
        )?;
        l.pending.clear();
        Ok(())
    }
    pub fn flush_items(&self) -> Result<()> {
        for l in self.book().live.values_mut() {
            self.flush(l)?
        }
        Ok(())
    }
    pub fn apply(&self, id: &str, event: SessionEvent) -> Result<Option<(Scope, AgentStreamV1)>> {
        if matches!(
            event,
            SessionEvent::State(State::Stopped(_) | State::Failed(_))
        ) {
            let grant = self.book().live.get_mut(id).and_then(|l| l.grant.take());
            if let Some(g) = grant {
                self.issuer.revoke(&g);
            }
        }
        let mut b = self.book();
        let Some(l) = b.live.get_mut(id) else {
            return Ok(None);
        };
        let owner = l.owner;
        let mut persist = false;
        let mut terminal = false;
        let mut pair_step = None;
        let mut link_end = None;
        let retry_link = matches!(
            &event,
            SessionEvent::State(State::Ready { .. }) | SessionEvent::RequestSettled { .. }
        );
        let changes_task = matches!(
            &event,
            SessionEvent::State(_)
                | SessionEvent::RequestOpened(_)
                | SessionEvent::RequestSettled { .. }
                | SessionEvent::TurnEnded { .. }
        );
        let stream = match event {
            SessionEvent::Delta { item, append } => {
                return Ok(Some((
                    owner,
                    AgentStreamV1::Delta {
                        item: item.0,
                        append,
                    },
                )))
            }
            SessionEvent::Started {
                native,
                parent,
                model,
                capabilities,
            } => {
                l.row.native = Some(native.0);
                l.row.parent_native = parent.map(|id| id.0);
                l.row.model = model;
                l.caps = capabilities;
                persist = true;
                None
            }
            SessionEvent::State(state) => {
                terminal = matches!(state, State::Stopped(_) | State::Failed(_));
                if terminal {
                    l.row.attention =
                        matches!(state, State::Failed(_)).then_some(AgentAttentionReasonV1::Failed);
                    self.flush(l)?;
                    l.needs.clear();
                    l.row.browser_access = false;
                    pair_step = Some(pairs::Signal::Pause);
                }
                l.row.state = state.clone();
                persist = true;
                Some(AgentStreamV1::State(AgentStateV1(state)))
            }
            SessionEvent::LinkedInput { link } => {
                l.linked_input = Some(link);
                return Ok(None);
            }
            SessionEvent::Item(mut i) => {
                if let Some(t) = &mut l.link_turn {
                    t.item(&i);
                }
                i.seq = i.seq.checked_add(l.base).ok_or(R::Invalid)?;
                update_tail(&mut l.row.tail, &i);
                if i.status == ItemStatus::Running {
                    let prefix = match i.body {
                        ItemBody::Command { .. } => "Running ",
                        ItemBody::FileChange { .. } => "Editing ",
                        _ => "",
                    };
                    l.line = short(&format!("{prefix}{}", short(excerpt(&i.body), 80)), 80);
                } else {
                    if let ItemBody::Agent { markdown } = &i.body {
                        l.row.last_text = short(markdown, 160);
                        l.result_summary = markdown
                            .trim()
                            .split("\n\n")
                            .next()
                            .unwrap_or_default()
                            .chars()
                            .filter(|c| *c != '\0')
                            .take(280)
                            .collect();
                        l.result_list = zephium_core::capture::extract_items(markdown).len() >= 2;
                        l.result_prs.clear();
                        for item in markdown
                            .split(|c: char| c.is_whitespace() || "<>()[]`".contains(c))
                            .filter_map(|word| {
                                zephium_core::github::parse(word.trim_end_matches(['.', ',', ';']))
                            })
                            .filter(|i| i.kind == zephium_core::github::GithubKind::Pull)
                        {
                            if !l.result_prs.contains(&item) {
                                l.result_prs.push(item);
                                if l.result_prs.len() == 32 {
                                    break;
                                }
                            }
                        }
                        if l.row.pair.is_some() {
                            l.final_message =
                                Some((i.turn.clone(), clipped(markdown, 160 * 1024).into()));
                        }
                    }
                    if l.pending.len() >= 32 {
                        self.flush(l)?
                    }
                    l.pending.push(saved(FinishedItem::new(i.clone()))?);
                    if l.pending.len() == 32 {
                        self.flush(l)?
                    }
                }
                if let ItemBody::Plan { entries } = &i.body {
                    l.plan = Some(AgentPlanProgressV1 {
                        done: entries
                            .iter()
                            .filter(|e| e.status == PlanStatus::Completed)
                            .count() as u32,
                        total: entries.len() as u32,
                    })
                }
                if let ItemBody::FileChange { files } = &i.body {
                    l.files = files.len() as u32
                }
                Some(AgentStreamV1::Item(item_view(i)))
            }
            SessionEvent::RequestOpened(req) => {
                let summary = request_summary(&req.kind);
                l.row.attention = Some(AgentAttentionReasonV1::Asked);
                l.needs.retain(|(_, n)| n.request != req.id.0);
                if l.needs.len() >= 64 {
                    return Err(R::Full);
                }
                l.needs.push((
                    ResourceId::generate(),
                    AgentNeedV1 {
                        session: id.into(),
                        task: l.row.home_task.clone().unwrap_or_default(),
                        request: req.id.0.clone(),
                        kind: req.kind.clone(),
                        summary,
                        options: req.options.clone(),
                        created_at: now(),
                    },
                ));
                pair_step = Some(pairs::Signal::Pause);
                Some(AgentStreamV1::Request(AgentRequestV1(req)))
            }
            SessionEvent::RequestSettled { id, .. } => {
                l.needs.retain(|(_, n)| n.request != id.0);
                Some(AgentStreamV1::Settled { request: id.0 })
            }
            SessionEvent::TurnDiff { turn, diff } => {
                l.diff = Some((turn.clone(), clipped(&diff, 65536).into()));
                Some(AgentStreamV1::Diff { turn: turn.0, diff })
            }
            SessionEvent::TurnStarted { turn } => {
                l.link_turn = Some(links::Turn::new(turn, l.linked_input.take()));
                l.line.clear();
                l.final_message = None;
                l.completed_turn = None;
                l.result_prs.clear();
                l.result_summary.clear();
                l.result_list = false;
                l.diff = None;
                l.files = 0;
                l.plan = None;
                None
            }
            SessionEvent::TurnEnded { turn, outcome } => {
                self.flush(l)?;
                l.row.last_turn_at = Some(now());
                l.line.clear();
                persist = true;
                if outcome != TurnOutcome::Completed {
                    l.link_turn = None;
                    link_end = Some(None);
                } else if l.link_turn.as_ref().is_some_and(|t| t.id == turn) {
                    link_end = Some(l.link_turn.take());
                }
                if outcome == TurnOutcome::Completed {
                    if l.settled_turn.as_ref() != Some(&turn) {
                        l.completed_turn = Some(turn.clone());
                    }
                    l.row.attention = Some(AgentAttentionReasonV1::Finished);
                    if l.row.pair.is_some() {
                        pair_step = Some(pairs::Signal::Completed {
                            message: l
                                .final_message
                                .as_ref()
                                .filter(|(t, _)| *t == turn)
                                .map(|(_, s)| s.clone())
                                .unwrap_or_default(),
                            diff: l
                                .diff
                                .as_ref()
                                .filter(|(t, _)| *t == turn)
                                .map(|(_, s)| s.clone())
                                .unwrap_or_default(),
                        })
                    }
                } else {
                    pair_step = Some(pairs::Signal::Pause)
                }
                None
            }
            SessionEvent::Usage { .. } => return Ok(None),
        };
        l.row.updated_at = now();
        if persist {
            self.save(owner, &l.row)?
        }
        let changed_home = l.row.home_task.as_deref().and_then(ResourceId::parse);
        let terminal_state = terminal.then(|| l.row.state.clone());
        let pair = l.row.pair.clone();
        if l.row.home_desk.is_some() && (terminal || link_end.is_some()) {
            l.row.home_desk = self.stored_home(owner, id)?;
        }
        if let Some(desk) = l
            .row
            .home_desk
            .as_ref()
            .filter(|_| terminal || link_end.is_some() || retry_link)
            .cloned()
        {
            if let Some(turn) = if terminal { Some(None) } else { link_end } {
                self.link_settled(&mut b, owner, id, &desk, turn)?;
            } else if retry_link {
                self.deliver_links(&mut b, owner, id)?;
            }
        }
        if let Some(home) = changed_home.filter(|_| changes_task) {
            b.task_changes.insert((owner.profile, home), terminal_state);
            crate::system::coordinator::wake();
        }
        if let (Some(pair), Some(step)) = (&pair, pair_step) {
            self.pair_signal(&mut b, pair, id, step)?;
        }
        if terminal {
            b.live.remove(id);
            if let Some(pair) = pair {
                if !b
                    .live
                    .values()
                    .any(|l| l.row.pair.as_deref() == Some(pair.as_str()))
                {
                    b.pairs.remove(&pair);
                }
            }
            b.confirms.retain(|_, p| p.need.session != id);
        }
        self.dirty(&mut b, owner, id);
        Ok(stream.map(|s| (owner, s)))
    }
    pub fn handoff(&self, owner: Scope, source: HandoffRef) -> Result<AgentHandoffChipV1> {
        let id = source.session.0.to_string();
        let r = self.record(owner, &id)?;
        let mut chip = AgentHandoffChipV1 {
            source: source.clone(),
            provider: label(&from_row(&r)),
            task: r.desk_area.unwrap_or_default(),
            folder_display: r.folder,
            excerpt: String::new(),
            diff: None,
            files: vec![],
        };
        let mut before = None;
        let mut found = false;
        for _ in 0..25 {
            let items = self.items(owner, &id, before, 100)?;
            let more = items.len() == 100;
            before = items.first().map(|i| i.seq);
            for i in items.iter().rev().filter(|i| {
                i.status == ItemStatus::Done
                    && match &source.source {
                        HandoffSource::Item { item } => i.id == *item,
                        HandoffSource::Turn { turn } => i.turn == *turn,
                    }
            }) {
                match &i.body {
                    ItemBody::Agent { markdown } => {
                        if chip.excerpt.is_empty() {
                            chip.excerpt = clipped(markdown, 16384).into()
                        }
                        found = true;
                    }
                    ItemBody::FileChange { files } => {
                        for f in files {
                            if chip.files.len() >= 64 {
                                break;
                            }
                            if !chip.files.contains(&f.path) {
                                chip.files.push(f.path.clone());
                            }
                            let diff = chip.diff.get_or_insert_default();
                            diff.push_str(clipped(&f.diff, 65536 - diff.len()));
                        }
                        found = true;
                    }
                    _ => {}
                }
            }
            if !more || found && matches!(source.source, HandoffSource::Item { .. }) {
                break;
            }
        }
        if let HandoffSource::Turn { turn } = &source.source {
            if let Some((_, d)) = self
                .book()
                .live
                .get(&id)
                .and_then(|l| l.diff.as_ref())
                .filter(|(t, _)| t == turn)
            {
                chip.diff = Some(d.clone());
                found = true
            }
        }
        if !found {
            return Err(R::NotFound);
        }
        Ok(chip)
    }
    pub fn message(
        &self,
        owner: Scope,
        text: String,
        attachments: Vec<AttachmentV1>,
        handoff: Option<HandoffRef>,
    ) -> Result<TurnInput> {
        if text.len() > 256 * 1024 || attachments.len() > 8 {
            return Err(R::Invalid);
        }
        let book = self.book();
        for (i, attachment) in attachments.iter().enumerate() {
            if attachments[..i].iter().any(|a| a.0.id == attachment.0.id) {
                return Err(R::Invalid);
            }
            if !book
                .attachments
                .iter()
                .any(|(s, t, _)| *s == owner && *t == attachment.0)
            {
                return Err(R::NotFound);
            }
        }
        drop(book);
        let text = if let Some(h) = &handoff {
            let chip = self.handoff(owner, h.clone())?;
            format!(
                "<handoff from={:?} task={:?}>\n{}\n{}\n{}\n</handoff>\n{}",
                chip.provider.label,
                chip.task,
                chip.excerpt,
                chip.diff.unwrap_or_default(),
                chip.files.join("\n"),
                text
            )
        } else {
            text
        };
        if text.len() > 256 * 1024 {
            return Err(R::Invalid);
        }
        Ok(TurnInput {
            text,
            attachments: attachments.into_iter().map(|a| a.0).collect(),
            handoff,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn details_show_the_runtime_step_and_safe_stderr_for_a_failed_session() {
        let mut details = failure(&Failure::Exited {
            code: Some(0),
            signal: None,
        });
        let mut diagnostics = SessionDiagnostics {
            failed_step: Some(SessionStep::Handshake("thread/start")),
            ..Default::default()
        };
        set_failure_details(&mut details, diagnostics.clone());
        assert_eq!(details.message, "thread/start");
        diagnostics.failure_details = Some("permission denied [redacted]".into());
        set_failure_details(&mut details, diagnostics);
        assert_eq!(
            details.message,
            "thread/start · permission denied [redacted]"
        );
        assert_eq!(details.action, Some(AgentRecoveryV1::Restart));
    }
}
