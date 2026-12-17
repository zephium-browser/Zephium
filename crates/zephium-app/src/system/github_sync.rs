use super::{events::EVENTS, ProfileSystem};
use crate::SharedStore;
use std::{collections::HashMap, path::PathBuf, sync::Arc};
use zephium_core::{
    areas::AreaSettings,
    github::{GithubError, GithubField, GithubItem, GithubKind, GithubLinkView, GithubState},
    ids::{ProfileId, ResourceId, SpaceId},
    inbox::{
        AnswerClass, GroupKey, InboxDraft, InboxEffect, InboxKind, InboxOption, InboxSource,
        OptionLabel, Recommendation, RecommendedBy, Tone,
    },
    ports::store::{
        GithubSnapshot, IncomingGithubChange, SystemStoreCall, SystemStoreReply, TaskStoreCall,
    },
    resources::{ResourceContent, TaskField},
    tasks::{
        reducer::{self, Actor, TaskChange, TaskEffect, TaskSnapshot},
        ActivityActor, ActivityEntry, ActivityKind, GithubEventKind, SystemEvent, TaskState,
    },
};
use zephium_github::{
    api::{now_ms, Api, IssueState, MergeMethod, Write},
    auth::{Auth, DeviceFlow, Vault, VERIFICATION_PAGE},
    model::{Notification, Remote, User},
    transport::Transport,
    Error,
};
use zephium_ipc::system::{
    GithubCallV1 as Call, GithubErrorV1 as ReplyError, GithubKeepV1 as Keep,
    GithubPausedReasonV1 as Paused, GithubReplyV1 as Reply, GithubStatusV1 as Status,
};
use zephium_store::{
    github::{Account, AccountState, Database, PendingWrite, SyncState},
    SqliteStore,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum TitlePolicy {
    IfUnchanged,
    Preserve,
    Remote,
}

struct Link {
    task: ResourceId,
    view: GithubLinkView,
    sync: SyncState,
}

pub struct MergeConfirmation {
    profile: ProfileId,
    task: ResourceId,
    id: ResourceId,
    method: MergeMethod,
    preview: zephium_github::api::PullPreview,
}
impl MergeConfirmation {
    pub fn preview(&self) -> &zephium_github::api::PullPreview {
        &self.preview
    }
    pub fn method(&self) -> MergeMethod {
        self.method
    }
}

pub struct GithubSync {
    profile: ProfileId,
    store: Arc<SqliteStore>,
    api: Api,
    auth: Auth,
    client_id: Option<String>,
    flow: Option<(ResourceId, DeviceFlow)>,
    paused: Option<Paused>,
    next_links: i64,
    next_notifications: i64,
    last_poll: i64,
    poll_floor: i64,
    next_write: i64,
    opened: HashMap<String, i64>,
    etag: Option<String>,
}
impl GithubSync {
    pub fn native(profile: ProfileId, store: Arc<SqliteStore>) -> Result<Self, Error> {
        Ok(Self::new(
            profile,
            store,
            Arc::new(zephium_github::transport::Http::new()?),
            Arc::new(zephium_github::auth::NativeVault),
            option_env!("ZEPHIUM_GITHUB_CLIENT_ID").map(str::to_owned),
        ))
    }

    pub fn new(
        profile: ProfileId,
        store: Arc<SqliteStore>,
        transport: Arc<dyn Transport>,
        vault: Arc<dyn Vault>,
        client_id: Option<String>,
    ) -> Self {
        Self {
            profile,
            store,
            api: Api::new(transport),
            auth: Auth::new(profile, vault),
            client_id,
            flow: None,
            paused: None,
            next_links: 0,
            next_notifications: 0,
            last_poll: 0,
            poll_floor: 60_000,
            next_write: 0,
            opened: HashMap::new(),
            etag: None,
        }
    }
    async fn db<T: Send + 'static>(
        &self,
        call: impl FnOnce(&mut Database<'_>) -> rusqlite::Result<T> + Send + 'static,
    ) -> Result<T, Error> {
        let store = self.store.clone();
        let profile = self.profile;
        tokio::task::spawn_blocking(move || store.github(profile, call))
            .await
            .map_err(|_| Error::Unavailable)?
            .map_err(|_| Error::Unavailable)
    }
    fn changed(&self, reason: &str, link: Option<&GithubLinkView>) {
        EVENTS.publish(
            self.profile,
            SystemEvent::GithubUpdate {
                repo: link
                    .map(|v| format!("{}/{}", v.item.owner, v.item.repo))
                    .unwrap_or_default(),
                reason: reason.into(),
                link: link.and_then(|l| ResourceId::parse(&l.id)),
            },
        );
    }
    async fn account(&self) -> Result<Account, Error> {
        self.db(|db| db.account()).await
    }
    async fn status(&self) -> Result<Reply, Error> {
        let a = self.account().await?;
        Ok(Reply::Status {
            state: match a.state {
                AccountState::Connected => Status::Connected,
                AccountState::Paused => Status::Paused,
                AccountState::Disconnected => Status::Disconnected,
            },
            login: a.login,
            paused_reason: self.paused,
        })
    }
    async fn observe(&mut self, result: Result<(), Error>) -> Result<(), Error> {
        if let Err(Error::Rate(until)) = result {
            self.db(move |db| {
                let mut a = db.account()?;
                a.rate_remaining = Some(0);
                a.rate_reset_ms = Some(until);
                db.save_account(&a)
            })
            .await?;
        }
        let reason = match result {
            Err(Error::SignedOut) => {
                self.auth.signed_out();
                Some(Paused::SignedOut)
            }
            Err(Error::Vault(e)) => Some(match e {
                zephium_github::auth::VaultError::AwaitingApproval => Paused::AwaitingApproval,
                zephium_github::auth::VaultError::Missing => Paused::Missing,
                _ => Paused::Inaccessible,
            }),
            _ => None,
        };
        if let Some(reason) = reason {
            self.paused = Some(reason);
            self.db(|db| {
                let mut a = db.account()?;
                a.state = AccountState::Paused;
                db.save_account(&a)
            })
            .await?;
            self.changed("paused", None);
        }
        result
    }
    async fn connected(&mut self, user: User) -> Result<Reply, Error> {
        let login = user.login.clone();
        self.db(move |db| {
            let mut a = db.account()?;
            a.state = AccountState::Connected;
            a.login = Some(user.login);
            a.user_id = Some(user.id);
            db.save_account(&a)
        })
        .await?;
        self.paused = None;
        self.api.network_changed();
        self.next_links = 0;
        self.flow = None;
        self.changed("connected", None);
        Ok(Reply::Connected { login })
    }
    /// Called only at the authenticated, non-private frame boundary.
    pub async fn person_call(&mut self, call: Call) -> Reply {
        if !call.validate() {
            return Reply::Error {
                error: ReplyError::Github {
                    error: GithubError::Invalid,
                },
            };
        }
        if matches!(call, Call::ConnectDevice)
            && self.client_id.as_deref().is_none_or(str::is_empty)
        {
            return Reply::Error {
                error: ReplyError::NotConfigured,
            };
        }
        let result = self.handle(call).await;
        match result {
            Ok(r) => r,
            Err(e) => Reply::Error {
                error: match e {
                    Error::Pending => ReplyError::Pending,
                    Error::Expired => ReplyError::Expired,
                    Error::Declined => ReplyError::Declined,
                    Error::Unavailable => ReplyError::Unavailable,
                    _ => ReplyError::Github {
                        error: github_error(e),
                    },
                },
            },
        }
    }
    async fn handle(&mut self, call: Call) -> Result<Reply, Error> {
        match call {
            Call::Status => return self.status().await,
            Call::ConnectDevice => {
                self.flow = None;
                let flow = DeviceFlow::start(
                    &mut self.api,
                    self.client_id.as_deref().ok_or(Error::Unavailable)?,
                )
                .await?;
                let id = ResourceId::generate();
                let reply = Reply::Device {
                    user_code: flow.user_code.clone(),
                    verification_uri: VERIFICATION_PAGE.into(),
                    flow: id,
                    expires_in: flow.expires_in,
                };
                self.flow = Some((id, flow));
                return Ok(reply);
            }
            Call::PollDevice { flow } => {
                let expected = self.account().await?.user_id;
                let (_, session) = self
                    .flow
                    .as_mut()
                    .filter(|(id, _)| *id == flow)
                    .ok_or(Error::Expired)?;
                let user = session
                    .poll(&mut self.api, &mut self.auth, expected)
                    .await?;
                return self.connected(user).await;
            }
            Call::CancelDevice { flow } => {
                if self.flow.as_ref().is_none_or(|(id, _)| *id != flow) {
                    return Err(Error::Expired);
                }
                self.cancel_device();
            }
            Call::MarkRead { item } => self.mark_read(item).await?,
            Call::Merge { .. } => return Err(Error::Forbidden),
            Call::ImportGh => {
                let expected = self.account().await?.user_id;
                let path = locate_gh().await.ok_or(Error::Unavailable)?;
                let user = self
                    .auth
                    .import_gh(&mut self.api, &path, true, expected)
                    .await?;
                return self.connected(user).await;
            }
            Call::Disconnect => {
                self.flow = None;
                self.auth.disconnect().await?;
                self.db(|db| {
                    let mut a = db.account()?;
                    a.state = AccountState::Disconnected;
                    if db.linked_tasks(None, 1)?.is_empty() {
                        a.user_id = None;
                    }
                    a.login = None;
                    a.notifications_modified = None;
                    db.save_account(&a)
                })
                .await?;
                self.etag = None;
                self.paused = None;
                self.changed("disconnected", None);
            }
            Call::Refresh { task } => {
                self.ensure_connected().await?;
                let links = self.links(task).await?;
                let now = now_ms();
                self.opened.retain(|_, until| *until > now);
                let links = links
                    .into_iter()
                    .filter(|l| task.is_none() || !self.opened.contains_key(&l.view.id))
                    .collect::<Vec<_>>();
                if task.is_some() {
                    for l in &links {
                        self.opened.insert(l.view.id.clone(), now + 30_000);
                    }
                }
                let result = self.refresh(&links).await;
                self.observe(result).await?;
            }
            Call::Resolve { link, keep } => {
                self.ensure_connected().await?;
                let result = self.resolve(link, keep).await;
                self.observe(result).await?;
            }
        }
        self.status().await
    }

    async fn ensure_connected(&self) -> Result<(), Error> {
        let a = self.account().await?;
        if self.paused.is_some() || a.state != AccountState::Connected {
            return Err(Error::SignedOut);
        }
        if let Some(until) = rate_deadline(&a, now_ms()) {
            return Err(Error::Rate(until));
        }
        Ok(())
    }

    pub fn cancel_device(&mut self) {
        self.flow = None;
    }
    pub fn network_or_focus_changed(&mut self) {
        self.api.network_changed();
        self.next_links = 0;
    }
    async fn links(&self, only: Option<ResourceId>) -> Result<Vec<Link>, Error> {
        self.db(move |db| {
            let mut result = Vec::new();
            let mut after = None;
            loop {
                let tasks = match only {
                    Some(task) => vec![task.to_string()],
                    None => db.linked_tasks(after.as_deref(), 100)?,
                };
                for task in &tasks {
                    for view in db.links(task)? {
                        let sync = db
                            .sync_state(&view.id)?
                            .ok_or(rusqlite::Error::InvalidQuery)?;
                        result.push(Link {
                            task: ResourceId::parse(task).ok_or(rusqlite::Error::InvalidQuery)?,
                            view,
                            sync,
                        });
                    }
                }
                if only.is_some() || tasks.len() < 100 {
                    break;
                }
                after = tasks.last().cloned();
            }
            Ok(result)
        })
        .await
    }

    async fn areas(&self) -> Result<Vec<AreaSettings>, Error> {
        let store: SharedStore = self.store.clone();
        let profile = self.profile;
        tokio::task::spawn_blocking(move || {
            match (ProfileSystem {
                store: &store,
                profile,
            })
            .system(SystemStoreCall::ListAreas)
            {
                Ok(SystemStoreReply::Areas(v)) => Ok(v),
                _ => Err(Error::Unavailable),
            }
        })
        .await
        .map_err(|_| Error::Unavailable)?
    }

    /// Returns the next absolute wake time. None parks until an external signal.
    pub async fn tick(&mut self, focused: bool, low_power: bool) -> Result<Option<i64>, Error> {
        if self.paused.is_some() || self.api.offline() {
            return Ok(None);
        }
        let mut account = self.account().await?;
        if account.state == AccountState::Disconnected {
            return Ok(None);
        }
        let links = self.links(None).await?;
        let areas = self.areas().await?;
        let repos = areas.iter().any(|a| !a.connections.repos.is_empty());
        if links.is_empty() && !repos {
            return Ok(None);
        }
        let now = now_ms();
        if let Some(until) = rate_deadline(&account, now) {
            return Ok(Some(until));
        }
        if self.api.rate.resume_ms > now {
            return Ok(Some(self.api.rate.resume_ms));
        }
        if account.state == AccountState::Paused {
            let token = match self.auth.token().await {
                Ok(t) => t,
                Err(e) => {
                    let _ = self.observe(Err(e)).await;
                    return Ok(None);
                }
            };
            let user = self.api.user(&token).await;
            match user {
                Ok(u) if Some(u.id) == account.user_id => {
                    self.connected(u).await?;
                    account.state = AccountState::Connected;
                }
                other => {
                    self.observe(Err(other.err().unwrap_or(Error::SignedOut)))
                        .await?;
                }
            }
        }
        let interval = cadence(focused, low_power || self.api.rate.slow());
        let result = self
            .cycle(&links, &areas, &mut account, now, interval)
            .await;
        match result {
            Ok(deadline) => Ok(Some(deadline)),
            Err(e) => {
                let _ = self.observe(Err(e)).await;
                Ok(if self.paused.is_some() || self.api.offline() {
                    None
                } else if let Error::Rate(until) = e {
                    Some(until)
                } else {
                    Some(
                        now_ms()
                            + if matches!(e, Error::Offline | Error::Unavailable) {
                                30_000
                            } else {
                                interval
                            },
                    )
                })
            }
        }
    }
    async fn cycle(
        &mut self,
        links: &[Link],
        areas: &[AreaSettings],
        account: &mut Account,
        now: i64,
        interval: i64,
    ) -> Result<i64, Error> {
        let mut deadline = i64::MAX;
        if !links.is_empty() {
            let pending = self.db(|db| db.pending(i64::MAX, 1)).await?.pop();
            if let Some(p) = pending {
                let due = self.next_write.max(p.next_ms);
                if due <= now {
                    let link = links
                        .iter()
                        .find(|l| l.view.id == p.link)
                        .ok_or(Error::Invalid)?;
                    self.drain_one(link, p).await?;
                    return Ok(now_ms().max(self.next_write));
                }
                deadline = deadline.min(due);
            }
            if self.next_links <= now {
                self.refresh(links).await?;
                self.next_links = now_ms()
                    + if self.api.rate.slow() {
                        1_800_000
                    } else {
                        interval
                    };
            }
            deadline = deadline.min(self.next_links);
        }
        if areas.iter().any(|a| !a.connections.repos.is_empty()) {
            if self.next_notifications <= now {
                self.poll_notifications(account, links, areas, interval)
                    .await?;
            }
            deadline = deadline.min(self.next_notifications);
        }
        Ok(deadline)
    }
    async fn refresh(&mut self, links: &[Link]) -> Result<(), Error> {
        if links.is_empty() {
            return Ok(());
        }
        let token = self.auth.token().await?;
        for batch in links.chunks(50) {
            let refs = batch
                .iter()
                .map(|l| (&l.view.item, l.sync.node.as_deref()))
                .collect::<Vec<_>>();
            let items = match self.api.linked(&token, &refs).await {
                Ok(items) => items,
                Err(e) => {
                    let ids = batch.iter().map(|l| l.view.id.clone()).collect::<Vec<_>>();
                    self.db(move |db| {
                        for id in ids {
                            db.set_error(&id, github_error(e))?;
                        }
                        Ok(())
                    })
                    .await?;
                    self.changed("refresh_failed", None);
                    return Err(e);
                }
            };
            for (link, remote) in batch.iter().zip(items) {
                match remote {
                    Some(remote) => self.apply(link, remote, TitlePolicy::IfUnchanged).await?,
                    None => {
                        let id = link.view.id.clone();
                        self.db(move |db| db.set_error(&id, GithubError::NotFound))
                            .await?;
                        self.changed("not_found", Some(&link.view));
                    }
                }
            }
        }
        Ok(())
    }
    async fn apply(&self, link: &Link, remote: Remote, policy: TitlePolicy) -> Result<(), Error> {
        let store = self.store.clone();
        let profile = self.profile;
        let (task, view, last, updated, prior_reason) = (
            link.task,
            link.view.clone(),
            link.sync.last_comment.clone(),
            link.sync.remote_updated.clone(),
            link.sync.state_reason.clone(),
        );
        let changed = tokio::task::spawn_blocking(move || {
            let shared: SharedStore = store;
            let sys = ProfileSystem {
                store: &shared,
                profile,
            };
            if let Some(previous) = &updated {
                let stamp = |v: &str| v.parse::<jiff::Timestamp>().map_err(|_| Error::Invalid);
                if stamp(&remote.updated)? < stamp(previous)? {
                    return Err(Error::Invalid);
                }
            }
            let synced_ms = now_ms().max(view.synced_at.unwrap_or_default().saturating_add(1));
            let new_comments = unseen_comments(&remote, last.as_deref());
            let candidate = policy == TitlePolicy::Remote
                || remote.title != view.title
                || Some(remote.state) != view.state
                || remote.reason != prior_reason
                || !new_comments.is_empty();
            let mut comments = Vec::new();
            let write = if candidate {
                let record = sys
                    .record(&task.to_string())
                    .map_err(|_| Error::Unavailable)?;
                let ResourceContent::Task { area, status, .. } = record.draft.content else {
                    return Err(Error::Invalid);
                };
                if record.trashed || !sys.tasks_enabled() {
                    return Err(Error::Forbidden);
                }
                let SystemStoreReply::Links(github) = sys
                    .task_store(TaskStoreCall::Links(task))
                    .map_err(|_| Error::Unavailable)?
                else {
                    return Err(Error::Unavailable);
                };
                let mut snapshot = TaskSnapshot {
                    id: task,
                    draft: record.draft,
                    github,
                };
                if !snapshot.github.contains(&view.item) {
                    return Err(Error::NotFound);
                }
                let settings = area
                    .map(|a| sys.area(a))
                    .transpose()
                    .map_err(|_| Error::Unavailable)?;
                let rules = settings
                    .as_ref()
                    .map(|s| s.rules.clone())
                    .unwrap_or_default();
                let login = remote.author.as_deref().unwrap_or("ghost");
                let who = ActivityActor::GitHub {
                    login: login.into(),
                };
                let mut activity = Vec::new();
                let mut effects = Vec::new();
                let pending = view.synced_at.is_some() && snapshot.draft.title != view.title;
                let cx = reducer::Context {
                    now: synced_ms,
                    today: super::today(),
                    rules: &rules,
                    ai_enabled: zephium_core::preferences::ai_enabled(|k| sys.store.app_setting(k)),
                    tasks_enabled: true,
                    private: false,
                    bound: None,
                    github_source: Some(&view.item),
                    default_agent: settings.as_ref().and_then(|a| a.default_agent.as_ref()),
                    local_instant: &super::reminders::local_instant,
                };
                let title = policy == TitlePolicy::Remote
                    || (policy == TitlePolicy::IfUnchanged
                        && !pending
                        && remote.title != view.title);
                let fields = [
                    (title && snapshot.draft.title != remote.title).then(|| TaskField::Title {
                        value: remote.title.clone(),
                    }),
                    remote_state(&view, prior_reason.as_deref(), &remote, status)
                        .map(|value| TaskField::Status { value }),
                ];
                for field in fields.into_iter().flatten() {
                    let renamed = matches!(field, TaskField::Title { .. });
                    let out = reducer::apply(
                        &snapshot,
                        TaskChange::Fields {
                            set: vec![field],
                            expect: vec![],
                        },
                        Actor::GitHub {
                            login: login.into(),
                        },
                        &cx,
                    )
                    .map_err(|_| Error::Invalid)?;
                    if out.deferred() {
                        return Err(Error::Unavailable);
                    }
                    snapshot = out.next;
                    effects.extend(out.effects);
                    if renamed {
                        activity.push(ActivityEntry {
                            actor: who.clone(),
                            at: cx.now,
                            kind: ActivityKind::GithubEvent {
                                event: GithubEventKind::Renamed,
                            },
                        });
                    } else {
                        activity.extend(out.activity);
                    }
                }
                if view.item.kind == GithubKind::Pull
                    && remote.state == GithubState::Closed
                    && view.state != Some(remote.state)
                {
                    let mut draft = update(
                        &view.item,
                        area,
                        Some(task),
                        Some(login.into()),
                        "closed",
                        "Pull request closed without merging",
                        cx.now,
                    );
                    draft.options.push(InboxOption {
                        id: "cancel".into(),
                        label: OptionLabel::Cancel,
                        tone: Tone::Neutral,
                        class: AnswerClass::Neutral,
                        once: true,
                        effect: InboxEffect::TaskCancel { task },
                    });
                    draft.recommendation = Some(Recommendation {
                        option: "cancel".into(),
                        reason: String::new(),
                        by: RecommendedBy::System,
                    });
                    effects.push(TaskEffect::CreateInbox(Box::new(draft)));
                }
                comments.reserve(new_comments.len());
                for c in new_comments {
                    comments.push((c.id.clone(), comment_activity(c)?));
                }
                Some(super::tasks::task_write(
                    Some(record.revision),
                    reducer::Outcome {
                        next: snapshot,
                        effects,
                        activity,
                        settlement: reducer::Settlement::Immediate,
                    },
                ))
            } else {
                None
            };
            let last_comment = remote
                .comments
                .last()
                .map(|c| c.id.clone())
                .or_else(|| last.clone());
            let change = IncomingGithubChange {
                task,
                link: ResourceId::parse(&view.id).ok_or(Error::Invalid)?,
                expected_updated: updated,
                expected_comment: last,
                expected_synced: view.synced_at,
                snapshot: GithubSnapshot {
                    node: Some(remote.node),
                    title: remote.title,
                    state: remote.state,
                    state_reason: remote.reason,
                    draft: remote.draft,
                    author: remote.author,
                    remote_updated: remote.updated,
                    last_comment,
                    synced_ms,
                },
                comments,
                write,
            };
            match sys
                .task_store(TaskStoreCall::CommitGithub(Box::new(change)))
                .map_err(|e| match e {
                    zephium_core::resources::ResourceError::NotFound => Error::NotFound,
                    zephium_core::resources::ResourceError::Invalid => Error::Invalid,
                    _ => Error::Unavailable,
                })? {
                SystemStoreReply::Committed(_, events) => {
                    for event in events {
                        EVENTS.publish(profile, event);
                    }
                    super::coordinator::wake();
                    Ok(true)
                }
                SystemStoreReply::Applied => Ok(true),
                SystemStoreReply::Resource(r)
                    if matches!(*r, zephium_core::resources::ResourceResponse::Acknowledged) =>
                {
                    Ok(false)
                }
                _ => Err(Error::Unavailable),
            }
        })
        .await
        .map_err(|_| Error::Unavailable)??;
        if changed {
            self.changed("synced", Some(&link.view));
        }
        Ok(())
    }

    async fn poll_notifications(
        &mut self,
        account: &mut Account,
        links: &[Link],
        areas: &[AreaSettings],
        interval: i64,
    ) -> Result<(), Error> {
        let token = self.auth.token().await?;
        let mut modified = None;
        let mut etag = None;
        let mut page = 1;
        loop {
            let response = self
                .api
                .notifications(
                    &token,
                    account.notifications_modified.as_deref(),
                    self.etag.as_deref(),
                    page,
                )
                .await?;
            if page == 1 {
                modified = response.modified;
                etag = response.etag;
                account.poll_s = Some(response.poll_s);
                self.last_poll = now_ms();
                self.poll_floor = i64::from(response.poll_s) * 1000;
                self.next_notifications = self.last_poll + interval.max(self.poll_floor);
            }
            for note in response.items {
                let Some(area) = areas.iter().find(|a| {
                    a.connections.repos.iter().any(|r| {
                        r.repo.eq_ignore_ascii_case(&note.item.repo)
                            && r.owner.eq_ignore_ascii_case(&note.item.owner)
                    })
                }) else {
                    continue;
                };
                let link = links.iter().find(|l| l.view.item == note.item);
                if note.reason == "comment" && link.is_none() {
                    continue;
                }
                if matches!(note.reason.as_str(), "author" | "state_change") {
                    let Some(login) = account.login.as_deref() else {
                        continue;
                    };
                    if !self
                        .api
                        .authored_state_change(&token, &note.item, login, &note.updated)
                        .await?
                    {
                        continue;
                    }
                }
                self.notification(note, area.space, link).await?;
            }
            if !response.more {
                break;
            }
            page = page.checked_add(1).ok_or(Error::Invalid)?;
        }
        let remaining = self.api.rate.remaining;
        let reset = self.api.rate.reset_ms;
        let poll = account.poll_s;
        self.db(move |db| {
            let mut a = db.account()?;
            if modified.is_some() {
                a.notifications_modified = modified;
            }
            a.poll_s = poll;
            a.rate_remaining = remaining;
            a.rate_reset_ms = reset;
            db.save_account(&a)
        })
        .await?;
        if etag.is_some() {
            self.etag = etag;
        }
        Ok(())
    }
    async fn notification(
        &self,
        n: Notification,
        area: SpaceId,
        link: Option<&Link>,
    ) -> Result<(), Error> {
        let draft = update(
            &n.item,
            Some(area),
            link.map(|l| l.task),
            link.and_then(|l| l.view.author.clone()),
            &n.reason,
            &n.title,
            now_ms(),
        );
        let store: SharedStore = self.store.clone();
        let profile = self.profile;
        let dedupe = Some(format!("gh:{}:{}", n.thread, n.updated));
        tokio::task::spawn_blocking(move || {
            (ProfileSystem {
                store: &store,
                profile,
            })
            .system(SystemStoreCall::CreateInbox {
                draft: Box::new(draft),
                dedupe,
            })
        })
        .await
        .map_err(|_| Error::Unavailable)?
        .map_err(|_| Error::Unavailable)?;
        self.changed(&n.reason, link.map(|l| &l.view));
        Ok(())
    }
    async fn fresh(&mut self, link: &Link) -> Result<Remote, Error> {
        let token = self.auth.token().await?;
        self.api
            .linked(&token, &[(&link.view.item, link.sync.node.as_deref())])
            .await?
            .pop()
            .flatten()
            .ok_or(Error::NotFound)
    }
    pub async fn enqueue(
        &mut self,
        actor: &Actor,
        task: ResourceId,
        link: ResourceId,
        field: GithubField,
        value: &str,
    ) -> Result<(), Error> {
        if actor != &Actor::You {
            return Err(Error::Forbidden);
        }
        let account = self.account().await?;
        if account.state == AccountState::Disconnected || account.user_id.is_none() {
            return Err(Error::SignedOut);
        }
        let link = self
            .links(Some(task))
            .await?
            .into_iter()
            .find(|l| l.view.id == link.to_string())
            .ok_or(Error::NotFound)?;
        let data = match field {
            GithubField::Title if zephium_github::api::valid_title(value) => {
                title_entry(value, &link.view.title, link.sync.remote_updated.as_deref())
            }
            GithubField::State
                if link.view.item.kind == GithubKind::Issue && issue_state(value).is_some() =>
            {
                value.into()
            }
            GithubField::Comment
                if !value.trim().is_empty() && value.len() <= 8192 && !value.contains('\0') =>
            {
                value.into()
            }
            _ => return Err(Error::Invalid),
        };
        if data.len() > 8192 {
            return Err(Error::Invalid);
        }
        let id = link.view.id.clone();
        if !self
            .db(move |db| db.enqueue(&id, field, &data, now_ms()))
            .await?
        {
            return Err(Error::NotFound);
        }
        self.changed("queued", Some(&link.view));
        Ok(())
    }
    async fn drain_one(&mut self, link: &Link, p: PendingWrite) -> Result<(), Error> {
        let now = now_ms();
        if now.saturating_sub(p.queued_ms) >= DAY {
            self.db(move |db| db.retry(&p, now, Some(GithubError::Offline)))
                .await?;
            self.changed("failed", Some(&link.view));
            return Ok(());
        }
        self.attempt(link, p).await
    }
    async fn attempt(&mut self, link: &Link, mut p: PendingWrite) -> Result<(), Error> {
        let now = now_ms();
        let attempts = p.attempts;
        if p.field == GithubField::Comment {
            // A process can exit after GitHub accepts a comment but before local settlement.
            p = self
                .db(move |db| {
                    if !db.retry(&p, now, Some(GithubError::Invalid))? {
                        return Err(rusqlite::Error::QueryReturnedNoRows);
                    }
                    p.attempts += 1;
                    Ok(p)
                })
                .await?;
        }
        let result = self.send_write(link, &p).await;
        match result {
            Ok(()) => {
                if self.db(move |db| db.settle(&p)).await? {
                    self.changed("written", Some(&link.view));
                }
                self.refresh(std::slice::from_ref(link)).await
            }
            Err(WriteError::Conflict(remote)) => {
                let conflict = self
                    .db(move |db| db.retry(&p, now, Some(GithubError::Invalid)))
                    .await?;
                if !conflict {
                    return Ok(());
                }
                self.apply(link, *remote, TitlePolicy::Preserve).await?;
                self.changed("title_conflict", Some(&link.view));
                Ok(())
            }
            Err(WriteError::Remote(e)) => {
                let retry = retry_deadline(p.queued_ms, attempts, now);
                let failure = match e {
                    Error::Offline
                    | Error::Unavailable
                    | Error::Rate(_)
                    | Error::SignedOut
                    | Error::Vault(_) => None,
                    _ => Some(github_error(e)),
                };
                self.db(move |db| db.retry(&p, retry, failure)).await?;
                self.changed(
                    if failure.is_some() {
                        "failed"
                    } else {
                        "queued"
                    },
                    Some(&link.view),
                );
                Err(e)
            }
        }
    }
    pub async fn retry_failed(&mut self, id: ResourceId, write_id: i64) -> Result<(), Error> {
        self.ensure_connected().await?;
        if write_id <= 0 {
            return Err(Error::Invalid);
        }
        let key = id.to_string();
        let link = self
            .links(None)
            .await?
            .into_iter()
            .find(|l| l.view.id == key)
            .ok_or(Error::NotFound)?;
        let p = self
            .db(move |db| db.failed(&key, write_id - 1, 1))
            .await?
            .pop()
            .filter(|p| p.id == write_id)
            .ok_or(Error::NotFound)?;
        if p.field == GithubField::Title && p.failure.as_deref() == Some("invalid") {
            return Err(Error::Forbidden);
        }
        self.wait_for_write().await;
        let result = self.attempt(&link, p).await;
        self.observe(result).await
    }
    async fn queued_state(&self, task: ResourceId, value: &str) -> Result<IssueState, Error> {
        if value != "closed" {
            return issue_state(value).ok_or(Error::Invalid);
        }
        let store: SharedStore = self.store.clone();
        let profile = self.profile;
        tokio::task::spawn_blocking(move || {
            let record = (ProfileSystem {
                store: &store,
                profile,
            })
            .record(&task.to_string())
            .map_err(|_| Error::Unavailable)?;
            match record.draft.content {
                ResourceContent::Task {
                    status: TaskState::Cancelled,
                    ..
                } => Ok(IssueState::NotPlanned),
                ResourceContent::Task {
                    status: TaskState::Done,
                    ..
                } => Ok(IssueState::Completed),
                _ => Err(Error::Invalid),
            }
        })
        .await
        .map_err(|_| Error::Unavailable)?
    }
    async fn send_write(&mut self, link: &Link, p: &PendingWrite) -> Result<(), WriteError> {
        let token = self.auth.token().await?;
        let data;
        let write = match p.field {
            GithubField::Title => {
                let known_base = link.view.synced_at.is_some_and(|at| at <= p.queued_ms);
                data = parse_title(
                    &p.value,
                    if known_base { &link.view.title } else { "" },
                    link.sync.remote_updated.as_deref().filter(|_| known_base),
                )?;
                let remote = self.fresh(link).await?;
                match title_decision(&data, &remote) {
                    TitleDecision::Done => return Ok(()),
                    TitleDecision::Conflict => return Err(WriteError::Conflict(Box::new(remote))),
                    TitleDecision::Write => Write::Title(&data.mine),
                }
            }
            GithubField::State => Write::State(self.queued_state(link.task, &p.value).await?),
            GithubField::Comment => Write::Comment(&p.value),
        };
        self.next_write = now_ms() + 1000;
        let result = self.api.write(&token, &link.view.item, write).await;
        self.next_write = now_ms() + 1000;
        Ok(result?)
    }
    async fn resolve(&mut self, id: ResourceId, keep: Keep) -> Result<(), Error> {
        let link = self
            .links(None)
            .await?
            .into_iter()
            .find(|l| l.view.id == id.to_string())
            .ok_or(Error::NotFound)?;
        let id = id.to_string();
        let write = self
            .db(move |db| {
                let mut after = 0;
                loop {
                    let rows = db.failed(&id, after, 100)?;
                    let count = rows.len();
                    if let Some(row) = rows.last() {
                        after = row.id;
                    }
                    if let Some(row) = rows.into_iter().find(|r| {
                        r.field == GithubField::Title && r.failure.as_deref() == Some("invalid")
                    }) {
                        return Ok(Some(row));
                    }
                    if count < 100 {
                        return Ok(None);
                    }
                }
            })
            .await?
            .ok_or(Error::NotFound)?;
        let fresh = self.fresh(&link).await?;
        match keep {
            Keep::Remote => {
                self.apply(&link, fresh, TitlePolicy::Remote).await?;
                self.db(move |db| db.settle(&write)).await?;
            }
            Keep::Mine => {
                let mine = parse_title(
                    &write.value,
                    &link.view.title,
                    link.sync.remote_updated.as_deref(),
                )?
                .mine;
                let value = title_entry(&mine, &fresh.title, Some(&fresh.updated));
                self.db(move |db| db.enqueue(&write.link, GithubField::Title, &value, now_ms()))
                    .await?;
            }
        }
        self.changed("resolved", Some(&link.view));
        Ok(())
    }
    async fn find_link(&self, task: ResourceId, id: ResourceId) -> Result<Link, Error> {
        self.links(Some(task))
            .await?
            .into_iter()
            .find(|l| l.view.id == id.to_string())
            .ok_or(Error::NotFound)
    }
    pub async fn prepare_merge(
        &mut self,
        task: ResourceId,
        id: ResourceId,
        method: MergeMethod,
    ) -> Result<MergeConfirmation, Error> {
        self.ensure_connected().await?;
        let link = self.find_link(task, id).await?;
        let token = self.auth.token().await?;
        let result = self.api.pull_preview(&token, &link.view.item).await;
        self.observe(result.as_ref().map(|_| ()).map_err(|e| *e))
            .await?;
        Ok(MergeConfirmation {
            profile: self.profile,
            task,
            id,
            method,
            preview: result?,
        })
    }
    async fn submit_merge(&mut self, confirmed: MergeConfirmation) -> Result<Link, Error> {
        if confirmed.profile != self.profile {
            return Err(Error::Forbidden);
        }
        self.ensure_connected().await?;
        let link = self.find_link(confirmed.task, confirmed.id).await?;
        self.wait_for_write().await;
        let token = self.auth.token().await?;
        let current = self.api.pull_preview(&token, &link.view.item).await;
        self.observe(current.as_ref().map(|_| ()).map_err(|e| *e))
            .await?;
        if current? != confirmed.preview {
            return Err(Error::Forbidden);
        }
        let result = self
            .api
            .merge_confirmed(
                &token,
                &link.view.item,
                confirmed.method,
                &confirmed.preview.head,
            )
            .await;
        self.next_write = now_ms() + 1000;
        self.observe(result).await?;
        self.next_links = 0;
        Ok(link)
    }

    pub async fn submit_confirmed_merge(
        &mut self,
        confirmed: MergeConfirmation,
    ) -> Result<(), Error> {
        self.submit_merge(confirmed).await.map(|_| ())
    }

    pub async fn merge_confirmed(&mut self, confirmed: MergeConfirmation) -> Result<(), Error> {
        let link = self.submit_merge(confirmed).await?;
        let result = self.refresh(&[link]).await;
        self.observe(result).await
    }
    async fn mark_read(&mut self, item: ResourceId) -> Result<(), Error> {
        let thread = self
            .db(move |db| db.notification_thread(item))
            .await?
            .ok_or(Error::NotFound)?;
        self.ensure_connected().await?;
        self.wait_for_write().await;
        let token = self.auth.token().await?;
        let result = self.api.mark_read(&token, &thread).await;
        self.next_write = now_ms() + 1000;
        self.observe(result).await
    }
    async fn wait_for_write(&self) {
        let delay = self.next_write.saturating_sub(now_ms()).clamp(0, 1000);
        if delay > 0 {
            tokio::time::sleep(std::time::Duration::from_millis(delay as u64)).await;
        }
    }
}

pub async fn locate_gh() -> Option<PathBuf> {
    #[cfg(feature = "work-runtime")]
    {
        use crate::work_connections::cli::{locate, Cli};
        tokio::task::spawn_blocking(|| locate(Cli::Gh))
            .await
            .ok()
            .flatten()
    }
    #[cfg(not(feature = "work-runtime"))]
    None
}

fn update(
    item: &GithubItem,
    area: Option<SpaceId>,
    task: Option<ResourceId>,
    author: Option<String>,
    reason: &str,
    title: &str,
    at: i64,
) -> InboxDraft {
    let repo = format!("{}/{}", item.owner, item.repo);
    InboxDraft {
        reason: None,
        kind: InboxKind::Update,
        source: InboxSource::GitHub {
            repo: repo.clone(),
            author: author.clone(),
        },
        area,
        area_name: None,
        task,
        task_title: None,
        title: title.into(),
        detail: format!(
            "https://github.com/{repo}/{}/{}",
            if item.kind == GithubKind::Pull {
                "pull"
            } else {
                "issues"
            },
            item.number
        ),
        untrusted: true,
        danger: false,
        options: {
            let mut options = Vec::new();
            if task.is_none() {
                options.push(InboxOption {
                    id: "make_task".into(),
                    label: OptionLabel::MakeTask,
                    tone: Tone::Neutral,
                    class: AnswerClass::Neutral,
                    once: true,
                    effect: InboxEffect::MakeTaskFromUpdate,
                });
            }
            options.push(InboxOption {
                id: "dismiss".into(),
                label: OptionLabel::Dismiss,
                tone: Tone::Neutral,
                class: AnswerClass::Neutral,
                once: true,
                effect: InboxEffect::Dismiss,
            });
            options
        },
        recommendation: (reason == "review_requested" && task.is_none()).then(|| Recommendation {
            option: "make_task".into(),
            reason: String::new(),
            by: RecommendedBy::System,
        }),
        group: Some(GroupKey::Github {
            repo,
            author,
            reason: reason.into(),
        }),
        created_at: at,
        expires_at: None,
    }
}
fn remote_state(
    view: &GithubLinkView,
    prior_reason: Option<&str>,
    remote: &Remote,
    task: TaskState,
) -> Option<TaskState> {
    if Some(remote.state) == view.state && prior_reason == remote.reason.as_deref() {
        return None;
    }
    match (view.item.kind, remote.state, remote.reason.as_deref()) {
        (_, GithubState::Open, _)
            if task.closed() && view.state.is_some_and(|s| s != GithubState::Open) =>
        {
            Some(TaskState::Ready)
        }
        (GithubKind::Pull, GithubState::Merged, _)
        | (GithubKind::Issue, GithubState::Closed, Some("completed")) => Some(TaskState::Done),
        (GithubKind::Issue, GithubState::Closed, Some("not_planned")) => Some(TaskState::Cancelled),
        _ => None,
    }
    .filter(|s| *s != task)
}
fn comment_activity(c: &zephium_github::model::Comment) -> Result<ActivityEntry, Error> {
    let author = c.author.as_ref().map_or("ghost", |a| &a.login);
    let mut entry = ActivityEntry {
        actor: ActivityActor::GitHub {
            login: author.into(),
        },
        at: c
            .created_at
            .parse::<jiff::Timestamp>()
            .map_err(|_| Error::Invalid)?
            .as_millisecond(),
        kind: ActivityKind::GithubComment {
            author: author.into(),
            body: String::new(),
            url: c.url.clone(),
        },
    };
    let overhead = serde_json::to_vec(&entry)
        .map_err(|_| Error::Invalid)?
        .len();
    let mut budget = 8192_usize.checked_sub(overhead).ok_or(Error::Invalid)?;
    let text = &c.body_text[..c.body_text.floor_char_boundary(4096)];
    let end = text
        .char_indices()
        .find_map(|(i, c)| {
            let escaped = match c {
                '\n' | '\r' | '\t' | '\x08' | '\x0c' | '"' | '\\' => 2,
                '\0'..='\x1f' => 6,
                _ => c.len_utf8(),
            };
            if escaped > budget {
                return Some(i);
            }
            budget -= escaped;
            None
        })
        .unwrap_or(text.len());
    if let ActivityKind::GithubComment { body, .. } = &mut entry.kind {
        body.push_str(&text[..end]);
    }
    Ok(entry)
}

fn unseen_comments<'a>(
    remote: &'a Remote,
    last: Option<&str>,
) -> &'a [zephium_github::model::Comment] {
    let start = last
        .and_then(|id| remote.comments.iter().position(|c| c.id == id))
        .map_or(0, |i| i + 1);
    &remote.comments[start..]
}
fn issue_state(value: &str) -> Option<IssueState> {
    match value {
        "open" => Some(IssueState::Open),
        "completed" => Some(IssueState::Completed),
        "not_planned" => Some(IssueState::NotPlanned),
        _ => None,
    }
}
pub fn github_error(e: Error) -> GithubError {
    match e {
        Error::Offline | Error::Unavailable => GithubError::Offline,
        Error::SignedOut | Error::Vault(_) => GithubError::Auth,
        Error::NotFound => GithubError::NotFound,
        Error::Forbidden => GithubError::Forbidden,
        Error::Rate(_) => GithubError::Rate,
        _ => GithubError::Invalid,
    }
}
fn rate_deadline(account: &Account, now: i64) -> Option<i64> {
    account
        .rate_reset_ms
        .filter(|&until| account.rate_remaining == Some(0) && until > now)
}
const DAY: i64 = 86_400_000;
fn retry_deadline(queued: i64, attempts: u32, now: i64) -> i64 {
    now.saturating_add((30_000_i64 << attempts.min(6)).min(1_800_000))
        .min(queued.saturating_add(DAY))
}
fn cadence(focused: bool, slow: bool) -> i64 {
    if slow {
        1_800_000
    } else if focused {
        180_000
    } else {
        600_000
    }
}
enum WriteError {
    Conflict(Box<Remote>),
    Remote(Error),
}
impl From<Error> for WriteError {
    fn from(e: Error) -> Self {
        Self::Remote(e)
    }
}
struct TitleEntry {
    mine: String,
    base: String,
    updated: Option<String>,
}
fn title_entry(mine: &str, base: &str, updated: Option<&str>) -> String {
    serde_json::json!({"mine":mine,"base":base,"updated":updated}).to_string()
}
fn parse_title(value: &str, base: &str, updated: Option<&str>) -> Result<TitleEntry, Error> {
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(value) {
        if let (Some(mine), Some(base)) = (v["mine"].as_str(), v["base"].as_str()) {
            return Ok(TitleEntry {
                mine: mine.into(),
                base: base.into(),
                updated: v["updated"].as_str().map(str::to_owned),
            });
        }
    }
    if !zephium_github::api::valid_title(value) {
        return Err(Error::Invalid);
    }
    Ok(TitleEntry {
        mine: value.into(),
        base: base.into(),
        updated: updated.map(str::to_owned),
    })
}
#[derive(PartialEq, Debug)]
enum TitleDecision {
    Done,
    Conflict,
    Write,
}
fn title_decision(entry: &TitleEntry, remote: &Remote) -> TitleDecision {
    if entry.mine == remote.title {
        TitleDecision::Done
    } else if entry.base != remote.title
        || entry
            .updated
            .as_deref()
            .and_then(|s| s.parse::<jiff::Timestamp>().ok())
            .zip(remote.updated.parse::<jiff::Timestamp>().ok())
            .is_some_and(|(base, observed)| observed < base)
    {
        TitleDecision::Conflict
    } else {
        TitleDecision::Write
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Environment {
    pub focused: bool,
    pub low_power: bool,
    pub network_generation: u64,
}

pub async fn run(
    worker: Arc<tokio::sync::Mutex<GithubSync>>,
    mut signals: tokio::sync::watch::Receiver<Environment>,
) {
    let mut previous = *signals.borrow();
    loop {
        let env = *signals.borrow_and_update();
        let deadline = {
            let mut sync = worker.lock().await;
            if env.network_generation != previous.network_generation
                || env.focused && !previous.focused
            {
                sync.network_or_focus_changed();
            }
            if env.low_power != previous.low_power || env.focused != previous.focused {
                let prior = cadence(previous.focused, previous.low_power || sync.api.rate.slow());
                let new = cadence(env.focused, env.low_power || sync.api.rate.slow());
                if sync.last_poll > 0 {
                    sync.next_notifications = sync.last_poll + new.max(sync.poll_floor);
                }
                if sync.next_links > 0 {
                    sync.next_links = sync.next_links.saturating_add(new - prior);
                }
            }
            sync.tick(env.focused, env.low_power).await.unwrap_or(None)
        };
        previous = env;
        if let Some(deadline) = deadline {
            let delay = deadline.saturating_sub(now_ms()).max(0) as u64;
            tokio::select! { _=tokio::time::sleep(std::time::Duration::from_millis(delay))=>(),r=signals.changed()=>if r.is_err(){return},}
        } else if signals.changed().await.is_err() {
            return;
        }
    }
}

#[cfg(test)]
mod github_tests {
    use super::*;
    use std::{
        collections::VecDeque,
        sync::{
            atomic::{AtomicUsize, Ordering},
            Mutex,
        },
    };
    use zephium_core::{
        ports::store::Store,
        profiles::ProfileKind,
        resources::{ResourceCommand, ResourceIntent, ResourceResponse},
        session::{PersistedProfile, PersistedSpace, SessionState},
    };
    use zephium_github::{
        auth::VaultError,
        transport::{Request, Response},
    };
    use zeroize::Zeroizing;

    const TOKEN: &str = "gho_inert00000000000000000000000";
    struct Memory {
        read: AtomicUsize,
        refuse: bool,
    }
    impl Vault for Memory {
        fn read(&self, _: ProfileId) -> Result<Zeroizing<Vec<u8>>, VaultError> {
            self.read.fetch_add(1, Ordering::Relaxed);
            if self.refuse {
                Err(VaultError::AwaitingApproval)
            } else {
                Ok(TOKEN.as_bytes().to_vec().into())
            }
        }
        fn write(&self, _: ProfileId, _: &[u8]) -> Result<(), VaultError> {
            Ok(())
        }
        fn remove(&self, _: ProfileId) -> Result<(), VaultError> {
            Ok(())
        }
    }
    #[derive(Default)]
    struct Fake {
        calls: AtomicUsize,
        replies: Mutex<VecDeque<Result<Response, Error>>>,
    }
    #[async_trait::async_trait]
    impl Transport for Fake {
        async fn send(&self, _: Request<'_>) -> Result<Response, Error> {
            self.calls.fetch_add(1, Ordering::Relaxed);
            self.replies
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or(Err(Error::Offline))
        }
    }
    impl Fake {
        fn push(&self, status: u16, value: serde_json::Value) {
            self.replies.lock().unwrap().push_back(Ok(Response {
                status,
                headers: Default::default(),
                body: serde_json::to_vec(&value).unwrap().into(),
            }))
        }
    }
    fn fixture(refuse: bool) -> (GithubSync, Arc<Fake>, Arc<Memory>) {
        store_fixture(SqliteStore::in_memory().unwrap(), refuse)
    }
    fn store_fixture(store: SqliteStore, refuse: bool) -> (GithubSync, Arc<Fake>, Arc<Memory>) {
        let db = Arc::new(store);
        let profile = ProfileId::generate();
        db.save_session(SessionState {
            profiles: vec![
                PersistedProfile {
                    id: profile,
                    name: "Test".into(),
                    kind: ProfileKind::Default,
                },
                PersistedProfile {
                    id: 2.into(),
                    name: "Other".into(),
                    kind: ProfileKind::Named,
                },
            ],
            spaces: vec![PersistedSpace {
                id: 1.into(),
                profile,
                name: "Area".into(),
                look: Default::default(),
            }],
            ..Default::default()
        });
        assert!(db.flush());
        db.github(profile, |db| {
            let mut a = db.account()?;
            a.state = AccountState::Connected;
            a.login = Some("octo".into());
            a.user_id = Some(7);
            db.save_account(&a)
        })
        .unwrap();
        let vault = Arc::new(Memory {
            read: AtomicUsize::new(0),
            refuse,
        });
        let fake = Arc::new(Fake::default());
        (
            GithubSync::new(profile, db, fake.clone(), vault.clone(), None),
            fake,
            vault,
        )
    }
    fn link(sync: &GithubSync) -> (ResourceId, ResourceId) {
        let store: SharedStore = sync.store.clone();
        let sys = ProfileSystem {
            store: &store,
            profile: sync.profile,
        };
        sys.adopt(vec![1.into()]).unwrap();
        let mutate = |intent| {
            sys.admit(
                ResourceCommand {
                    version: 1,
                    request_id: ResourceId::generate().to_string(),
                    intent,
                },
                super::super::tasks::Authority::person(),
                &[(1.into(), "Area".into())],
            )
            .unwrap()
        };
        let ResourceResponse::Applied { record, .. } = mutate(ResourceIntent::CaptureTask {
            text: "Issue #Area".into(),
            today: "2026-11-29".parse().unwrap(),
            now: 0,
            context: Default::default(),
        }) else {
            panic!()
        };
        let _ = mutate(ResourceIntent::Link {
            task: record.id.clone(),
            url: "https://github.com/o/r/issues/1".into(),
            title: None,
        });
        let task = ResourceId::parse(&record.id).unwrap();
        let link = sys.detail(&record.id).unwrap().github.remove(0);
        (task, ResourceId::parse(&link.id).unwrap())
    }
    #[tokio::test]
    async fn person_actions_refuse_unconfigured_stale_or_unconfirmed_requests() {
        let (mut sync, fake, vault) = fixture(false);
        assert_eq!(
            sync.person_call(Call::ConnectDevice).await,
            Reply::Error {
                error: ReplyError::NotConfigured
            }
        );
        assert!(matches!(
            sync.person_call(Call::Status).await,
            Reply::Status { .. }
        ));
        assert!(matches!(
            sync.person_call(Call::Merge {
                item: 1.into(),
                generation: "1".into(),
                option: "merge".into(),
                method: zephium_ipc::system::GithubMergeMethodV1::Squash
            })
            .await,
            Reply::Error {
                error: ReplyError::Github {
                    error: GithubError::Forbidden
                }
            }
        ));
        assert!(matches!(
            sync.person_call(Call::MarkRead {
                item: ResourceId::generate()
            })
            .await,
            Reply::Error { .. }
        ));
        assert_eq!(vault.read.load(Ordering::Relaxed), 0);
        assert_eq!(fake.calls.load(Ordering::Relaxed), 0);
        sync.client_id = Some("configured".into());
        fake.push(200,serde_json::json!({"verification_uri":VERIFICATION_PAGE,"device_code":"private","user_code":"TEST","expires_in":600,"interval":5}));
        let Reply::Device { flow, .. } = sync.person_call(Call::ConnectDevice).await else {
            panic!("expected device flow")
        };
        assert_eq!(
            sync.person_call(Call::CancelDevice {
                flow: ResourceId::generate()
            })
            .await,
            Reply::Error {
                error: ReplyError::Expired
            }
        );
        assert_eq!(
            sync.person_call(Call::PollDevice { flow }).await,
            Reply::Error {
                error: ReplyError::Pending
            }
        );
        assert!(matches!(
            sync.person_call(Call::CancelDevice { flow }).await,
            Reply::Status { .. }
        ));
        assert_eq!(
            sync.person_call(Call::PollDevice { flow }).await,
            Reply::Error {
                error: ReplyError::Expired
            }
        );
        assert_eq!(fake.calls.load(Ordering::Relaxed), 1);
    }

    #[tokio::test]
    async fn mark_read_resolves_only_the_profiles_open_notification_after_restart() {
        use zephium_core::inbox::InboxId;
        let dir = tempfile::tempdir().unwrap();
        let (sync, fake, vault) = store_fixture(SqliteStore::open(dir.path()).unwrap(), false);
        sync.notification(
            Notification {
                thread: "8635".into(),
                updated: "2026-11-29T11:02:03Z".into(),
                title: "Review".into(),
                reason: "mention".into(),
                item: zephium_core::github::parse("https://github.com/o/r/pull/1").unwrap(),
            },
            1.into(),
            None,
        )
        .await
        .unwrap();
        let profile = sync.profile;
        let item = {
            let shared: SharedStore = sync.store.clone();
            let sys = ProfileSystem {
                store: &shared,
                profile,
            };
            let SystemStoreReply::InboxPage { items, .. } = sys
                .system(SystemStoreCall::InboxPage {
                    section: Some(InboxKind::Update),
                    after: None,
                    limit: 5,
                })
                .unwrap()
            else {
                panic!()
            };
            let InboxId::Durable(item) = items[0].id else {
                panic!()
            };
            item
        };
        drop(sync);
        let db = Arc::new(SqliteStore::open(dir.path()).unwrap());
        let mut other = GithubSync::new(2.into(), db.clone(), fake.clone(), vault.clone(), None);
        assert_eq!(other.mark_read(item).await, Err(Error::NotFound));
        let mut reopened = GithubSync::new(profile, db, fake.clone(), vault.clone(), None);
        assert_eq!(
            reopened.mark_read(ResourceId::generate()).await,
            Err(Error::NotFound)
        );
        assert_eq!(fake.calls.load(Ordering::Relaxed), 0);
        assert_eq!(vault.read.load(Ordering::Relaxed), 0);
        assert_eq!(
            reopened
                .db(move |db| db.notification_thread(item))
                .await
                .unwrap()
                .as_deref(),
            Some("8635")
        );
        fake.push(205, serde_json::Value::Null);
        assert!(matches!(
            reopened.person_call(Call::MarkRead { item }).await,
            Reply::Status { .. }
        ));
        assert_eq!(fake.calls.load(Ordering::Relaxed), 1);
        let shared: SharedStore = reopened.store.clone();
        let sys = ProfileSystem {
            store: &shared,
            profile,
        };
        sys.system(SystemStoreCall::CloseInbox {
            id: item,
            expected_revision: 1,
            state: zephium_core::ports::store::InboxClose::Dismissed,
        })
        .unwrap();
        assert_eq!(reopened.mark_read(item).await, Err(Error::NotFound));
        assert_eq!(fake.calls.load(Ordering::Relaxed), 1);
    }

    #[tokio::test]
    async fn idle_has_no_deadline_vault_access_or_transport() {
        let (mut sync, fake, vault) = fixture(false);
        assert_eq!(sync.tick(true, false).await, Ok(None));
        assert_eq!(vault.read.load(Ordering::Relaxed), 0);
        assert_eq!(fake.calls.load(Ordering::Relaxed), 0);
    }
    #[tokio::test]
    async fn vault_pause_and_401_disarm_until_reconnect() {
        for (refuse, expected) in [(true, Paused::AwaitingApproval), (false, Paused::SignedOut)] {
            let (mut sync, fake, vault) = fixture(refuse);
            link(&sync);
            fake.push(401, serde_json::Value::Null);
            for _ in 0..3 {
                assert_eq!(sync.tick(true, false).await, Ok(None));
                sync.network_or_focus_changed();
            }
            assert_eq!(vault.read.load(Ordering::Relaxed), 1);
            assert_eq!(fake.calls.load(Ordering::Relaxed), usize::from(!refuse));
            assert!(
                matches!(sync.person_call(Call::Status).await,Reply::Status{state:Status::Paused,paused_reason:Some(reason),..} if reason==expected)
            );
        }
    }
    #[tokio::test]
    async fn two_connectivity_failures_park_until_signal() {
        let (mut sync, fake, _) = fixture(false);
        link(&sync);
        assert!(sync.tick(true, false).await.unwrap().is_some());
        assert_eq!(sync.tick(true, false).await, Ok(None));
        assert_eq!(sync.tick(true, false).await, Ok(None));
        assert_eq!(fake.calls.load(Ordering::Relaxed), 2);
        sync.network_or_focus_changed();
        assert!(sync.tick(true, false).await.unwrap().is_some());
        assert_eq!(fake.calls.load(Ordering::Relaxed), 3);
    }
    #[tokio::test]
    async fn person_outbox_coalesces_titles_keeps_comments_and_expires_old_work() {
        let (mut sync, fake, _) = fixture(false);
        let (task, id) = link(&sync);
        assert_eq!(
            sync.enqueue(
                &Actor::AgentBound {
                    session: "agent".into()
                },
                task,
                id,
                GithubField::Comment,
                "no"
            )
            .await,
            Err(Error::Forbidden)
        );
        for (field, text) in [
            (GithubField::Title, "first"),
            (GithubField::Title, "second"),
            (GithubField::Comment, "1"),
            (GithubField::Comment, "2"),
        ] {
            sync.enqueue(&Actor::You, task, id, field, text)
                .await
                .unwrap();
        }
        let pending = sync.db(|db| db.pending(i64::MAX, 100)).await.unwrap();
        assert_eq!(pending.len(), 3);
        assert_eq!(
            parse_title(&pending[0].value, "", None).unwrap().mine,
            "second"
        );
        let link = sync.links(Some(task)).await.unwrap().remove(0);
        let key = id.to_string();
        sync.db(move |db| db.enqueue(&key, GithubField::State, "open", now_ms() - DAY))
            .await
            .unwrap();
        let old = sync
            .db(|db| db.pending(now_ms() - DAY + 1000, 1))
            .await
            .unwrap()
            .remove(0);
        sync.drain_one(&link, old).await.unwrap();
        let key = id.to_string();
        assert_eq!(
            sync.db(move |db| db.failed(&key, 0, 10)).await.unwrap()[0]
                .failure
                .as_deref(),
            Some("offline")
        );
        assert_eq!(fake.calls.load(Ordering::Relaxed), 0);
    }
    fn remote() -> Remote {
        Remote {
            title: "Remote".into(),
            node: "N1".into(),
            state: GithubState::Closed,
            reason: Some("completed".into()),
            draft: false,
            author: Some("octo".into()),
            updated: "2026-11-29T11:00:00Z".into(),
            comments: Vec::new(),
            review_decision: None,
        }
    }
    #[test]
    fn github_comments_fit_both_text_and_serialized_activity_limits() {
        for text in ["a".repeat(8192), "🦊".repeat(2048), "\u{1f}".repeat(8192)] {
            let c = zephium_github::model::Comment {
                id: "A".into(),
                author: None,
                body_text: text.clone(),
                created_at: "2026-11-29T11:00:00Z".into(),
                url: "https://github.com/o/r/issues/1#issuecomment-1".into(),
            };
            let entry = comment_activity(&c).unwrap();
            let ActivityKind::GithubComment { body, .. } = &entry.kind else {
                panic!()
            };
            assert!(text.starts_with(body) && !body.is_empty() && body.len() <= 4096);
            let size = serde_json::to_vec(&entry).unwrap().len();
            assert!(size <= 8192);
            assert!(body.len() == 4096 || size > 8192 - 6);
        }
    }

    #[tokio::test]
    async fn remote_transitions_comments_and_title_conflicts() {
        let (sync, _, _) = fixture(false);
        let (task, _) = link(&sync);
        let mut link = sync.links(Some(task)).await.unwrap().remove(0);
        let mut r = remote();
        link.view.state = Some(GithubState::Open);
        assert_eq!(
            remote_state(&link.view, None, &r, TaskState::Ready),
            Some(TaskState::Done)
        );
        r.reason = Some("not_planned".into());
        assert_eq!(
            remote_state(&link.view, None, &r, TaskState::Ready),
            Some(TaskState::Cancelled)
        );
        link.view.item.kind = GithubKind::Pull;
        r.state = GithubState::Merged;
        assert_eq!(
            remote_state(&link.view, None, &r, TaskState::Running),
            Some(TaskState::Done)
        );
        r.state = GithubState::Closed;
        assert_eq!(remote_state(&link.view, None, &r, TaskState::Ready), None);
        r.state = GithubState::Open;
        link.view.state = Some(GithubState::Closed);
        assert_eq!(
            remote_state(&link.view, None, &r, TaskState::Done),
            Some(TaskState::Ready)
        );
        link.view.item.kind = GithubKind::Issue;
        let c = |id: &str| zephium_github::model::Comment {
            id: id.into(),
            author: None,
            body_text: "body".into(),
            created_at: "2026-11-29T00:00:00Z".into(),
            url: "https://github.com/o/r/issues/1#issuecomment-1".into(),
        };
        r.comments = vec![c("A"), c("B")];
        assert_eq!(unseen_comments(&r, Some("A")).len(), 1);
        assert_eq!(unseen_comments(&r, Some("B")).len(), 0);
        let mut t = TitleEntry {
            mine: "mine".into(),
            base: "old".into(),
            updated: None,
        };
        assert_eq!(title_decision(&t, &r), TitleDecision::Conflict);
        t.base = r.title.clone();
        assert_eq!(title_decision(&t, &r), TitleDecision::Write);
        t.mine = r.title.clone();
        assert_eq!(title_decision(&t, &r), TitleDecision::Done);
        sync.apply(&link, r, TitlePolicy::IfUnchanged)
            .await
            .unwrap();
        let shared: SharedStore = sync.store.clone();
        let sys = ProfileSystem {
            store: &shared,
            profile: sync.profile,
        };
        assert!(sys
            .detail(&task.to_string())
            .unwrap()
            .activity
            .entries
            .iter()
            .any(|a| matches!(a.kind, ActivityKind::GithubComment { .. })));
    }
    #[tokio::test]
    async fn foreign_profile_cannot_commit_even_a_cursor_only_refresh() {
        let (sync, fake, vault) = fixture(false);
        let (task, _) = link(&sync);
        let link = sync.links(Some(task)).await.unwrap().remove(0);
        sync.apply(&link, remote(), TitlePolicy::IfUnchanged)
            .await
            .unwrap();
        let synced = sync.links(Some(task)).await.unwrap().remove(0);
        let other = GithubSync::new(2.into(), sync.store.clone(), fake, vault, None);
        assert_eq!(
            other
                .apply(&synced, remote(), TitlePolicy::IfUnchanged)
                .await,
            Err(Error::NotFound)
        );
        assert_eq!(sync.links(Some(task)).await.unwrap()[0].view, synced.view);
    }
    #[tokio::test]
    async fn running_and_needs_you_get_an_update_instead_of_closing() {
        for state in [TaskState::Running, TaskState::NeedsYou] {
            let (sync, _, _) = fixture(false);
            let (task, _) = link(&sync);
            let shared: SharedStore = sync.store.clone();
            let sys = ProfileSystem {
                store: &shared,
                profile: sync.profile,
            };
            let record = sys.record(&task.to_string()).unwrap();
            let mut draft = record.draft;
            let ResourceContent::Task { status, area, .. } = &mut draft.content else {
                panic!()
            };
            *status = state;
            *area = Some(1.into());
            sys.resource(zephium_core::resources::ResourceCall::Mutate {
                command: Box::new(ResourceCommand {
                    version: 1,
                    request_id: ResourceId::generate().to_string(),
                    intent: ResourceIntent::Replace {
                        id: record.id,
                        expected_revision: record.revision,
                        draft,
                    },
                }),
            })
            .unwrap();
            let link = sync.links(Some(task)).await.unwrap().remove(0);
            sync.apply(&link, remote(), TitlePolicy::Preserve)
                .await
                .unwrap();
            assert!(
                matches!(sys.record(&task.to_string()).unwrap().draft.content, ResourceContent::Task { status, .. } if status == state)
            );
            let revision = sys.record(&task.to_string()).unwrap().revision;
            sync.apply(&link, remote(), TitlePolicy::Preserve)
                .await
                .unwrap();
            assert_eq!(sys.record(&task.to_string()).unwrap().revision, revision);
            let SystemStoreReply::InboxPage { items, .. } = sys
                .system(SystemStoreCall::InboxPage {
                    section: Some(InboxKind::Update),
                    after: None,
                    limit: 10,
                })
                .unwrap()
            else {
                panic!()
            };
            assert_eq!(items.len(), 1);
            assert!(items[0].body.untrusted && items[0].body.task == Some(task));
        }
    }
    #[tokio::test]
    async fn ambiguous_comment_is_held_and_cannot_be_replayed_by_background() {
        let (mut sync, fake, _) = fixture(false);
        let (task, id) = link(&sync);
        sync.enqueue(&Actor::You, task, id, GithubField::Comment, "comment")
            .await
            .unwrap();
        fake.replies
            .lock()
            .unwrap()
            .push_back(Err(Error::OutcomeUnknown));
        let link = sync.links(Some(task)).await.unwrap().remove(0);
        let p = sync
            .db(|db| db.pending(i64::MAX, 1))
            .await
            .unwrap()
            .remove(0);
        assert_eq!(sync.drain_one(&link, p).await, Err(Error::OutcomeUnknown));
        let key = id.to_string();
        assert_eq!(
            sync.db(move |db| Ok((db.pending(i64::MAX, 1)?.len(), db.failed(&key, 0, 1)?.len())))
                .await
                .unwrap(),
            (0, 1)
        );
        assert_eq!(fake.calls.load(Ordering::Relaxed), 1);
    }
    #[tokio::test]
    async fn refresh_requests_three_batches_for_120_resolved_links() {
        let (mut sync, fake, vault) = fixture(false);
        let mut links = Vec::new();
        for n in 1..=120 {
            let id: ResourceId = (n as u128).into();
            links.push(Link {
                task: id,
                view: GithubLinkView {
                    id: id.to_string(),
                    item: zephium_core::github::parse(&format!(
                        "https://github.com/o/r/issues/{n}"
                    ))
                    .unwrap(),
                    title: String::new(),
                    state: None,
                    draft: false,
                    author: None,
                    synced_at: None,
                    error: None,
                },
                sync: SyncState {
                    node: Some(format!("N{n}")),
                    state_reason: None,
                    remote_updated: None,
                    last_comment: None,
                },
            });
        }
        for count in [50, 50, 20] {
            fake.push(
                200,
                serde_json::json!({"data":{"nodes":vec![serde_json::Value::Null;count]}}),
            );
        }
        sync.refresh(&links).await.unwrap();
        assert_eq!(fake.calls.load(Ordering::Relaxed), 3);
        assert_eq!(vault.read.load(Ordering::Relaxed), 1);
    }
    #[tokio::test]
    async fn title_conflicts_survive_restart_and_both_resolutions_use_fresh_remote() {
        for keep in [Keep::Remote, Keep::Mine] {
            let (mut sync, fake, _) = fixture(false);
            let (task, id) = link(&sync);
            let initial = sync.links(Some(task)).await.unwrap().remove(0);
            let base = Remote {
                title: "base".into(),
                state: GithubState::Open,
                reason: None,
                updated: "2026-11-28T00:00:00Z".into(),
                ..remote()
            };
            sync.apply(&initial, base, TitlePolicy::Preserve)
                .await
                .unwrap();
            sync.enqueue(&Actor::You, task, id, GithubField::Title, "mine")
                .await
                .unwrap();
            let response = serde_json::json!({"data":{"nodes":[{"__typename":"Issue","number":1,"repository":{"nameWithOwner":"o/r"},"id":"N1","title":"remote",
                "state":"OPEN","updatedAt":"2026-11-29T00:00:00Z","comments":{"nodes":[]}}]}});
            fake.push(200, response.clone());
            let link = sync.links(Some(task)).await.unwrap().remove(0);
            let p = sync
                .db(|db| db.pending(i64::MAX, 1))
                .await
                .unwrap()
                .remove(0);
            sync.drain_one(&link, p).await.unwrap();
            assert_eq!(fake.calls.load(Ordering::Relaxed), 1);
            let key = id.to_string();
            assert_eq!(
                sync.db(move |db| db.failed(&key, 0, 5))
                    .await
                    .unwrap()
                    .len(),
                1
            );
            assert_eq!(
                sync.links(Some(task)).await.unwrap()[0].view.title,
                "remote"
            );
            let mut reopened = GithubSync::new(
                sync.profile,
                sync.store.clone(),
                fake.clone(),
                Arc::new(Memory {
                    read: AtomicUsize::new(0),
                    refuse: false,
                }),
                None,
            );
            fake.push(200, response);
            reopened.resolve(id, keep).await.unwrap();
            assert_eq!(fake.calls.load(Ordering::Relaxed), 2);
            let pending = reopened.db(|db| db.pending(i64::MAX, 2)).await.unwrap();
            match keep {
                Keep::Remote => {
                    assert!(pending.is_empty());
                    let shared: SharedStore = reopened.store.clone();
                    assert_eq!(
                        ProfileSystem {
                            store: &shared,
                            profile: reopened.profile
                        }
                        .record(&task.to_string())
                        .unwrap()
                        .draft
                        .title,
                        "remote"
                    );
                }
                Keep::Mine => {
                    let value = parse_title(&pending[0].value, "", None).unwrap();
                    assert_eq!(
                        (value.mine.as_str(), value.base.as_str()),
                        ("mine", "remote")
                    );
                }
            }
        }
    }
    #[test]
    fn github_cadence_backoff_and_reply_secrecy() {
        assert_eq!(
            [
                cadence(true, false),
                cadence(false, false),
                cadence(true, true)
            ],
            [180_000, 600_000, 1_800_000]
        );
        assert_eq!(retry_deadline(0, 0, 5000), 35000);
        assert_eq!(retry_deadline(0, 1, 0), 60000);
        assert_eq!(retry_deadline(0, 99, 0), 1800000);
        assert_eq!(retry_deadline(0, 9, DAY - 1), DAY);
        for reply in [
            Reply::Connected {
                login: "octo".into(),
            },
            Reply::Device {
                user_code: "ABCD-1234".into(),
                verification_uri: VERIFICATION_PAGE.into(),
                flow: 1.into(),
                expires_in: 60,
            },
            Reply::Status {
                state: Status::Paused,
                login: None,
                paused_reason: Some(Paused::Missing),
            },
            Reply::Error {
                error: ReplyError::Unavailable,
            },
        ] {
            let wire = serde_json::to_string(&reply).unwrap();
            assert!(!wire.contains(TOKEN));
            assert!(!wire.contains("device_code"));
            assert!(!wire.contains("access_token"));
        }
    }
}
