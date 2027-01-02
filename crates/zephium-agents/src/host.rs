use crate::*;
use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::sync::mpsc;

const LIVE_LIMIT: usize = 5;
const ITEM_LIMIT: usize = 2_000;
const TEXT_LIMIT: usize = 256 * 1024;
const HISTORY_BYTES: usize = 16 * 1024 * 1024;

#[derive(Default)]
struct Session {
    /// What a scripted one answers with.
    #[cfg(all(debug_assertions, feature = "life-check"))]
    reply: Option<String>,
    items: VecDeque<(Item, usize)>,
    bytes: usize,
    seq: u64,
}

impl Session {
    fn push(&mut self, turn: &TurnId, body: ItemBody, text_len: usize) -> Item {
        self.seq += 1;
        let rev = if matches!(body, ItemBody::Agent { .. }) {
            2
        } else {
            1
        };
        let item = Item {
            id: ItemId(self.seq.to_string()),
            turn: turn.clone(),
            seq: self.seq,
            rev,
            status: ItemStatus::Done,
            body,
            parent: None,
        };
        let bytes = item.id.0.len() + turn.0.len() + text_len;
        self.items.push_back((item.clone(), bytes));
        self.bytes += bytes;
        while self.items.len() > ITEM_LIMIT || self.retained_bytes() > HISTORY_BYTES {
            self.bytes -= self.items.pop_front().expect("nonempty history").1;
        }
        item
    }

    fn retained_bytes(&self) -> usize {
        self.bytes + self.items.capacity() * size_of::<(Item, usize)>()
    }

    fn turn(&mut self, input: TurnInput, focused: bool, out: &mut Vec<SessionEvent>) {
        let turn = TurnId((self.seq + 1).to_string());
        let len = input.text.len();
        let user = self.push(
            &turn,
            ItemBody::User {
                text: input.text,
                attachments: input.attachments,
                handoff: input.handoff,
            },
            len,
        );
        let reply = "Fake reply".to_owned();
        #[cfg(all(debug_assertions, feature = "life-check"))]
        let reply = self.reply.clone().unwrap_or(reply);
        let agent = self.push(
            &turn,
            ItemBody::Agent {
                markdown: reply.clone(),
            },
            reply.len(),
        );
        out.extend([
            SessionEvent::TurnStarted { turn: turn.clone() },
            SessionEvent::State(State::Working { turn: turn.clone() }),
            SessionEvent::Item(user),
            SessionEvent::Item(Item {
                status: ItemStatus::Running,
                rev: 1,
                parent: None,
                body: ItemBody::Agent {
                    markdown: String::new(),
                },
                ..agent.clone()
            }),
        ]);
        if focused {
            out.push(SessionEvent::Delta {
                item: agent.id.clone(),
                append: reply,
            });
        }
        out.extend([
            SessionEvent::Item(agent),
            SessionEvent::TurnEnded {
                turn,
                outcome: TurnOutcome::Completed,
            },
            SessionEvent::State(State::Ready { awake: true }),
        ]);
    }
}

#[derive(Default)]
struct Sessions {
    /// What the next scripted session answers with.
    #[cfg(all(debug_assertions, feature = "life-check"))]
    reply: Option<String>,
    live: HashMap<SessionId, Session>,
    focus: Option<SessionId>,
    closed: bool,
}

enum Batch {
    Events(SessionId, Vec<SessionEvent>),
    Finish(tokio::sync::oneshot::Sender<()>),
}

struct Output {
    tx: mpsc::Sender<Batch>,
    worker: tokio::task::AbortHandle,
}

impl Drop for Output {
    fn drop(&mut self) {
        self.worker.abort();
    }
}

pub struct StartReceipt(
    pub(crate) Option<tokio::sync::oneshot::Receiver<Result<(), StartRefusal>>>,
);
impl StartReceipt {
    pub async fn ready(self) -> Result<(), StartRefusal> {
        match self.0 {
            Some(reply) => reply.await.unwrap_or(Err(StartRefusal::Unavailable)),
            None => Ok(()),
        }
    }
}

#[derive(Clone)]
pub struct AgentHost {
    custom: Option<locate::Located>,
    archive: Option<Arc<dyn ItemArchive>>,
    sessions: Arc<Mutex<Sessions>>,
    output: Option<Arc<Output>>,
    native: Option<Arc<runtime::Runtime>>,
}

impl AgentHost {
    pub fn new(config: HostConfig, events: mpsc::Sender<HostEvent>) -> Self {
        let sessions: Arc<Mutex<Sessions>> = Arc::default();
        let native = if let HostConfig::Native(settings) = &config {
            Some(Arc::new(runtime::Runtime::new(
                settings.clone(),
                events.clone(),
            )))
        } else {
            None
        };
        let output = (config == HostConfig::Fake).then(|| {
            let (tx, mut rx) = mpsc::channel::<Batch>(LIVE_LIMIT);
            let state = Arc::clone(&sessions);
            let worker = tokio::spawn(async move {
                while let Some(message) = rx.recv().await {
                    let (id, batch) = match message {
                        Batch::Events(id, batch) => (id, batch),
                        Batch::Finish(done) => {
                            let _ = done.send(());
                            return;
                        }
                    };
                    for event in batch {
                        let cosmetic = matches!(event, SessionEvent::Delta { .. });
                        let event = HostEvent::Session {
                            id: id.clone(),
                            event,
                        };
                        if cosmetic {
                            if state.lock().expect("session lock").focus.as_ref() == Some(&id) {
                                let _ = events.try_send(event);
                            }
                        } else if events.send(event).await.is_err() {
                            return;
                        }
                    }
                }
            });
            Arc::new(Output {
                tx,
                worker: worker.abort_handle(),
            })
        });
        Self {
            custom: None,
            archive: None,
            sessions,
            output,
            native,
        }
    }

    /// What a scripted session says next, for a made-up life.
    #[cfg(all(debug_assertions, feature = "life-check"))]
    pub fn told(&self, id: &SessionId, events: Vec<SessionEvent>) -> bool {
        let batch = Batch::Events(id.clone(), events);
        let output = self.output.as_ref();
        output.is_some_and(|out| out.tx.try_send(batch).is_ok())
    }

    /// What the next scripted session answers its first words with.
    #[cfg(all(debug_assertions, feature = "life-check"))]
    pub fn answers(&self, words: &str) {
        if let Ok(mut sessions) = self.sessions.lock() {
            sessions.reply = Some(words.to_owned());
        }
    }

    pub fn same_runtime(&self, other: &Self) -> bool {
        matches!((&self.native,&other.native),(Some(left),Some(right)) if Arc::ptr_eq(left,right))
    }
    pub async fn for_acp(&self, registration: AcpProgram, refresh: bool) -> Option<Self> {
        let runtime = self.native.as_ref()?;
        let provider = Provider::Acp {
            preset_or_custom: registration.name.clone(),
        };
        let custom = runtime
            .located_for(&provider, refresh, Some(registration))
            .await?;
        Some(Self {
            custom: Some(custom),
            ..self.clone()
        })
    }
    pub fn custom_status(&self) -> Option<ProviderStatus> {
        self.custom.as_ref().map(locate::Located::status)
    }
    pub fn with_archive(mut self, archive: Arc<dyn ItemArchive>) -> Self {
        self.archive = Some(archive);
        self
    }
    pub fn session_for_native(&self, provider: &Provider, native: &NativeId) -> Option<SessionId> {
        self.native.as_ref()?.session_for_native(provider, native)
    }
    pub async fn sign_in(
        &self,
        provider: Provider,
        auth_url: tokio::sync::oneshot::Sender<String>,
    ) -> Result<(), Failure> {
        self.native
            .as_ref()
            .ok_or(Failure::NotInstalled)?
            .sign_in(provider, auth_url)
            .await
    }
    pub fn diagnostics(&self, id: &SessionId) -> Option<SessionDiagnostics> {
        self.native.as_ref()?.diagnostics(id)
    }

    pub async fn provider_status(&self, provider: &Provider) -> Option<ProviderStatus> {
        if let Some(status) = self.custom_status() {
            return (status.provider == *provider).then_some(status);
        }
        if let Some(rt) = &self.native {
            return rt
                .located(provider, false)
                .await
                .map(|location| location.status());
        }
        self.providers(false)
            .await
            .into_iter()
            .find(|s| s.provider == *provider)
    }

    pub async fn providers(&self, _refresh: bool) -> Vec<ProviderStatus> {
        if let Some(rt) = &self.native {
            return rt.providers(_refresh).await;
        }
        if self.output.is_none() {
            return Vec::new();
        }
        let directory = if cfg!(windows) {
            r"C:\fixture"
        } else {
            "/fixture"
        };
        [
            (ProviderSel::Codex, "codex"),
            (ProviderSel::Claude, "claude"),
        ]
        .into_iter()
        .map(|(provider, name)| ProviderStatus {
            provider,
            path: Some(PathBuf::from(directory).join(name)),
            version: Some("fixture".into()),
            signed_in: SignedIn::Yes(None),
            below_floor: false,
        })
        .collect()
    }

    pub async fn start(&self, spec: StartSpec) -> Result<(), StartRefusal> {
        if let Some(output) = &self.output {
            Self::validate_fake_start(&spec)?;
            let permit = output
                .tx
                .reserve()
                .await
                .map_err(|_| StartRefusal::Unavailable)?;
            return self.start_fake(spec, permit).map(|_| ());
        }
        self.admit_start(spec, Vec::new())?.ready().await
    }
    pub fn admit_start(
        &self,
        spec: StartSpec,
        leases: Vec<StagedAttachment>,
    ) -> Result<StartReceipt, StartRefusal> {
        let last = self
            .archive
            .as_ref()
            .and_then(|a| a.page(&spec.id, None, 1).pop())
            .map_or(0, |i| i.seq);
        self.admit_start_after(spec, leases, last, None)
    }

    pub fn admit_start_after(
        &self,
        spec: StartSpec,
        leases: Vec<StagedAttachment>,
        last: u64,
        deadline: Option<tokio::time::Instant>,
    ) -> Result<StartReceipt, StartRefusal> {
        if let Some(rt) = &self.native {
            return rt.start(spec, last, self.custom.clone(), leases, deadline);
        }
        let output = self.output.as_ref().ok_or(StartRefusal::Unavailable)?;
        Self::validate_fake_start(&spec)?;
        let permit = output.tx.try_reserve().map_err(|e| match e {
            mpsc::error::TrySendError::Full(_) => StartRefusal::Busy,
            _ => StartRefusal::Unavailable,
        })?;
        self.start_fake(spec, permit)
    }

    fn validate_fake_start(spec: &StartSpec) -> Result<(), StartRefusal> {
        let Launch::New { prompt } = &spec.launch else {
            return Err(StartRefusal::Unavailable);
        };
        if let Some(input) = prompt {
            validate_fake_input(input).map_err(|reason| match reason {
                SessionRefusal::Invalid => StartRefusal::Invalid,
                _ => StartRefusal::Unavailable,
            })?;
        }
        Ok(())
    }

    fn start_fake(
        &self,
        spec: StartSpec,
        permit: mpsc::Permit<'_, Batch>,
    ) -> Result<StartReceipt, StartRefusal> {
        let Launch::New { prompt } = spec.launch else {
            return Err(StartRefusal::Unavailable);
        };
        let mut state = self.sessions.lock().expect("session lock");
        if state.closed {
            return Err(StartRefusal::Unavailable);
        }
        if state.live.contains_key(&spec.id) {
            return Err(StartRefusal::AlreadyStarted);
        }
        if state.live.len() == LIVE_LIMIT {
            return Err(StartRefusal::Full);
        }
        let mut session = Session::default();
        #[cfg(all(debug_assertions, feature = "life-check"))]
        {
            session.reply = state.reply.clone();
        }
        let mut batch = vec![
            SessionEvent::Started {
                native: NativeId(spec.id.0.to_string()),
                parent: None,
                model: spec.model,
                mode: None,
                capabilities: Capabilities::default(),
            },
            SessionEvent::State(State::Ready { awake: true }),
        ];
        if let Some(input) = prompt {
            session.turn(input, state.focus.as_ref() == Some(&spec.id), &mut batch);
        }
        state.live.insert(spec.id.clone(), session);
        permit.send(Batch::Events(spec.id, batch));
        Ok(StartReceipt(None))
    }

    /// Puts a line of the app's own into the talk of a running session, in
    /// the turn it is about.
    pub fn note(&self, id: &SessionId, turn: TurnId, body: ItemBody) {
        if let Some(rt) = &self.native {
            return rt.note(id, turn, body);
        }
        let mut state = self.sessions.lock().expect("session lock");
        let (Some(session), Some(output)) = (state.live.get_mut(id), &self.output) else {
            return;
        };
        let item = session.push(&turn, body, 0);
        let events = vec![SessionEvent::Item(item)];
        // A full queue loses the line from the screen's news, not from the talk.
        let _ = output.tx.try_send(Batch::Events(id.clone(), events));
    }

    pub fn send(
        &self,
        id: &SessionId,
        input: TurnInput,
    ) -> Result<SendDisposition, SessionRefusal> {
        self.send_with_attachments(id, input, Vec::new())
    }
    pub fn send_with_attachments(
        &self,
        id: &SessionId,
        input: TurnInput,
        leases: Vec<StagedAttachment>,
    ) -> Result<SendDisposition, SessionRefusal> {
        self.submit_input(id, input, leases, None)
    }

    pub fn send_linked(
        &self,
        source: &SessionId,
        id: &SessionId,
        link: &str,
        wake: bool,
        text: String,
    ) -> Result<SendDisposition, SessionRefusal> {
        self.submit_input(
            id,
            TurnInput {
                text,
                ..Default::default()
            },
            Vec::new(),
            Some((source, link, wake)),
        )
    }

    fn submit_input(
        &self,
        id: &SessionId,
        input: TurnInput,
        leases: Vec<StagedAttachment>,
        linked: Option<(&SessionId, &str, bool)>,
    ) -> Result<SendDisposition, SessionRefusal> {
        if let Some(rt) = &self.native {
            return rt.send(id, input, leases, linked);
        }
        let mut state = self.sessions.lock().expect("session lock");
        let focused = state.focus.as_ref() == Some(id);
        let session = state.live.get_mut(id).ok_or(SessionRefusal::NotFound)?;
        validate_fake_input(&input)?;
        let permit = self
            .output
            .as_ref()
            .ok_or(SessionRefusal::Unavailable)?
            .tx
            .try_reserve()
            .map_err(|e| match e {
                mpsc::error::TrySendError::Full(()) => SessionRefusal::Busy,
                mpsc::error::TrySendError::Closed(()) => SessionRefusal::Unavailable,
            })?;
        let mut batch = Vec::new();
        if let Some((_, link, _)) = linked {
            batch.push(SessionEvent::LinkedInput { link: link.into() });
        }
        session.turn(input, focused, &mut batch);
        permit.send(Batch::Events(id.clone(), batch));
        Ok(SendDisposition::Started)
    }

    fn unsupported(&self, id: &SessionId) -> Result<(), SessionRefusal> {
        if self
            .sessions
            .lock()
            .expect("session lock")
            .live
            .contains_key(id)
        {
            Err(SessionRefusal::Unavailable)
        } else {
            Err(SessionRefusal::NotFound)
        }
    }

    pub fn interrupt(&self, id: &SessionId) -> Result<(), SessionRefusal> {
        if let Some(rt) = &self.native {
            return rt.interrupt(id);
        }
        self.unsupported(id)
    }

    pub fn answer(
        &self,
        id: &SessionId,
        _request: &RequestId,
        _answer: Answer,
    ) -> Result<(), SessionRefusal> {
        if let Some(rt) = &self.native {
            return rt.answer(id, _request, _answer);
        }
        self.unsupported(id)
    }

    /// `None` where the program is asked itself and no message is sent.
    pub fn compact(&self, id: &SessionId) -> Result<Option<SendDisposition>, SessionRefusal> {
        match &self.native {
            Some(rt) => rt.compact(id),
            None => self.unsupported(id).map(|()| None),
        }
    }

    pub fn configure(&self, id: &SessionId, _change: ConfigChange) -> Result<(), SessionRefusal> {
        if let Some(rt) = &self.native {
            return rt.configure(id, _change);
        }
        self.unsupported(id)
    }

    pub async fn stop(&self, id: &SessionId) {
        if let Some(rt) = &self.native {
            return rt.stop(id).await;
        }
        let Some(output) = &self.output else { return };
        let permit = output.tx.reserve().await.ok();
        let mut state = self.sessions.lock().expect("session lock");
        if state.live.remove(id).is_some() {
            if state.focus.as_ref() == Some(id) {
                state.focus = None;
            }
            if let Some(permit) = permit {
                permit.send(Batch::Events(
                    id.clone(),
                    vec![SessionEvent::State(State::Stopped(StopReason::Person))],
                ));
            }
        }
    }

    pub async fn shutdown(&self, deadline: Duration) {
        if let Some(rt) = &self.native {
            return rt.shutdown(deadline, StopReason::AppClosed).await;
        }
        let ids = {
            let mut state = self.sessions.lock().expect("session lock");
            if state.closed {
                return;
            }
            state.closed = true;
            state.focus = None;
            state.live.drain().map(|(id, _)| id).collect::<Vec<_>>()
        };
        if let Some(output) = &self.output {
            let flushed = tokio::time::timeout(deadline, async {
                for id in ids {
                    if output
                        .tx
                        .send(Batch::Events(
                            id,
                            vec![SessionEvent::State(State::Stopped(StopReason::AppClosed))],
                        ))
                        .await
                        .is_err()
                    {
                        break;
                    }
                }
                let (done, flushed) = tokio::sync::oneshot::channel();
                if output.tx.send(Batch::Finish(done)).await.is_ok() {
                    let _ = flushed.await;
                }
            })
            .await;
            if flushed.is_err() {
                output.worker.abort();
            }
        }
    }

    pub async fn shutdown_profile(&self, deadline: Duration) {
        if let Some(rt) = &self.native {
            rt.shutdown(deadline, StopReason::ProfileDeleted).await
        } else {
            self.shutdown(deadline).await
        }
    }
    pub async fn discover(&self, _query: DiscoverQuery) -> DiscoverPage {
        if let Some(rt) = &self.native {
            return rt.discovery.list(rt, _query, self.custom.clone()).await;
        }
        DiscoverPage::default()
    }

    pub async fn preview(&self, _provider: Provider, _native: &NativeId) -> Preview {
        if let Some(rt) = &self.native {
            return rt.discovery.preview(rt, _provider, _native).await;
        }
        Vec::new()
    }

    pub fn items(&self, id: &SessionId, before: Option<u64>, limit: usize) -> Vec<Item> {
        if let Some(rt) = &self.native {
            let limit = limit.min(100);
            let live = rt.items(id, before, limit);
            let contiguous = live
                .windows(2)
                .all(|w| w[0].seq.checked_add(1) == Some(w[1].seq));
            if limit == 0
                || contiguous && (live.len() == limit || live.first().is_some_and(|i| i.seq == 1))
            {
                return live;
            }
            let Some(archive) = &self.archive else {
                return live;
            };
            let mut page = std::collections::BTreeMap::new();
            for item in archive
                .page(id, before, limit)
                .into_iter()
                .take(limit)
                .chain(live)
            {
                if before.is_none_or(|b| item.seq < b) {
                    page.insert(item.seq, item);
                }
            }
            let mut items: Vec<_> = page.into_values().rev().take(limit).collect();
            items.reverse();
            return items;
        }
        let state = self.sessions.lock().expect("session lock");
        let Some(session) = state.live.get(id) else {
            return Vec::new();
        };
        let mut items: Vec<_> = session
            .items
            .iter()
            .rev()
            .filter(|(i, _)| before.is_none_or(|end| i.seq < end))
            .take(limit.min(100))
            .map(|(i, _)| i.clone())
            .collect();
        items.reverse();
        items
    }

    pub fn listeners(&self, id: &SessionId) -> Option<Listeners> {
        self.native.as_ref()?.listeners(id)
    }
    /// Deltas are cosmetic. Stop producing them when the last visible card goes away.
    pub fn observe(&self, id: &SessionId) -> Option<Arc<()>> {
        self.native.as_ref()?.observe(id)
    }
    pub fn focus(&self, id: Option<&SessionId>) {
        if let Some(rt) = &self.native {
            return rt.focus(id);
        }
        self.sessions.lock().expect("session lock").focus = id.cloned();
    }
}

fn validate_fake_input(input: &TurnInput) -> Result<(), SessionRefusal> {
    if !input.attachments.is_empty() || input.handoff.is_some() {
        return Err(SessionRefusal::Unavailable);
    }
    if input.text.len() > TEXT_LIMIT {
        return Err(SessionRefusal::Invalid);
    }
    Ok(())
}

#[cfg(test)]
mod tests;
