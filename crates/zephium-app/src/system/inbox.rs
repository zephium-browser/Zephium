use super::*;
use zephium_core::{
    ids::ResourceId,
    inbox::*,
    ports::store::{InboxClose, SystemStoreCall as Call, SystemStoreReply as Reply},
    tasks::{AgentLabel, TaskRow},
};
use zephium_ipc::{agent_session::AgentNeedV1, system::InboxErrorV1 as Error};

pub(crate) fn option(
    id: &str,
    label: OptionLabel,
    tone: Tone,
    class: AnswerClass,
    effect: InboxEffect,
) -> InboxOption {
    InboxOption {
        id: id.into(),
        label,
        tone,
        class,
        once: true,
        effect,
    }
}
pub fn agent_need(
    need: &AgentNeedV1,
    generation: String,
    provider: AgentLabel,
    area: zephium_core::ids::SpaceId,
    task: Option<ResourceId>,
) -> Option<InboxItem> {
    use zephium_agents::{OptionKind::*, RequestKind};
    let options = need
        .options
        .iter()
        .take(6)
        .map(|o| {
            let (class, label) = if matches!(need.kind, RequestKind::Question { .. }) {
                (
                    AnswerClass::Neutral,
                    OptionLabel::Text(o.label.chars().take(200).collect()),
                )
            } else {
                match o.kind {
                    AllowOnce => (AnswerClass::Affirm, OptionLabel::Allow),
                    AllowSession | AllowAlways => (AnswerClass::Affirm, OptionLabel::AllowAlways),
                    Deny | DenyAndStop | Cancel => (AnswerClass::Negate, OptionLabel::Deny),
                }
            };
            let mut answer = option(
                &o.native,
                label,
                Tone::Neutral,
                class,
                InboxEffect::AgentAnswer {
                    session: need.session.clone(),
                    request: need.request.clone(),
                    native: o.native.clone(),
                },
            );
            answer.once = !matches!(o.kind, AllowSession | AllowAlways);
            answer
        })
        .collect();
    let detail = match &need.kind {
        RequestKind::Command { command, .. } => {
            command.lines().take(3).collect::<Vec<_>>().join("\n")
        }
        RequestKind::Edit { files, .. } => format!("{} files", files.len()),
        _ => need.summary.clone(),
    };
    let item = InboxItem {
        id: InboxId::Live(format!("agent:{}:{}", need.session, need.request)),
        generation,
        body: InboxDraft {
            kind: InboxKind::NeedsYou,
            source: InboxSource::Agent {
                session: need.session.clone(),
                provider,
            },
            title: need.summary.chars().take(200).collect(),
            detail: detail.chars().take(1000).collect(),
            task,
            area: Some(area),
            untrusted: true,
            danger: false,
            options,
            reason: None,
            area_name: None,
            task_title: None,
            recommendation: None,
            group: Some(GroupKey::Session {
                session: need.session.clone(),
            }),
            created_at: need
                .created_at
                .parse::<jiff::Timestamp>()
                .ok()?
                .as_millisecond(),
            expires_at: None,
        },
    };
    item.validate().then_some(item)
}

pub fn capture(row: TaskRow) -> InboxItem {
    let task = row.id;
    InboxItem {
        id: InboxId::Task(task),
        generation: row.revision,
        body: InboxDraft {
            kind: InboxKind::Capture,
            source: InboxSource::You,
            area: None,
            area_name: None,
            task: Some(task),
            task_title: Some(row.title.clone()),
            title: row.title.chars().take(200).collect(),
            detail: String::new(),
            untrusted: false,
            danger: false,
            options: vec![option(
                "dismiss",
                OptionLabel::Dismiss,
                Tone::Neutral,
                AnswerClass::Negate,
                InboxEffect::Dismiss,
            )],
            reason: None,
            recommendation: None,
            group: None,
            created_at: row.updated_at.parse().unwrap_or_default(),
            expires_at: None,
        },
    }
}
impl ProfileSystem<'_> {
    pub fn inbox_items(
        &self,
        section: Option<InboxKind>,
        after: Option<String>,
        limit: u16,
    ) -> Result<(Vec<InboxItem>, Option<String>), ResourceError> {
        match self.system(Call::InboxPage {
            section,
            after,
            limit,
        })? {
            Reply::InboxPage { items, next } => Ok((items, next)),
            _ => Err(ResourceError::Unavailable),
        }
    }
    pub fn inbox_counts(
        &self,
        controls: &crate::control::ControlNeeds,
        agents: &crate::agent_sessions::AgentSessions,
    ) -> Result<InboxCounts, ResourceError> {
        self.inbox_counts_with_live(
            controls.inbox(self.profile).len() + agents.inbox(self.profile).len(),
        )
    }

    fn inbox_counts_with_live(&self, live: usize) -> Result<InboxCounts, ResourceError> {
        let mut counts = self.durable_inbox_counts()?;
        counts.needs_you = counts
            .needs_you
            .saturating_add(u32::try_from(live).unwrap_or(u32::MAX));
        Ok(counts)
    }

    pub(crate) fn durable_inbox_counts(&self) -> Result<InboxCounts, ResourceError> {
        if !self.tasks_enabled() {
            return Ok(InboxCounts::default());
        }
        match self.system(Call::InboxCounts)? {
            Reply::InboxCounts(counts) => Ok(counts),
            _ => Err(ResourceError::Unavailable),
        }
    }
    pub fn durable_answer(
        &self,
        id: ResourceId,
        generation: &str,
        option: &str,
        batch: bool,
    ) -> Result<(), Error> {
        self.apply_task_answer(id, generation, option, batch)
            .map(|_| ())
    }

    pub(super) fn apply_task_answer(
        &self,
        id: ResourceId,
        generation: &str,
        option: &str,
        batch: bool,
    ) -> Result<Option<String>, Error> {
        if !self.tasks_enabled() {
            return Err(Error::NotFound);
        }
        let Reply::InboxItem(item) = self.system(Call::GetInbox { id }).map_err(inbox_error)?
        else {
            return Err(Error::Unavailable);
        };
        let effect = if batch {
            batch::resolve(&item, generation, option, now())?
        } else {
            &item.option(generation, option, now())?.effect
        };
        let state = match effect {
            InboxEffect::AcceptResult => InboxClose::Answered,
            InboxEffect::Dismiss => InboxClose::Dismissed,
            InboxEffect::Reply { .. }
            | InboxEffect::OpenSettings { .. }
            | InboxEffect::MakeTasks
            | InboxEffect::ReviewOnGithub { .. }
                if !batch =>
            {
                return Ok(None)
            }
            InboxEffect::MakeTaskFromUpdate | InboxEffect::LinkUpdateTo { .. } => {
                self.apply_update(&item, id, effect, option, None)?;
                return Ok(None);
            }
            InboxEffect::TaskDone { task }
            | InboxEffect::TaskTakeBack { task }
            | InboxEffect::RestartAgent { task }
            | InboxEffect::ResumeAgent { task, .. }
            | InboxEffect::TrustFolderAndStart { task, .. } => {
                use zephium_core::{
                    ports::store::{TaskAnswer, TaskCommit},
                    resources::*,
                    tasks::{
                        reducer::{TaskChange, TaskEffect},
                        SystemEvent,
                    },
                };
                let r = self.record(&task.to_string()).map_err(inbox_error)?;
                let restart = matches!(
                    effect,
                    InboxEffect::ResumeAgent { .. }
                        | InboxEffect::RestartAgent { .. }
                        | InboxEffect::TrustFolderAndStart { .. }
                );
                if restart && !self.agents_enabled() {
                    return Err(Error::Unavailable);
                }
                let mut set = vec![
                    TaskField::Status {
                        value: if matches!(effect, InboxEffect::TaskDone { .. }) {
                            TaskState::Done
                        } else {
                            TaskState::Ready
                        },
                    },
                    TaskField::Next { text: None },
                ];
                if matches!(effect, InboxEffect::TaskTakeBack { .. }) {
                    set.push(TaskField::Owner {
                        owner: TaskOwner::You,
                        agent: None,
                    });
                }
                let index = item
                    .options
                    .iter()
                    .position(|o| o.id == option)
                    .ok_or(Error::Invalid)?;
                let command = ResourceCommand {
                    version: 1,
                    request_id: format!("{id}-{generation}-{index}"),
                    intent: ResourceIntent::UpdateTask {
                        id: task.to_string(),
                        set: set.clone(),
                        expect: vec![],
                    },
                };
                let mut out = self
                    .reduce(
                        *task,
                        r.draft,
                        TaskChange::Fields {
                            set,
                            expect: vec![],
                        },
                        super::tasks::Authority::person(),
                        true,
                    )
                    .map_err(inbox_error)?;
                if restart {
                    out.effects.push(TaskEffect::StartSession);
                }
                let choice = item
                    .options
                    .iter()
                    .find(|o| o.id == option)
                    .ok_or(Error::Invalid)?;
                out.activity.push(ActivityEntry {
                    at: now(),
                    actor: ActivityActor::You,
                    kind: ActivityKind::Answered {
                        item_title: item.title.clone(),
                        option_label: choice.label.clone(),
                    },
                });
                out.effects
                    .push(TaskEffect::Event(SystemEvent::InboxAnswered {
                        item: InboxId::Durable(id),
                        option: option.into(),
                    }));
                let response = self
                    .commit(TaskCommit {
                        command: Some(command),
                        writes: vec![super::tasks::task_write(Some(r.revision), out)],
                        claim: None,
                        answer: Some(TaskAnswer {
                            item: id,
                            generation: generation.parse().map_err(|_| Error::Invalid)?,
                            option: option.into(),
                            selected_task: None,
                        }),
                    })
                    .map_err(inbox_error)?;
                return Ok(match response {
                    ResourceResponse::Applied { .. } => None,
                    ResourceResponse::Deferred { operation } => Some(operation),
                    _ => return Err(Error::Unavailable),
                });
            }
            _ => return Err(Error::Unavailable),
        };
        self.close_answer(id, generation, option, state)
            .map(|()| None)
    }

    pub(super) fn link_update_to(
        &self,
        id: ResourceId,
        generation: &str,
        task: ResourceId,
    ) -> Result<(), Error> {
        let item = self.durable_item(id)?;
        let offered = item
            .options
            .iter()
            .find(|o| o.effect == InboxEffect::MakeTaskFromUpdate)
            .ok_or(Error::Invalid)?;
        item.option(generation, &offered.id, now())?;
        self.apply_update(
            &item,
            id,
            &InboxEffect::LinkUpdateTo { task },
            &offered.id,
            Some(task),
        )
    }

    fn apply_update(
        &self,
        item: &InboxItem,
        id: ResourceId,
        effect: &InboxEffect,
        option: &str,
        selected_task: Option<ResourceId>,
    ) -> Result<(), Error> {
        use zephium_core::{
            ports::store::{TaskAnswer, TaskCommit},
            resources::*,
            tasks::reducer::{TaskChange, TaskEffect},
        };
        let InboxSource::GitHub { repo, .. } = &item.source else {
            return Err(Error::Invalid);
        };
        let remote = zephium_core::github::parse(&item.detail).ok_or(Error::Invalid)?;
        if item.kind != InboxKind::Update
            || item.task.is_some()
            || !repo.eq_ignore_ascii_case(&format!("{}/{}", remote.owner, remote.repo))
        {
            return Err(Error::Invalid);
        }
        let link = TaskLink {
            id: ResourceId::generate(),
            kind: LinkKind::Github,
            target: item.detail.clone(),
            title: item.title.clone(),
            created_at: now(),
        };
        let (task, expected, outcome) = match effect {
            InboxEffect::MakeTaskFromUpdate => {
                let task = ResourceId::generate();
                let draft = ResourceDraft {
                    title: item.title.clone(),
                    pinned: false,
                    related: vec![],
                    content: ResourceContent::Task {
                        details: Default::default(),
                        description: String::new(),
                        completed: false,
                        due_date: None,
                        due_time: None,
                        status: if item.area.is_some() {
                            TaskState::Ready
                        } else {
                            TaskState::Inbox
                        },
                        owner: TaskOwner::You,
                        origin: TaskOrigin::GitHub,
                        area: item.area,
                        project: None,
                        agent: None,
                        next_action: None,
                        repeat: None,
                        reminders: vec![],
                        context: None,
                        sort_key: None,
                        work: None,
                    },
                };
                let mut outcome = self
                    .reduce(
                        task,
                        draft,
                        TaskChange::Created,
                        super::tasks::Authority::person(),
                        true,
                    )
                    .map_err(inbox_error)?;
                outcome.activity.push(ActivityEntry {
                    at: now(),
                    actor: ActivityActor::You,
                    kind: ActivityKind::Linked {
                        link_kind: link.kind,
                    },
                });
                outcome.effects.push(TaskEffect::AddLink(link));
                (task, None, outcome)
            }
            InboxEffect::LinkUpdateTo { task } => {
                let record = self.record(&task.to_string()).map_err(inbox_error)?;
                if record.trashed {
                    return Err(Error::Stale);
                }
                let outcome = self
                    .reduce(
                        *task,
                        record.draft,
                        TaskChange::Link(link),
                        super::tasks::Authority::person(),
                        true,
                    )
                    .map_err(inbox_error)?;
                (*task, Some(record.revision), outcome)
            }
            _ => return Err(Error::Invalid),
        };
        let response = self
            .commit(TaskCommit {
                command: None,
                writes: vec![super::tasks::task_write(expected, outcome)],
                claim: None,
                answer: Some(TaskAnswer {
                    item: id,
                    generation: item.generation.parse().map_err(|_| Error::Invalid)?,
                    option: option.into(),
                    selected_task,
                }),
            })
            .map_err(inbox_error)?;
        match response {
            ResourceResponse::Applied { record, .. } if record.id == task.to_string() => {
                super::events::EVENTS.publish(
                    self.profile,
                    SystemEvent::InboxAnswered {
                        item: InboxId::Durable(id),
                        option: option.into(),
                    },
                );
                Ok(())
            }
            _ => Err(Error::Unavailable),
        }
    }

    pub fn merge_target(
        &self,
        id: ResourceId,
        generation: &str,
        option: &str,
    ) -> Result<Option<(ResourceId, ResourceId)>, Error> {
        let item = self.durable_item(id)?;
        match item.option(generation, option, now())?.effect {
            InboxEffect::Merge { link } => Ok(Some((item.task.ok_or(Error::Invalid)?, link))),
            _ => Ok(None),
        }
    }

    pub fn settle_confirmed_merge(
        &self,
        id: ResourceId,
        generation: &str,
        option: &str,
    ) -> Result<(), Error> {
        self.merge_target(id, generation, option)?
            .ok_or(Error::Invalid)?;
        self.close_answer(id, generation, option, InboxClose::Answered)
    }

    fn close_answer(
        &self,
        id: ResourceId,
        generation: &str,
        option: &str,
        state: InboxClose,
    ) -> Result<(), Error> {
        match self
            .system(Call::CloseInbox {
                id,
                expected_revision: generation.parse().map_err(|_| Error::Invalid)?,
                state,
            })
            .map_err(inbox_error)?
        {
            Reply::Applied => {
                super::events::EVENTS.publish(
                    self.profile,
                    zephium_core::tasks::SystemEvent::InboxAnswered {
                        item: InboxId::Durable(id),
                        option: option.to_owned(),
                    },
                );
                Ok(())
            }
            _ => Err(Error::Unavailable),
        }
    }
}
fn inbox_error(e: ResourceError) -> Error {
    match e {
        ResourceError::Conflict | ResourceError::NotFound => Error::Stale,
        ResourceError::Invalid => Error::Invalid,
        ResourceError::Private => Error::Private,
        _ => Error::Unavailable,
    }
}

impl ProfileSystem<'_> {
    pub fn durable_item(&self, id: ResourceId) -> Result<InboxItem, Error> {
        self.lookup_item(&InboxId::Durable(id), &[])
    }

    fn lookup_item(&self, id: &InboxId, live: &[InboxItem]) -> Result<InboxItem, Error> {
        if !matches!(id, InboxId::Live(_)) && !self.tasks_enabled() {
            return Err(Error::NotFound);
        }
        match id {
            InboxId::Live(_) => live
                .iter()
                .find(|item| item.id == *id)
                .cloned()
                .ok_or(Error::Stale),
            InboxId::Durable(id) => match self
                .system(Call::GetInbox { id: *id })
                .map_err(inbox_error)?
            {
                Reply::InboxItem(i) => Ok(*i),
                _ => Err(Error::Unavailable),
            },
            InboxId::Task(id) => {
                let detail = self.detail(&id.to_string()).map_err(inbox_error)?;
                if detail.row.status != zephium_core::tasks::TaskState::Inbox {
                    return Err(Error::Stale);
                }
                Ok(capture(detail.row))
            }
        }
    }

    fn section_items(
        &self,
        kind: InboxKind,
        after: Option<String>,
        limit: u16,
    ) -> Result<(Vec<InboxItem>, Option<String>), Error> {
        use zephium_core::{resources::*, tasks::TaskView};
        if !self.tasks_enabled() {
            return Ok((vec![], None));
        }
        if kind != InboxKind::Capture {
            return self
                .inbox_items(Some(kind), after, limit)
                .map_err(inbox_error);
        }
        let ResourceResponse::TaskPage(p) = self
            .resource(ResourceCall::ListTasks {
                query: TaskQuery {
                    view: TaskView::Inbox,
                    today: today(),
                    area: None,
                    project: None,
                    after,
                    search: String::new(),
                    limit,
                },
            })
            .map_err(inbox_error)?
        else {
            return Err(Error::Unavailable);
        };
        Ok((
            p.sections
                .into_iter()
                .flat_map(|s| s.rows)
                .map(capture)
                .collect(),
            p.next,
        ))
    }

    pub fn inbox_page(
        &self,
        section: Option<InboxKind>,
        after: Option<&str>,
        limit: u16,
        live: &[InboxItem],
    ) -> Result<zephium_ipc::system::InboxReplyV1, Error> {
        use zephium_ipc::system::InboxReplyV1;
        type Key = (i64, i64, InboxId);
        type Position = (Option<InboxKind>, usize, Option<String>, Option<Key>);
        fn key(i: &InboxItem) -> Key {
            (
                if i.kind == InboxKind::NeedsYou {
                    i.expires_at.unwrap_or(i64::MAX)
                } else {
                    0
                },
                match i.kind {
                    InboxKind::Update | InboxKind::Result => !i.created_at,
                    _ => i.created_at,
                },
                i.id.clone(),
            )
        }
        if !(1..=100).contains(&limit) {
            return Err(Error::Invalid);
        }
        let kinds = [
            InboxKind::NeedsYou,
            InboxKind::Result,
            InboxKind::Update,
            InboxKind::Capture,
        ];
        let counts = self
            .inbox_counts_with_live(live.len())
            .map_err(inbox_error)?;
        let (bound, mut index, mut cursor, mut last): Position = match after {
            Some(s) if s.len() <= 1024 => serde_json::from_str(s).map_err(|_| Error::Invalid)?,
            Some(_) => return Err(Error::Invalid),
            None => (
                section,
                section
                    .and_then(|k| kinds.iter().position(|i| *i == k))
                    .unwrap_or(0),
                None,
                None,
            ),
        };
        if bound != section || index >= kinds.len() || section.is_some_and(|s| s != kinds[index]) {
            return Err(Error::Invalid);
        }
        let mut page = Vec::new();
        let mut bytes = 0;
        let mut next = None;
        while index < kinds.len() {
            let kind = kinds[index];
            let (mut items, more) = self.section_items(kind, cursor.clone(), limit)?;
            let boundary = more.as_ref().and_then(|_| items.last().map(key));
            if kind == InboxKind::NeedsYou {
                items.extend(
                    live.iter()
                        .filter(|i| {
                            i.kind == kind && boundary.as_ref().is_none_or(|b| key(i) <= *b)
                        })
                        .cloned(),
                );
            }
            items.sort_by_key(key);
            for i in items
                .into_iter()
                .filter(|i| i.expires_at.is_none_or(|e| e > now()))
            {
                let position = key(&i);
                if last.as_ref().is_some_and(|k| position <= *k) {
                    continue;
                }
                bytes += serde_json::to_vec(&i).map_err(|_| Error::Invalid)?.len() + 300;
                if page.len() == usize::from(limit) || bytes > 60_000 {
                    if page.is_empty() {
                        return Err(Error::Invalid);
                    }
                    next = Some(
                        serde_json::to_string(&(section, index, &cursor, &last))
                            .map_err(|_| Error::Invalid)?,
                    );
                    break;
                }
                last = Some(position);
                page.push(i);
            }
            if next.is_some() {
                break;
            }
            if more.is_some() {
                cursor = more;
                if kind != InboxKind::NeedsYou {
                    last = None;
                }
                continue;
            }
            if section.is_some() {
                break;
            }
            index += 1;
            cursor = None;
            last = None;
        }
        Ok(InboxReplyV1::Page {
            sections: group::sections(page, now()),
            counts,
            next,
        })
    }

    pub async fn inbox_call(
        &self,
        call: zephium_ipc::system::InboxCallV1,
        controls: &crate::control::ControlNeeds,
        agents: &crate::agent_sessions::AgentSessions,
    ) -> zephium_ipc::system::InboxReplyV1 {
        use zephium_ipc::system::{InboxCallV1 as C, InboxReplyV1 as R};
        if !call.validate() {
            return R::Error {
                error: Error::Invalid,
            };
        }
        let live = || {
            let mut items = controls.inbox(self.profile);
            items.extend(agents.inbox(self.profile));
            items
        };
        let result = match call {
            C::Counts => self
                .inbox_counts(controls, agents)
                .map_err(inbox_error)
                .map(|counts| R::Counts { counts }),
            C::Page {
                section,
                after,
                limit,
            } => self.inbox_page(section, after.as_deref(), limit, &live()),
            C::Answer {
                item,
                generation,
                option,
            } => Ok(R::Answered {
                outcome: self
                    .answer_item(&item, &generation, &option, false, controls, agents)
                    .await,
                item,
            }),
            C::LinkUpdateTo {
                item,
                generation,
                task,
            } => Ok(R::Answered {
                item: InboxId::Durable(item),
                outcome: self.link_update_to(item, &generation, task).map_or_else(
                    |error| zephium_ipc::system::InboxOutcomeV1::Error { error },
                    |()| zephium_ipc::system::InboxOutcomeV1::Applied,
                ),
            }),
            C::Preview {
                line,
                scope,
                focused,
            } => {
                let live = live();
                let items = if scope.is_empty() {
                    self.inbox_page(Some(focused), None, 100, &live)
                        .and_then(|r| match r {
                            R::Page {
                                sections,
                                next: None,
                                ..
                            } => Ok(sections
                                .into_iter()
                                .flat_map(|s| s.groups)
                                .flat_map(|g| g.members)
                                .collect()),
                            _ => Err(Error::Invalid),
                        })
                } else {
                    scope.iter().map(|id| self.lookup_item(id, &live)).collect()
                };
                items.and_then(|items: Vec<InboxItem>| {
                    batch::parse(&line, &items, today())
                        .map(|plan| R::Preview { plan })
                        .map_err(Into::into)
                })
            }
            C::ApplyBatch { plan, generations } => {
                let mut outcomes = vec![];
                for (id, option) in plan.apply {
                    let Some((_, generation)) = generations.iter().find(|(key, _)| key == &id)
                    else {
                        return R::Error {
                            error: Error::Invalid,
                        };
                    };
                    let outcome = self
                        .answer_item(&id, generation, &option, true, controls, agents)
                        .await;
                    outcomes.push((id, outcome));
                }
                Ok(R::Batch { outcomes })
            }
            C::Dismiss { items } => {
                let mut outcomes = vec![];
                for id in items {
                    let outcome = match self.lookup_item(&id, &live()) {
                        Ok(i) => {
                            match i.options.iter().find(|o| o.effect == InboxEffect::Dismiss) {
                                Some(o) => {
                                    self.answer_item(
                                        &id,
                                        &i.generation,
                                        &o.id,
                                        false,
                                        controls,
                                        agents,
                                    )
                                    .await
                                }
                                None => zephium_ipc::system::InboxOutcomeV1::Error {
                                    error: Error::Invalid,
                                },
                            }
                        }
                        Err(error) => zephium_ipc::system::InboxOutcomeV1::Error { error },
                    };
                    outcomes.push((id, outcome));
                }
                Ok(R::Batch { outcomes })
            }
        };
        result.unwrap_or_else(|error| R::Error { error })
    }

    async fn answer_item(
        &self,
        id: &InboxId,
        generation: &str,
        option: &str,
        batch: bool,
        controls: &crate::control::ControlNeeds,
        agents: &crate::agent_sessions::AgentSessions,
    ) -> zephium_ipc::system::InboxOutcomeV1 {
        use zephium_ipc::system::InboxOutcomeV1 as O;
        if let InboxId::Durable(id) = id {
            return match self.apply_task_answer(*id, generation, option, batch) {
                Ok(Some(operation)) => O::Deferred { operation },
                Ok(None) => O::Applied,
                Err(error) => O::Error { error },
            };
        }
        let result = async {
            let mut live = controls.inbox(self.profile);
            live.extend(agents.inbox(self.profile));
            let item = self.lookup_item(id, &live)?;
            let effect = if batch {
                batch::resolve(&item, generation, option, now())?
            } else {
                &item.option(generation, option, now())?.effect
            };
            match effect {
                InboxEffect::ControlConfirm { .. } | InboxEffect::ControlPair { .. } => controls
                    .answer_inbox(self.profile, generation, effect)
                    .map_err(|_| Error::Stale),
                InboxEffect::AgentAnswer {
                    session,
                    request,
                    native,
                } => {
                    let owner = crate::ImportDestination {
                        profile: self.profile,
                        space: item.area.ok_or(Error::Invalid)?,
                    };
                    agents
                        .answer_generation(
                            owner,
                            session,
                            request,
                            Some(generation),
                            zephium_agents::Answer::Option(native.clone()),
                        )
                        .await
                        .map_err(|_| Error::Stale)
                }
                InboxEffect::Dismiss if matches!(id, InboxId::Task(_)) => {
                    use zephium_core::resources::{ResourceCommand, ResourceIntent};
                    let task = item.task.ok_or(Error::Invalid)?;
                    self.admit(
                        ResourceCommand {
                            version: 1,
                            request_id: ResourceId::generate().to_string(),
                            intent: ResourceIntent::Trash {
                                id: task.to_string(),
                                expected_revision: generation.into(),
                            },
                        },
                        super::tasks::Authority::person(),
                        &[],
                    )
                    .map_err(inbox_error)?;
                    Ok(())
                }
                _ => Err(Error::Invalid),
            }
        }
        .await;
        result.map_or_else(|error| O::Error { error }, |()| O::Applied)
    }
}
