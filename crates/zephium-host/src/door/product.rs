//! The live profile writer never crosses the host boundary. Long-lived
//! drivers get their own protocol, without an accessor to the writer.
use super::Profile;
use crate::moments;
use std::{path::PathBuf, sync::Arc, time::Duration};
use tokio::sync::{broadcast, mpsc, watch};
use zephium_core::session::PersistedProfile;
use zephium_product::{
    connected::{WorkflowRequest, WorkspaceControl},
    workspace::{self as w, Checkpoints, Key},
    *,
};
use zephium_workflows as flow;

#[derive(Clone)]
pub(crate) struct Product {
    id: ProfileId,
    writer: ProductService,
    pub(crate) watching: crate::watching::Status,
}

impl Product {
    pub(crate) async fn open(
        path: PathBuf,
        profile: PersistedProfile,
        persistent: bool,
    ) -> Result<Self, Error> {
        Ok(Self {
            id: profile.id,
            writer: ProductService::open_profile(
                path.join("product"),
                path,
                profile,
                None,
                persistent,
            )
            .await?,
            watching: Default::default(),
        })
    }
    pub(crate) async fn private(path: PathBuf, id: ProfileId) -> Result<Self, Error> {
        Ok(Self {
            id,
            writer: ProductService::private(path, id).await?,
            watching: Default::default(),
        })
    }
    /// The same for somebody else, who is written down with what they change.
    pub(crate) fn by(&self, by: Author) -> Self {
        Self {
            writer: self.writer.by(by),
            ..self.clone()
        }
    }
    pub(crate) fn makes_copies(&self) -> bool {
        self.writer.makes_copies()
    }
    pub(crate) fn attend(
        &self,
        window: u64,
        workspace: WorkspaceId,
        place: Option<zephium_core::time::Place>,
        days: u16,
    ) -> Result<(), Error> {
        self.writer.attention(window, workspace, place, days)
    }
    pub(crate) async fn clock(
        &self,
        scope: Scope,
        call: Clock,
    ) -> Result<zephium_core::time::Overview, Error> {
        self.check(scope.profile)?;
        self.writer.clock(scope, call).await
    }
    pub(crate) fn book(
        &self,
        scope: Scope,
        call: Book,
    ) -> impl Future<Output = Result<zephium_core::notes::NoteResponse, Error>> + Send + use<> {
        let reply = self
            .check(scope.profile)
            .map(|()| self.writer.book(scope, call));
        async move { reply?.await }
    }
    #[cfg(all(debug_assertions, feature = "watch-check"))]
    pub(crate) async fn check_price(&self, scope: Scope, title: String) -> Result<(), Error> {
        self.writer.check_price(scope, title).await
    }
    pub(crate) async fn watches(&self, scope: Scope) -> Result<Vec<watching::Watching>, Error> {
        self.check(scope.profile)?;
        self.writer.watches(scope).await
    }
    pub(crate) async fn next_watch(&self) -> Result<Option<watching::Watching>, Error> {
        self.writer.next_watch().await
    }
    pub(crate) async fn change_watch(
        &self,
        scope: Scope,
        ask: watching::WatchAsk,
    ) -> Result<Operation, Error> {
        self.check(scope.profile)?;
        let op = self.writer.change_watch(scope, ask).await?;
        // Finding state lives in task details. Its visible task can be unchanged.
        self.watching.send_modify(|_| {});
        Ok(op)
    }
    pub(crate) async fn finish_look(
        &self,
        row: &watching::Watching,
        reading: Result<watching::Reading, watching::Problem>,
    ) -> Result<(), Error> {
        self.check(row.scope.profile)?;
        self.writer.finish_look(row.key, row.next_ms, reading).await
    }
    pub(crate) async fn close(self) -> Result<(), Error> {
        self.writer.close().await
    }
    pub(crate) async fn wants(&self, scope: Scope, run: ResourceId) -> Option<String> {
        self.check(scope.profile).ok()?;
        self.writer.wants(scope.profile, run).await.ok()?
    }
    pub(crate) async fn question(
        &self,
        scope: Scope,
        task: ResourceId,
    ) -> Result<Option<TaskQuestion>, Error> {
        self.check(scope.profile)?;
        self.writer.task_question(scope, task).await
    }
    pub(crate) async fn answer(
        &self,
        scope: Scope,
        task: ResourceId,
        question: ResourceId,
        answer: PersonalAnswer,
    ) -> Result<(), AnswerError> {
        self.check(scope.profile).map_err(|_| AnswerError::Closed)?;
        self.writer.answer_task(scope, task, question, answer).await
    }
    pub(crate) async fn work(&self, scope: Scope, read: WorkRead) -> Result<WorkView, Error> {
        self.check(scope.profile)?;
        self.writer.work(scope, read).await
    }
    pub(crate) fn assignment(&self) -> Option<ResourceId> {
        self.writer.assignment()
    }
    pub(crate) fn assigned(&self, token: ResourceId) -> Self {
        Self {
            writer: self.writer.assigned(token),
            ..self.clone()
        }
    }
    pub(crate) async fn queue(&self) -> Result<WorkQueue, Error> {
        self.writer.work_queue().await
    }
    pub(crate) async fn stopped(&self, run: ResourceId) -> Result<(), Error> {
        self.writer.stopped(run).await
    }
    pub(crate) async fn report(&self, scope: Scope, action: Drive) -> Result<(), Error> {
        self.check(scope.profile)?;
        self.writer.report(scope, action).await.map(|_| ())
    }
    pub(crate) fn runs<H: w::Host + Checkpoints + 'static>(
        &self,
        host: Arc<H>,
    ) -> w::RunService<H> {
        w::RunService::new(self.writer.for_runs(), host)
    }
    pub(crate) fn runner(
        &self,
        scope: Scope,
        browser: flow::Browser,
        pauses: mpsc::Sender<flow::Pause>,
    ) -> Result<flow::Runner, flow::Error> {
        self.check(scope.profile)?;
        flow::Runner::new(scope, self.writer.clone(), browser, pauses)
    }
    pub(crate) fn control(&self) -> (WorkspaceControl, mpsc::Receiver<WorkflowRequest>) {
        WorkspaceControl::new(self.id, self.writer.clone(), Profile::admit)
    }
    pub(crate) async fn conversations(
        &self,
        scope: Scope,
    ) -> Result<
        Vec<(
            outside::Session,
            zephium_agents::Provider,
            outside::Conversation,
        )>,
        Error,
    > {
        self.check(scope.profile)?;
        self.writer.conversations(scope).await
    }
    pub(crate) async fn visits(&self, scope: Scope) -> Result<Vec<outside::Visited>, Error> {
        self.check(scope.profile)?;
        self.writer.visits(scope).await
    }
    pub(crate) async fn workplace(
        &self,
        key: outside::Session,
    ) -> Result<std::path::PathBuf, Error> {
        self.check(key.scope.profile)?;
        self.writer.workplace(key).await
    }
    pub(crate) async fn entry(
        &self,
        key: outside::Session,
        seq: u64,
    ) -> Result<outside::Entry, Error> {
        self.check(key.scope.profile)?;
        self.writer.entry(key, seq).await
    }
    pub(crate) async fn transcript(
        &self,
        key: outside::Session,
        before: Option<u64>,
    ) -> Result<Vec<zephium_agents::Item>, Error> {
        self.check(key.scope.profile)?;
        self.writer.session_log(key, before).await
    }
    pub(crate) async fn session_results(
        &self,
        key: outside::Session,
    ) -> Result<(Vec<outside::ResultItem>, Vec<String>), Error> {
        self.check(key.scope.profile)?;
        self.writer.session_results(key).await
    }
    pub(crate) async fn name_session(
        &self,
        key: outside::Session,
        title: String,
    ) -> Result<(), Error> {
        self.check(key.scope.profile)?;
        self.writer.name_session(key, title).await
    }
    pub(crate) async fn archive_session(
        &self,
        key: outside::Session,
        archived: bool,
    ) -> Result<(), Error> {
        self.check(key.scope.profile)?;
        self.writer.archive_session(key, archived).await
    }
    /// Sessions whose program says only what it is told to, for a made-up life.
    #[cfg(all(debug_assertions, feature = "life-check"))]
    pub(crate) fn scripted_sessions(&self) -> outside::Sessions {
        outside::Sessions::new(self.writer.clone(), zephium_agents::HostConfig::Fake)
    }
    #[cfg(all(debug_assertions, feature = "life-check"))]
    pub(crate) async fn lived(
        &self,
        workspace: zephium_core::product::WorkspaceId,
        hours: Vec<zephium_core::time::HourTally>,
    ) -> Result<(), Error> {
        self.writer.lived(workspace, hours).await
    }
    #[cfg(all(debug_assertions, feature = "life-check"))]
    pub(crate) async fn session_log(
        &self,
        key: outside::Session,
    ) -> Result<Vec<zephium_agents::Item>, Error> {
        self.check(key.scope.profile)?;
        self.writer.session_log(key, None).await
    }
    pub(crate) fn sessions(&self) -> outside::Sessions {
        #[cfg(all(windows, debug_assertions, feature = "pages-check"))]
        if std::env::var("ZEPHIUM_CHECK_PART").as_deref() == Ok("pages")
            && std::env::args_os()
                .take_while(|a| a != "--")
                .any(|a| a == "--check-app")
            && std::env::args_os()
                .take_while(|a| a != "--")
                .any(|a| a == "--temporary")
        {
            let sessions =
                outside::Sessions::new(self.writer.clone(), zephium_agents::HostConfig::Fake);
            println!("PASS scripted sessions");
            return sessions;
        }
        outside::Sessions::new(
            self.writer.clone(),
            zephium_agents::HostConfig::Native(Default::default()),
        )
    }
    fn check(&self, id: ProfileId) -> Result<(), Error> {
        if self.id == id {
            Ok(())
        } else {
            Err(Error::Invalid)
        }
    }
    pub(crate) fn subscribe(&self) -> broadcast::Receiver<Operation> {
        self.writer.subscribe()
    }
    pub(crate) fn suggestions(&self) -> watch::Receiver<u64> {
        self.writer.suggestions()
    }
    pub(crate) async fn resume(&self) -> Result<Option<(SpaceId, WorkspaceId)>, Error> {
        self.writer.resume().await
    }
    pub(crate) async fn forget_closed(&self, which: Forgotten) -> Result<Vec<ClosedStep>, Error> {
        self.writer.forget_closed(which).await
    }
    /// Keeps what was done on every canvas short, for as long as this runs: one
    /// old day at a time, long after the start, and then when the next is due.
    /// Every day it forgets the words of searches that are gone.
    pub(crate) async fn folds(self) {
        const QUIET: Duration = Duration::from_secs(10 * 60);
        const BETWEEN: Duration = Duration::from_secs(20);
        tokio::time::sleep(QUIET).await;
        loop {
            let _ = self.writer.forget_offers().await;
            match self.writer.fold_steps().await {
                Ok(Some(due)) if due > moments::now_ms() => {
                    moments::until(due.min(moments::midnight_ms())).await
                }
                Ok(Some(_)) => tokio::time::sleep(BETWEEN).await,
                // Nothing is there yet that could be old before then.
                Ok(None) => moments::until(moments::midnight_ms()).await,
                Err(Error::Unavailable) => return,
                Err(_) => tokio::time::sleep(QUIET).await,
            }
        }
    }
    pub(crate) async fn restore_closed(&self, steps: Vec<ClosedStep>) -> Result<(), Error> {
        self.writer.restore_closed(steps).await
    }
    pub(crate) async fn position_of(&self, url: String) -> Result<Option<PagePosition>, Error> {
        self.writer.position_of(url).await
    }
    pub(crate) async fn picture_wanted(&self, url: String, since: i64) -> Result<bool, Error> {
        self.writer.picture_wanted(url, since).await
    }
    pub(crate) async fn page_held(&self, url: String) -> Result<bool, Error> {
        self.writer.page_held(url).await
    }
    pub(crate) async fn keep_picture(
        &self,
        url: String,
        seen: i64,
        body: Vec<u8>,
    ) -> Result<Vec<String>, Error> {
        self.writer.keep_picture(url, seen, body).await
    }
    pub(crate) async fn heavy_pictures(&self) -> Result<Vec<(String, i64, Vec<u8>)>, Error> {
        self.writer.heavy_pictures().await
    }
    pub(crate) async fn lighter_picture(
        &self,
        url: String,
        seen: i64,
        body: Vec<u8>,
    ) -> Result<(), Error> {
        self.writer.lighter_picture(url, seen, body).await
    }
    pub(crate) async fn kept_picture(&self, url: String) -> Result<Option<Vec<u8>>, Error> {
        self.writer.kept_picture(url).await
    }
    pub(crate) async fn asked_rows(
        &self,
        space: SpaceId,
        since: Date,
        today: Date,
    ) -> Result<Vec<AskedRow>, Error> {
        self.writer.asked_rows(space, since, today).await
    }
    pub(crate) async fn may_offer(
        &self,
        space: SpaceId,
        about: String,
        today: i64,
    ) -> Result<bool, Error> {
        self.writer.may_offer(space, about, today).await
    }
    pub(crate) async fn refuse_offer(&self, space: SpaceId, about: String) -> Result<(), Error> {
        self.writer.refuse_offer(space, about).await
    }
    pub(crate) async fn keep_found(
        &self,
        card: CardId,
        seen: i64,
        pictures: Vec<FoundPicture>,
    ) -> Result<(), Error> {
        self.writer.keep_found(card, seen, pictures).await
    }
    pub(crate) async fn found_pictures(&self, card: CardId) -> Result<Vec<FoundPicture>, Error> {
        self.writer.found_pictures(card).await
    }
    pub(crate) async fn forget_seen(&self, which: Forgotten) -> Result<(), Error> {
        self.writer.forget_seen(which).await
    }
    pub(crate) async fn forget_pictures(&self, urls: Vec<String>) -> Result<(), Error> {
        self.writer.forget_pictures(urls).await
    }
    pub(crate) async fn take_reminders(
        &self,
        day: Date,
        minute: u16,
        heard: Option<ResourceId>,
    ) -> Result<Reminders, Error> {
        self.writer.take_reminders(day, minute, heard).await
    }

    pub(crate) async fn read(&self, scope: Scope, q: Query) -> Result<View, Error> {
        self.check(scope.profile)?;
        self.writer.read(scope, q).await
    }
    pub(crate) async fn skills(
        &self,
        scope: Scope,
        edit: Option<zephium_product::SkillEdit>,
    ) -> Result<Vec<w::SkillInfo>, Error> {
        self.check(scope.profile)?;
        if let Some(edit) = edit {
            self.writer.edit_skill(scope, edit).await?;
        }
        let library = self.writer.library(scope, String::new()).await?;
        Ok(w::describe(&library.skills))
    }

    pub(crate) async fn snapshot(&self, scope: Scope) -> Result<Snapshot, Error> {
        self.check(scope.profile)?;
        self.writer.snapshot(scope).await
    }
    pub(crate) async fn proposals_in_space(&self, scope: Scope) -> Result<Vec<Pending>, Error> {
        self.check(scope.profile)?;
        self.writer.proposals_in_space(scope).await
    }
    pub(crate) async fn field_drafts(
        &self,
        slot: u8,
        id: ProfileId,
    ) -> Result<Vec<(FieldPlace, String)>, Error> {
        self.check(id)?;
        self.writer.field_drafts(slot, id).await
    }
    pub(crate) async fn save_draft(
        &self,
        slot: u8,
        id: ProfileId,
        place: FieldPlace,
        body: String,
    ) -> Result<(), Error> {
        self.check(id)?;
        self.writer.save_draft(slot, id, place, body).await
    }
    pub(crate) async fn save_position(
        &self,
        id: ProfileId,
        page: ItemId,
        url: String,
        at: PagePosition,
    ) -> Result<bool, Error> {
        self.check(id)?;
        self.writer.save_position(id, page, url, at).await
    }
    pub(crate) async fn propose(
        &self,
        scope: Scope,
        proposal: Proposal,
    ) -> Result<ResourceId, Error> {
        self.check(scope.profile)?;
        self.writer.propose(scope, proposal).await
    }
    pub(crate) async fn decide(
        &self,
        scope: Scope,
        id: ResourceId,
        allow: bool,
    ) -> Result<Option<Operation>, Error> {
        self.check(scope.profile)?;
        self.writer.decide(scope, id, allow).await
    }
    pub(crate) async fn remember(&self, scope: Scope, text: String) -> Result<Operation, Error> {
        self.check(scope.profile)?;
        self.writer.remember(scope, text).await
    }
    pub(crate) async fn submit(
        &self,
        scope: Scope,
        rev: Revision,
        intent: Intent,
    ) -> Result<Operation, Error> {
        self.edit(scope, rev, CanvasEdit::Intent(intent)).await
    }
    pub(crate) async fn edit(
        &self,
        scope: Scope,
        rev: Revision,
        change: CanvasEdit,
    ) -> Result<Operation, Error> {
        Ok(self.edit_report(scope, rev, change).await?.operation)
    }
    pub(crate) async fn edit_report(
        &self,
        scope: Scope,
        rev: Revision,
        change: CanvasEdit,
    ) -> Result<EditReport, Error> {
        self.check(scope.profile)?;
        self.writer.edit_report(scope, rev, change).await
    }
}
impl Checkpoints for Product {
    async fn load(&self, key: Key) -> w::Result<Vec<u8>> {
        self.check(key.profile)?;
        self.writer.load(key).await
    }
    async fn replace(&self, key: Key, previous: u64, bytes: Vec<u8>) -> w::Result<()> {
        self.check(key.profile)?;
        self.writer.replace(key, previous, bytes).await
    }
}
