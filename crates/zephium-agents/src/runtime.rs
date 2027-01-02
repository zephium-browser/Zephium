use crate::{
    acp, bounds, claude, codex,
    diagnostics::{stderr_line, SessionLog},
    discovery::Discovery,
    history::{History, HistoryBudget},
    locate::{self, Located},
    protocol::*,
    setup, *,
};
use serde_json::json;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::sync::{mpsc, oneshot, watch, OwnedSemaphorePermit, Semaphore};
type Slot = OwnedSemaphorePermit;
type RejectedAutoMode = Arc<Mutex<Option<(PathBuf, Option<String>)>>>;
enum Intent {
    Send(Message, Option<Slot>, Vec<StagedAttachment>),
    Interrupt,
    /// Sum up the talk, where the program is asked and not told in words.
    Compact,
    Answer(RequestId, Answer),
    Configure(ConfigChange),
}
#[derive(Clone)]
struct Message {
    link: Option<String>,
    input: Arc<TurnInput>,
    turn: Option<TurnId>,
    steer: Option<TurnId>,
    revision: Option<(u64, u32)>,
}
impl Message {
    fn new(provider: &Provider, input: TurnInput) -> Self {
        Self {
            link: None,
            input: Arc::new(input),
            steer: None,
            revision: None,
            turn: (*provider == Provider::Claude).then(|| TurnId(ulid::Ulid::new().to_string())),
        }
    }
}
#[derive(Default)]
struct View {
    listeners: Option<Listeners>,
    ready: bool,
    busy: bool,
    active_turn: Option<TurnId>,
    awake: bool,
    queued: usize,
    accepted: std::collections::VecDeque<Message>,
    caps: Capabilities,
    requests: HashMap<RequestId, Request>,
    native: Option<NativeId>,
    history: History,
    diagnostics: SessionDiagnostics,
    stderr: Option<ErrorOutput>,
}
struct Entry {
    observers: Arc<()>,
    id: SessionId,
    provider: Provider,
    view: Mutex<View>,
    tx: mpsc::Sender<Intent>,
    stop: watch::Sender<Option<StopReason>>,
    done: watch::Receiver<bool>,
    deadline: Mutex<Option<tokio::time::Instant>>,
}
#[derive(Default)]
struct Registry {
    entries: HashMap<SessionId, Arc<Entry>>,
    closed: bool,
    recent: std::collections::VecDeque<(SessionId, SessionDiagnostics)>,
}
struct Probe {
    provider: Provider,
    registration: Option<AcpProgram>,
    checked: tokio::time::Instant,
    location: Option<Located>,
}
/// So long a person has for signing in, with a second device at hand.
const SIGN_IN: Duration = Duration::from_secs(10 * 60);

pub(crate) struct Runtime {
    pub config: NativeConfig,
    closing: watch::Sender<bool>,
    auto_refused: RejectedAutoMode,
    login: tokio::sync::Mutex<()>,
    registry: Mutex<Registry>,
    history_budget: HistoryBudget,
    slots: Arc<Semaphore>,
    focus: Arc<Mutex<Option<SessionId>>>,
    events: Arc<Delivery>,
    cache: tokio::sync::Mutex<Vec<Probe>>,
    pub discovery: Discovery,
}
impl Runtime {
    pub fn new(config: NativeConfig, events: mpsc::Sender<HostEvent>) -> Self {
        Self {
            config,
            closing: watch::channel(false).0,
            auto_refused: Default::default(),
            login: Default::default(),
            registry: Mutex::default(),
            history_budget: HistoryBudget::shared(),
            slots: {
                static SLOTS: std::sync::OnceLock<Arc<Semaphore>> = std::sync::OnceLock::new();
                SLOTS
                    .get_or_init(|| Arc::new(Semaphore::new(bounds::LIVE)))
                    .clone()
            },
            focus: Arc::default(),
            events: Delivery::new(events),
            cache: Default::default(),
            discovery: Discovery::default(),
        }
    }
    pub async fn located(&self, p: &Provider, refresh: bool) -> Option<Located> {
        self.located_for(p, refresh, None).await
    }
    pub async fn located_for(
        &self,
        p: &Provider,
        refresh: bool,
        registration: Option<AcpProgram>,
    ) -> Option<Located> {
        let mut cache = self.cache.lock().await;
        if !refresh
            && let Some(probe) = cache.iter().find(|probe| {
                &probe.provider == p
                    && probe.registration == registration
                    && probe.checked.elapsed() < Duration::from_secs(300)
            })
        {
            return probe.location.clone();
        }
        let config = registration.as_ref().map(|program| NativeConfig {
            acp: vec![program.clone()],
            ..Default::default()
        });
        let found = locate::inspect(config.as_ref().unwrap_or(&self.config), p).await;
        cache.retain(|probe| &probe.provider != p);
        if cache.len() >= 128 {
            cache.remove(0);
        }
        cache.push(Probe {
            provider: p.clone(),
            registration,
            checked: tokio::time::Instant::now(),
            location: found.clone(),
        });
        found
    }
    pub async fn sign_in(&self, p: Provider, url: oneshot::Sender<String>) -> Result<(), Failure> {
        let _permit = self.login.try_lock().map_err(|_| Failure::Overloaded)?;
        let mut closing = self.closing.subscribe();
        if *closing.borrow() {
            return Err(Failure::Spawn);
        }
        let result = tokio::select! {
            _=closing.changed()=>Err(Failure::Spawn),
            result=tokio::time::timeout(SIGN_IN,async {
                let loc=self.located(&p,false).await.ok_or(Failure::NotInstalled)?;
                if loc.below_floor{return Err(Failure::BelowFloor)}
                crate::login::sign_in(loc,url).await
            })=>result.map_err(|_|Failure::SignedOut)?
        };
        self.cache.lock().await.retain(|probe| probe.provider != p);
        result
    }
    pub async fn providers(&self, refresh: bool) -> Vec<ProviderStatus> {
        let mut ps = vec![
            Provider::Codex,
            Provider::Claude,
            Provider::Acp {
                preset_or_custom: "gemini".into(),
            },
        ];
        ps.extend(
            self.config
                .acp
                .iter()
                .take(125)
                .filter(|a| a.name != "gemini")
                .map(|a| Provider::Acp {
                    preset_or_custom: a.name.clone(),
                }),
        );
        let mut result = vec![];
        for p in ps {
            result.push(self.located(&p, refresh).await.map_or(
                ProviderStatus {
                    provider: p,
                    path: None,
                    version: None,
                    signed_in: SignedIn::Unknown,
                    below_floor: false,
                },
                |l| l.status(),
            ))
        }
        result
    }
    pub fn listeners(&self, id: &SessionId) -> Option<Listeners> {
        self.entry(id).ok()?.view.lock().ok()?.listeners.clone()
    }
    pub fn observe(&self, id: &SessionId) -> Option<Arc<()>> {
        Some(self.entry(id).ok()?.observers.clone())
    }
    pub fn focus(&self, id: Option<&SessionId>) {
        *self.focus.lock().expect("focus") = id.cloned()
    }
    fn entry(&self, id: &SessionId) -> Result<Arc<Entry>, SessionRefusal> {
        self.registry
            .lock()
            .expect("sessions")
            .entries
            .get(id)
            .cloned()
            .ok_or(SessionRefusal::NotFound)
    }
    pub fn session_for_native(&self, provider: &Provider, native: &NativeId) -> Option<SessionId> {
        self.registry
            .lock()
            .expect("sessions")
            .entries
            .values()
            .find(|e| {
                &e.provider == provider
                    && e.view.lock().expect("view").native.as_ref() == Some(native)
            })
            .map(|e| e.id.clone())
    }
    pub fn start(
        self: &Arc<Self>,
        mut spec: StartSpec,
        last_seq: u64,
        custom: Option<Located>,
        leases: Vec<StagedAttachment>,
        deadline: Option<tokio::time::Instant>,
    ) -> Result<StartReceipt, StartRefusal> {
        if !valid_spec(&spec)
            || custom
                .as_ref()
                .is_some_and(|loc| loc.provider != spec.provider)
        {
            return Err(StartRefusal::Invalid);
        }
        let native = match &spec.launch {
            Launch::Continue(n) => Some(n.clone()),
            _ => None,
        };
        let (tx, rx) = mpsc::channel(32);
        let (stop, stop_rx) = watch::channel(None);
        let (done, done_rx) = watch::channel(false);
        let (ready, result) = oneshot::channel();
        let e = Arc::new(Entry {
            observers: Arc::new(()),
            id: spec.id.clone(),
            provider: spec.provider.clone(),
            view: Mutex::new(View {
                native: native.clone(),
                history: History::after(last_seq, self.history_budget.clone()),
                ..Default::default()
            }),
            tx,
            stop,
            done: done_rx,
            deadline: Mutex::default(),
        });
        let slot = {
            let mut reg = self.registry.lock().expect("sessions");
            if deadline.is_some_and(|end| tokio::time::Instant::now() >= end) {
                return Err(StartRefusal::Busy);
            }
            if reg.closed {
                return Err(StartRefusal::Unavailable);
            }
            if self.events.full() {
                return Err(StartRefusal::Busy);
            }
            if let Some(existing) = native.as_ref().and_then(|n| {
                reg.entries.values().find(|e| {
                    e.provider == spec.provider
                        && e.view.lock().expect("view").native.as_ref() == Some(n)
                })
            }) {
                self.focus(Some(&existing.id));
                return Err(StartRefusal::AlreadyStarted);
            }
            if reg.entries.contains_key(&spec.id) {
                return Err(StartRefusal::AlreadyStarted);
            }
            let slot = self
                .slots
                .clone()
                .try_acquire_owned()
                .map_err(|_| StartRefusal::Full)?;
            reg.entries.insert(spec.id.clone(), e.clone());
            slot
        };
        self.events.start();
        let runtime = Arc::downgrade(self);
        let env = SessionEnv {
            log: SessionLog::new(&spec),
            custom,
            leases: Mutex::new(Vec::new()),
            first_attachments: leases,
            auto_refused: self.auto_refused.clone(),
            pending: Default::default(),
            behind: Default::default(),
            finish: None,
            entry: e,
            events: self.events.clone(),
            focus: self.focus.clone(),
        };
        tokio::spawn(async move {
            run(runtime, env, &mut spec, slot, rx, stop_rx, (ready, done)).await;
        });
        Ok(StartReceipt(Some(result)))
    }
    pub fn send(
        &self,
        id: &SessionId,
        input: TurnInput,
        leases: Vec<StagedAttachment>,
        linked: Option<(&SessionId, &str, bool)>,
    ) -> Result<SendDisposition, SessionRefusal> {
        if !crate::attachments::valid(&input) {
            return Err(SessionRefusal::Invalid);
        }
        let e = self.entry(id)?;
        let source = linked
            .map(|(source, _, _)| self.entry(source))
            .transpose()?;
        if source.as_ref().is_some_and(|s| Arc::ptr_eq(s, &e)) {
            return Err(SessionRefusal::Invalid);
        }
        // Acquire both views in session order for an atomic approval check and admission.
        let (source_view, mut v) = match &source {
            Some(s) if s.id.0 < id.0 => {
                let guard = s.view.lock().expect("view");
                (Some(guard), e.view.lock().expect("view"))
            }
            other => {
                let guard = e.view.lock().expect("view");
                (other.as_ref().map(|s| s.view.lock().expect("view")), guard)
            }
        };
        if source_view.as_ref().is_some_and(|s| {
            !s.requests.is_empty()
                || v.busy
                || (!v.awake && !linked.is_some_and(|(_, _, wake)| wake))
        }) {
            return Err(SessionRefusal::Busy);
        }
        if !v.ready || !v.requests.is_empty() || v.queued >= 32 {
            return Err(SessionRefusal::Busy);
        }
        if !v.caps.images
            && input
                .attachments
                .iter()
                .any(|a| a.kind == AttachmentKind::Image)
        {
            return Err(SessionRefusal::Invalid);
        }
        let disposition = if !v.busy {
            SendDisposition::Started
        } else if v.caps.steer && v.queued == 0 {
            SendDisposition::Steered
        } else if matches!(e.provider, Provider::Claude) {
            SendDisposition::Queued
        } else {
            return Err(SessionRefusal::Busy);
        };
        if !v.awake && self.events.full() {
            return Err(SessionRefusal::Busy);
        }
        let slot = if v.awake {
            None
        } else {
            Some(
                self.slots
                    .clone()
                    .try_acquire_owned()
                    .map_err(|_| SessionRefusal::Full)?,
            )
        };
        let mut message = Message::new(&e.provider, input);
        message.link = linked.map(|(_, id, _)| id.into());
        if disposition == SendDisposition::Steered {
            message.steer = Some(v.active_turn.clone().ok_or(SessionRefusal::Busy)?);
        }
        submit(&e, Intent::Send(message.clone(), slot, leases))?;
        if message.turn.is_some() {
            v.accepted.push_back(message)
        }
        v.busy = true;
        v.awake = true;
        v.queued += 1;
        Ok(disposition)
    }
    pub fn interrupt(&self, id: &SessionId) -> Result<(), SessionRefusal> {
        let e = self.entry(id)?;
        if !e.view.lock().expect("view").busy {
            return Err(SessionRefusal::Busy);
        }
        submit(&e, Intent::Interrupt)
    }
    /// Sums up the talk to make room. Claude is told by its own command,
    /// which is a turn as any other; Codex is asked, and has to be awake.
    pub fn compact(&self, id: &SessionId) -> Result<Option<SendDisposition>, SessionRefusal> {
        let e = self.entry(id)?;
        {
            let v = e.view.lock().expect("view");
            if !v.ready || !v.caps.compact {
                return Err(SessionRefusal::Invalid);
            }
            if v.busy || !v.requests.is_empty() || (e.provider == Provider::Codex && !v.awake) {
                return Err(SessionRefusal::Busy);
            }
        }
        if e.provider == Provider::Codex {
            return submit(&e, Intent::Compact).map(|()| None);
        }
        let input = TurnInput {
            text: "/compact".into(),
            ..Default::default()
        };
        self.send(id, input, vec![], None).map(Some)
    }
    pub fn answer(&self, id: &SessionId, r: &RequestId, a: Answer) -> Result<(), SessionRefusal> {
        let e = self.entry(id)?;
        let mut v = e.view.lock().expect("view");
        if !v.requests.get(r).is_some_and(|q| valid_answer(q, &a)) {
            return Err(SessionRefusal::Invalid);
        }
        submit(&e, Intent::Answer(r.clone(), a))?;
        v.requests.remove(r);
        Ok(())
    }
    pub fn configure(&self, id: &SessionId, c: ConfigChange) -> Result<(), SessionRefusal> {
        let e = self.entry(id)?;
        let v = e.view.lock().expect("view");
        // A sleeping session keeps the choice for its next wake; a working one for its next turn.
        if !v.ready {
            return Err(SessionRefusal::Busy);
        }
        let allowed = match &c {
            ConfigChange::Mode(m) => v.caps.modes.iter().any(|o| &o.id == m),
            ConfigChange::Model(m) => {
                !m.is_empty()
                    && m.len() <= 512
                    && (e.provider == Provider::Claude || v.caps.models.iter().any(|o| &o.id == m))
            }
            ConfigChange::Effort(s) => v.caps.efforts.contains(s),
        };
        if !allowed {
            return Err(SessionRefusal::Invalid);
        }
        submit(&e, Intent::Configure(c))
    }
    pub fn diagnostics(&self, id: &SessionId) -> Option<SessionDiagnostics> {
        let registry = self.registry.lock().expect("sessions");
        registry
            .entries
            .get(id)
            .map(|e| e.view.lock().expect("view").diagnostics.clone())
            .or_else(|| {
                registry
                    .recent
                    .iter()
                    .rev()
                    .find(|(session, _)| session == id)
                    .map(|(_, d)| d.clone())
            })
    }
    pub fn note(&self, id: &SessionId, turn: TurnId, body: ItemBody) {
        let Ok(entry) = self.entry(id) else { return };
        let item = Item {
            id: ItemId("zephium-note".into()),
            turn,
            seq: 0,
            rev: 0,
            status: ItemStatus::Done,
            body,
            parent: None,
        };
        let Ok(item) = entry.view.lock().expect("view").history.upsert(item) else {
            return;
        };
        let event = SessionEvent::Item(item);
        // A full queue loses the line from the screen's news, not from the talk.
        let _ = self.events.stage(HostEvent::Session {
            id: id.clone(),
            event,
        });
    }
    pub fn items(&self, id: &SessionId, before: Option<u64>, limit: usize) -> Vec<Item> {
        self.entry(id)
            .map(|e| e.view.lock().expect("view").history.page(before, limit))
            .unwrap_or_default()
    }
    pub async fn stop(&self, id: &SessionId) {
        if let Ok(e) = self.entry(id) {
            e.stop.send_replace(Some(StopReason::Person));
            let mut done = e.done.clone();
            let _ = done.wait_for(|b| *b).await;
        }
    }
    pub async fn shutdown(&self, deadline: Duration, reason: StopReason) {
        let until = tokio::time::Instant::now() + deadline;
        self.closing.send_replace(true);
        let entries = {
            let mut r = self.registry.lock().expect("sessions");
            r.closed = true;
            r.entries.values().cloned().collect::<Vec<_>>()
        };
        for e in &entries {
            *e.deadline.lock().expect("shutdown deadline") = Some(until);
            e.stop.send_replace(Some(reason.clone()));
        }
        self.discovery.close().await;
        let _ = tokio::time::timeout_at(until, async {
            for e in entries {
                let mut done = e.done.clone();
                // stop() can be acknowledged early under backpressure. Sender closure
                // follows the final event, including any wait for delivery capacity.
                while done.changed().await.is_ok() {}
            }
            self.events.start();
            let _ = self.events.wait_for_capacity(HostEvent::Drained).await;
        })
        .await;
    }
}
impl Drop for Runtime {
    fn drop(&mut self) {
        for e in self.registry.get_mut().expect("sessions").entries.values() {
            e.stop.send_replace(Some(StopReason::AppClosed));
        }
    }
}
fn submit(e: &Entry, cmd: Intent) -> Result<(), SessionRefusal> {
    e.tx.try_send(cmd).map_err(|e| {
        if matches!(e, mpsc::error::TrySendError::Full(_)) {
            SessionRefusal::Busy
        } else {
            SessionRefusal::Unavailable
        }
    })
}
fn valid_spec(spec: &StartSpec) -> bool {
    matches!(
        (&spec.place, &spec.copy_of),
        (crate::Place::Folder, None) | (crate::Place::OwnCopy, Some(_))
    ) && spec.copy_of.as_ref().is_none_or(|p| {
        process::local(p) && !spec.folder.starts_with(p) && !p.starts_with(&spec.folder)
    }) && process::local(&spec.folder)
        && spec.folder.is_dir()
        && spec.folder.parent().is_some()
        && spec
            .model
            .iter()
            .chain(&spec.effort)
            .all(|s| !s.is_empty() && s.len() <= 512 && !s.starts_with('-') && !s.contains('\0'))
        && spec.mcp.as_ref().is_none_or(|m| {
            m.program.is_absolute()
                && m.args.len() <= 64
                && m.env
                    .iter()
                    .all(|(k, _)| matches!(k.as_str(), "ZEPHIUM_GRANT" | "ZEPHIUM_CONTROL_CHANNEL"))
        })
        && match &spec.launch {
            Launch::New { prompt } => prompt.as_ref().is_none_or(crate::attachments::valid),
            Launch::Continue(n) | Launch::Fork(n) => named(&n.0),
            Launch::ForkAt { native, point } => named(&native.0) && named(point),
        }
}
struct Delivery {
    output: mpsc::Sender<HostEvent>,
    staged: mpsc::Sender<(HostEvent, Slot)>,
    bytes: Arc<Semaphore>,
    receiver: Mutex<Option<mpsc::Receiver<(HostEvent, Slot)>>>,
    waiting: std::sync::atomic::AtomicUsize,
}
const STAGE_BYTES: usize = bounds::HISTORY * 2;
impl Delivery {
    fn new(output: mpsc::Sender<HostEvent>) -> Arc<Self> {
        let (staged, rx) = mpsc::channel(bounds::EVENTS);
        Arc::new(Self {
            output,
            staged,
            receiver: Mutex::new(Some(rx)),
            waiting: Default::default(),
            bytes: Arc::new(Semaphore::new(STAGE_BYTES)),
        })
    }
    fn start(&self) {
        let Some(mut rx) = self.receiver.lock().expect("delivery receiver").take() else {
            return;
        };
        let sink = self.output.clone();
        tokio::spawn(async move {
            let count = sink.max_capacity().saturating_sub(bounds::EVENTS) + 1;
            while let Some((event, _bytes)) = rx.recv().await {
                let Ok(mut permits) = sink.reserve_many(count).await else {
                    break;
                };
                let drained = matches!(event, HostEvent::Drained);
                permits.next().expect("event permit").send(event);
                if drained {
                    break;
                }
            }
        });
    }
    fn full(&self) -> bool {
        self.staged.is_closed()
            || self.staged.capacity() == 0
            || self.bytes.available_permits() == 0
            || self.waiting.load(std::sync::atomic::Ordering::Relaxed) > 0
    }
    fn weight(event: &HostEvent) -> u32 {
        // Count the serialized fields without allocating another copy of the payload.
        struct Count(usize);
        impl std::io::Write for Count {
            fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
                self.0 += bytes.len();
                Ok(bytes.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let HostEvent::Session { event, .. } = event else {
            return 1;
        };
        let mut count = Count(size_of::<HostEvent>());
        serde_json::to_writer(&mut count, event).expect("session event");
        count.0.try_into().unwrap_or(u32::MAX)
    }
    fn stage(&self, event: HostEvent) -> Option<HostEvent> {
        let Ok(slot) = self.staged.try_reserve() else {
            return Some(event);
        };
        let Ok(bytes) = self
            .bytes
            .clone()
            .try_acquire_many_owned(Self::weight(&event))
        else {
            return Some(event);
        };
        slot.send((event, bytes));
        None
    }
    async fn deliver(&self, event: HostEvent, done: &watch::Sender<bool>) -> Result<(), Failure> {
        let Some(event) = self.stage(event) else {
            return Ok(());
        };
        done.send_replace(true);
        self.waiting
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let result = self.wait_for_capacity(event).await;
        self.waiting
            .fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
        result
    }
    async fn wait_for_capacity(&self, event: HostEvent) -> Result<(), Failure> {
        let weight = Self::weight(&event);
        if weight as usize > STAGE_BYTES {
            return Err(Failure::Overloaded);
        }
        let bytes = self
            .bytes
            .clone()
            .acquire_many_owned(weight)
            .await
            .map_err(|_| Failure::Overloaded)?;
        self.staged
            .send((event, bytes))
            .await
            .map_err(|_| Failure::Overloaded)
    }
}
struct SessionEnv {
    log: SessionLog,
    leases: Mutex<Vec<(Option<TurnId>, Vec<StagedAttachment>)>>,
    first_attachments: Vec<StagedAttachment>,
    custom: Option<Located>,
    auto_refused: RejectedAutoMode,
    pending: Mutex<Option<HostEvent>>,
    /// The item some new words of which were not sent on.
    behind: Mutex<Option<ItemId>>,
    entry: Arc<Entry>,
    events: Arc<Delivery>,
    finish: Option<watch::Sender<bool>>,
    focus: Arc<Mutex<Option<SessionId>>>,
}
impl SessionEnv {
    fn hold_attachments(
        &self,
        message: &Message,
        leases: Vec<StagedAttachment>,
        active: Option<&TurnId>,
    ) {
        if !leases.is_empty()
            && message
                .steer
                .as_ref()
                .is_none_or(|turn| Some(turn) == active)
        {
            self.leases.lock().expect("turn attachment leases").push((
                message.steer.clone().or_else(|| message.turn.clone()),
                leases,
            ));
        }
    }
    async fn emit(&self, event: SessionEvent) -> Result<(), Failure> {
        if let SessionEvent::State(state) = &event {
            self.log.state(state);
        }
        let id = self.entry.id.clone();
        if let SessionEvent::Delta { item, .. } = &event {
            let item = item.clone();
            if self.events.staged.capacity() == bounds::EVENTS
                && self.events.output.capacity() > 1
                && self.events.output.max_capacity() - self.events.output.capacity()
                    < bounds::EVENTS - 1
                && (Arc::strong_count(&self.entry.observers) > 1
                    || self.focus.lock().expect("focus").as_ref() == Some(&id))
            {
                // What was dropped before is made up for by the item as it is now.
                let behind = self.behind.lock().expect("behind").take();
                let whole = behind.filter(|b| *b == item).and_then(|b| {
                    let view = self.entry.view.lock().expect("view");
                    view.history.live(&b).map(SessionEvent::Item)
                });
                let event = whole.unwrap_or(event);
                // Use the same FIFO as the item so a delta cannot overtake its start.
                if self
                    .events
                    .stage(HostEvent::Session { id, event })
                    .is_none()
                {
                    return Ok(());
                }
            }
            *self.behind.lock().expect("behind") = Some(item);
            return Ok(());
        }
        let event = HostEvent::Session { id, event };
        if let Some(done) = &self.finish {
            return self.events.deliver(event, done).await;
        }
        if let Some(event) = self.events.stage(event) {
            *self.pending.lock().expect("pending event") = Some(event);
            return Err(Failure::Overloaded);
        }
        Ok(())
    }
    async fn settle(&self, d: &mut Driver) -> Result<(), Failure> {
        let items = self.entry.view.lock().expect("view").history.running();
        for i in items {
            let item = self.entry.view.lock().expect("view").history.upsert(i)?;
            self.emit(SessionEvent::Item(item)).await?
        }
        let requests: Vec<_> = d.requests.keys().cloned().collect();
        self.entry.view.lock().expect("view").requests.clear();
        for id in requests {
            d.requests.remove(&id);
            self.emit(SessionEvent::RequestSettled {
                id,
                outcome: RequestOutcome::Cancelled,
            })
            .await?
        }
        Ok(())
    }
    async fn apply(&self, d: &mut Driver, batch: Vec<SessionEvent>) -> Result<(), Failure> {
        if let Some(line) = d.brings.take() {
            self.log.write(format_args!("{line}"));
        }
        for mut event in batch {
            let mut state = None;
            let mut failure = None;
            let mut ended = None;
            match &mut event {
                SessionEvent::Item(i) => {
                    let mut view = self.entry.view.lock().expect("view");
                    *i = view.history.upsert(i.clone())?;
                    if matches!(i.body, ItemBody::User { .. })
                        && i.id.0 == i.turn.0
                        && let Some(send) = view
                            .accepted
                            .iter_mut()
                            .find(|m| m.turn.as_ref() == Some(&i.turn))
                    {
                        send.revision = Some((i.seq, i.rev))
                    }
                }
                SessionEvent::Delta { item, append }
                    if !self
                        .entry
                        .view
                        .lock()
                        .expect("view")
                        .history
                        .delta(item, append)? =>
                {
                    continue
                }
                SessionEvent::RequestOpened(r) => {
                    if d.provider == Provider::Codex && matches!(r.kind, RequestKind::Edit { .. }) {
                        codex::scope_edit(r, d, &self.entry.view.lock().expect("view").history);
                        d.requests.get_mut(&r.id).expect("pending request").request = r.clone();
                    }
                    self.entry
                        .view
                        .lock()
                        .expect("view")
                        .requests
                        .insert(r.id.clone(), r.clone());
                    state = Some(State::NeedsYou {
                        turn: d.turn.clone(),
                    })
                }
                SessionEvent::RequestSettled { id, .. } => {
                    d.requests.remove(id);
                    self.entry.view.lock().expect("view").requests.remove(id);
                    if d.requests.is_empty() {
                        state = d.turn.clone().map(|turn| State::Working { turn })
                    }
                }
                SessionEvent::TurnStarted { turn } => {
                    for (bound, _) in self
                        .leases
                        .lock()
                        .expect("turn attachment leases")
                        .iter_mut()
                    {
                        if bound.is_none() {
                            *bound = Some(turn.clone());
                        }
                    }
                    let mut v = self.entry.view.lock().expect("view");
                    v.busy = true;
                    v.active_turn = Some(turn.clone());
                    v.queued = v.queued.saturating_sub(1);
                    state = Some(State::Working { turn: turn.clone() })
                }
                SessionEvent::TurnEnded { turn, outcome } => {
                    self.leases
                        .lock()
                        .expect("turn attachment leases")
                        .retain(|(bound, _)| bound.as_ref() != Some(turn));
                    ended = Some(turn.clone());
                    if let TurnOutcome::Failed(reason) = outcome {
                        failure = Some(reason.clone())
                    }
                    self.settle(d).await?;
                    // The turn may have changed the branch.
                    let told = folder_told(&d.folder).await?;
                    self.emit(SessionEvent::Known(told)).await?;
                    if d.provider != Provider::Codex {
                        let diff = self.entry.view.lock().expect("view").history.diff(turn);
                        if !diff.is_empty() {
                            self.emit(SessionEvent::TurnDiff {
                                turn: turn.clone(),
                                diff,
                            })
                            .await?
                        }
                    }
                    let mut v = self.entry.view.lock().expect("view");
                    v.active_turn.clone_from(&d.turn);
                    v.busy = v.queued > 0 || d.turn.is_some();
                    if !v.busy {
                        state = Some(State::Ready { awake: true })
                    }
                }
                SessionEvent::Started {
                    native,
                    capabilities,
                    ..
                } => {
                    let mut v = self.entry.view.lock().expect("view");
                    v.native = Some(native.clone());
                    v.caps = capabilities.clone();
                }
                _ => {}
            }
            let emitted = self.emit(event).await;
            if let Some(turn) = ended {
                self.entry
                    .view
                    .lock()
                    .expect("view")
                    .accepted
                    .retain(|m| m.turn.as_ref() != Some(&turn));
            }
            emitted?;
            if let Some(reason) = failure {
                return Err(reason);
            }
            if let Some(s) = state {
                self.emit(SessionEvent::State(s)).await?
            }
        }
        Ok(())
    }
}
async fn initialize(
    env: &SessionEnv,
    loc: &Located,
    spec: &StartSpec,
    d: &mut Driver,
    transport: &mut Option<Link>,
) -> Result<(), Failure> {
    env.emit(SessionEvent::State(State::Starting(Phase::Launching)))
        .await?;
    let open = async |fallback: bool, native: &NativeId| {
        let mut places = vec![];
        let args = match spec.provider {
            Provider::Codex => {
                places = setup::own_temp(spec)?;
                let mut args = vec![];
                #[cfg(target_os = "macos")]
                {
                    let folder = spec.folder.clone();
                    let kept = tokio::task::spawn_blocking(move || crate::reads::kept(&folder));
                    let kept = kept.await.map_err(|_| Failure::Storage)?;
                    args.extend(crate::reads::boxes(spec, &kept)?);
                }
                args.extend(codex::args(spec)?);
                args
            }
            Provider::Claude => {
                let mut args = claude::args(spec, native, fallback)?;
                args.extend(setup::claude(spec)?);
                args
            }
            Provider::Acp {
                ref preset_or_custom,
            } if preset_or_custom == acp::presets::GEMINI => {
                let (mut args, set) = setup::gemini(spec)?;
                places = set;
                let tools = spec.mcp.iter().flat_map(|m| m.tools());
                args.extend(tools.map(|name| format!("--allowed-tools=mcp_zephium_{name}")));
                args
            }
            Provider::Acp { .. } => vec![],
        };
        let link = Link::open(loc, spec, (args, places), Some(env.log)).await?;
        {
            let mut v = env.entry.view.lock().expect("view");
            v.diagnostics.program = Some(loc.program.clone());
            v.diagnostics.version = loc.version.clone();
            v.diagnostics.permission_fallback = fallback;
            v.listeners = Some(link.process.listeners());
            v.stderr = Some(link.stderr.clone());
        }
        Ok::<_, Failure>(link)
    };
    if spec.provider == Provider::Claude {
        let found = crate::found::before(loc, spec).await;
        env.log.write(format_args!("{found}"));
        d.native = match &spec.launch {
            Launch::Continue(id) => id.clone(),
            Launch::Fork(_) | Launch::ForkAt { .. } => NativeId(String::new()),
            Launch::New { .. } => NativeId(uuid::Uuid::new_v4().to_string()),
        }
    }
    let auto_key = (loc.program.clone(), loc.version.clone());
    let hide_auto = spec.provider == Provider::Claude
        && env.auto_refused.lock().expect("permission mode").as_ref() == Some(&auto_key);
    if hide_auto && spec.mode.0 == "auto" {
        return Err(Failure::Protocol);
    }
    let mut link = transport.insert(open(false, &d.native).await?);
    env.emit(SessionEvent::State(State::Starting(Phase::Initializing)))
        .await?;
    match spec.provider {
        Provider::Codex => {
            let load_history = {
                let v = env.entry.view.lock().expect("view");
                v.history.is_new() && !v.awake
            };
            codex::start(
                d,
                link,
                spec,
                load_history,
                env.emit(SessionEvent::State(State::Starting(Phase::Resuming))),
            )
            .await?
        }
        Provider::Claude => {
            if !matches!(spec.launch, Launch::New { .. }) {
                env.emit(SessionEvent::State(State::Starting(Phase::Resuming)))
                    .await?
            }
            if let Err(e) = claude::start(d, link).await {
                let stderr = link.startup_error().await;
                if spec.mode.0 == "auto"
                    && stderr.contains("auto")
                    && (stderr.contains("permission") || stderr.contains("unavailable"))
                {
                    *env.auto_refused.lock().expect("permission mode") = Some(auto_key);
                }
                if spec.mcp.is_none() || !claude::rejects_stdio(&stderr) {
                    return Err(e);
                }
                drop(transport.take());
                d.backlog.clear();
                link = transport.insert(open(true, &d.native).await?);
                claude::start(d, link).await?;
            }
        }
        Provider::Acp { .. } => {
            acp::start(
                d,
                link,
                spec,
                env.emit(SessionEvent::State(State::Starting(Phase::Resuming))),
            )
            .await?
        }
    }
    if hide_auto {
        d.caps.modes.retain(|m| m.id.0 != "auto")
    }
    if !d.native.0.is_empty() {
        env.apply(d, vec![d.started()]).await?
    } else {
        env.entry.view.lock().expect("view").caps = d.caps.clone();
    }
    let mut facts: Vec<_> = std::mem::take(&mut d.facts);
    facts.push(folder_told(&spec.folder).await?);
    for fact in facts {
        env.apply(d, vec![SessionEvent::Known(fact)]).await?
    }

    let ingest_history = env.entry.view.lock().expect("view").history.is_new();
    for (index, item) in std::mem::take(&mut d.history).into_iter().enumerate() {
        if index % 64 == 63 {
            tokio::task::yield_now().await;
        }
        if ingest_history {
            env.apply(d, vec![SessionEvent::Item(item)]).await?
        }
    }
    let mut connecting = false;
    for msg in std::mem::take(&mut d.backlog) {
        if !connecting
            && msg["method"] == "mcpServer/startupStatus/updated"
            && msg["params"]["status"] == "starting"
        {
            env.emit(SessionEvent::State(State::Starting(Phase::ConnectingTools)))
                .await?;
            connecting = true;
        }
        let events = d.receive(link, msg).await?;
        env.apply(d, events).await?
    }
    if matches!(d.provider, Provider::Acp { .. })
        && let Some(event) = acp::finish_chunk(d)
    {
        env.apply(d, vec![event]).await?
    }
    {
        let mut v = env.entry.view.lock().expect("view");
        v.ready = true;
        v.awake = true;
    }
    let state = if d.requests.is_empty() {
        State::Ready { awake: true }
    } else {
        State::NeedsYou {
            turn: d.turn.clone(),
        }
    };
    env.emit(SessionEvent::State(state)).await?;
    Ok(())
}
fn exited(status: std::process::ExitStatus) -> Failure {
    #[cfg(unix)]
    let signal = {
        use std::os::unix::process::ExitStatusExt;
        status.signal()
    };
    #[cfg(windows)]
    let signal = None;
    Failure::Exited {
        code: status.code(),
        signal,
    }
}
/// Fit to stand among a program's arguments as the name of something.
fn named(name: &str) -> bool {
    !name.is_empty() && name.len() <= 512 && !name.starts_with('-') && !name.contains('\0')
}
async fn folder_told(folder: &std::path::Path) -> Result<Known, Failure> {
    let folder = folder.to_owned();
    tokio::task::spawn_blocking(move || crate::folder::told(&folder))
        .await
        .map_err(|_| Failure::Storage)
}
async fn configure(
    d: &mut Driver,
    link: &mut Link,
    spec: &mut StartSpec,
    change: ConfigChange,
) -> Result<bool, Failure> {
    match change {
        ConfigChange::Mode(mode) => {
            match d.provider {
                Provider::Claude => {
                    let mode = claude::permission_mode(&mode)?;
                    let ask = json!({"subtype":"set_permission_mode","mode":mode});
                    let id = claude::control(link, ask).await?;
                    d.strict.insert(id);
                }
                Provider::Acp { .. } => {
                    let (method, params) = acp::mode_change(d, &mode);
                    d.tracked(link, method, params).await?
                }
                Provider::Codex => {}
            }
            spec.mode = mode.clone();
            d.mode = mode;
        }
        ConfigChange::Model(model) => {
            match d.provider {
                Provider::Claude => {
                    claude::control(link, json!({"subtype":"set_model","model":model})).await?;
                }
                Provider::Acp { .. } => {
                    d.tracked(
                        link,
                        "session/set_config_option",
                        json!({"sessionId":d.native,"configId":d.model_config,"value":model}),
                    )
                    .await?
                }
                Provider::Codex => {}
            }
            spec.model = Some(model.clone());
            d.model = Some(model);
        }
        ConfigChange::Effort(effort) => {
            if matches!(d.provider, Provider::Acp { .. }) {
                if !d.caps.efforts.contains(&effort) {
                    return Err(Failure::Protocol);
                }
                d.tracked(
                    link,
                    "session/set_config_option",
                    json!({"sessionId":d.native,"configId":d.effort_config,"value":effort}),
                )
                .await?;
            }
            spec.effort = Some(effort.clone());
            d.effort = Some(effort);
            return Ok(d.provider == Provider::Claude);
        }
    }
    Ok(false)
}
/// A choice made while the process sleeps: the next wake starts with it.
fn asleep(spec: &mut StartSpec, change: ConfigChange) {
    match change {
        ConfigChange::Model(model) => spec.model = Some(model),
        ConfigChange::Effort(effort) => spec.effort = Some(effort),
        ConfigChange::Mode(mode) => spec.mode = mode,
    }
}
async fn drive(
    env: &SessionEnv,
    d: &mut Driver,
    link: &mut Link,
    spec: &mut StartSpec,
    rx: &mut mpsc::Receiver<Intent>,
) -> Result<bool, Failure> {
    use tokio::time::{sleep_until, Instant};
    let mut idle_since = None;
    let mut restart_when_quiet = false;
    loop {
        let quiet = d.turn.is_none()
            && !d.awaiting_reply()
            && d.requests.is_empty()
            && !env.entry.view.lock().expect("view").busy;
        if restart_when_quiet && quiet {
            return Ok(true);
        }
        let idle = quiet && !d.native.0.is_empty() && d.caps.resume_after_restart;
        if !idle {
            idle_since = None
        }
        let deadline = if idle {
            Some(*idle_since.get_or_insert_with(Instant::now) + bounds::IDLE)
        } else {
            None
        };
        let cmd = tokio::select! {
            biased;
            completion=link.input.progress()=>{
                let event = completion?;
                env.apply(d, vec![event]).await?;
                continue
            }
            cmd=rx.recv()=>cmd.ok_or(Failure::Overloaded)?,
            frame=link.lines.next()=>{
                match frame? {
                    Some(frame)=>{
                        let events=d.receive(link,frame).await?;
                        env.apply(d,events).await?;
                        continue
                    }
                    None=>return Err(exited(tokio::time::timeout(Duration::from_secs(1),link.process.exited()).await.map_err(|_|Failure::Protocol)??))
                }
            }
            status=link.process.exited()=>{
                let failure=exited(status?);
                // A descendant can hold stdout open after the leader exits.
                let _=tokio::time::timeout(Duration::from_millis(200),async{
                    while let Some(v)=link.lines.next().await? {
                        let events=d.receive(link,v).await?;env.apply(d,events).await?;
                    }
                    Ok::<_, Failure>(())
                }).await;
                return Err(failure)
            }
            _=async{if let Some(end)=deadline{sleep_until(end).await}},if idle=>{
                // A server belongs to the live process tree. Never sleep
                // through a listener (or an inconclusive ownership check).
                if !link.process.listeners().addresses().await.is_ok_and(|a|a.is_empty()){
                    idle_since=None;
                    continue
                }
                let mut v=env.entry.view.lock().expect("view");
                if !v.busy{v.ready=false;return Ok(false)}
                continue
            }
        };
        idle_since = None;
        match cmd {
            Intent::Send(input, _, leases) => {
                if let Some(link) = &input.link {
                    env.emit(SessionEvent::LinkedInput { link: link.clone() })
                        .await?;
                }
                env.hold_attachments(&input, leases, d.turn.as_ref());
                let steered = input.steer.is_some();
                let events = d
                    .send(link, spec, &input.input, input.turn, input.steer)
                    .await?;
                env.apply(d, events).await?;
                if steered {
                    let idle = {
                        let mut view = env.entry.view.lock().expect("view");
                        view.queued = view.queued.saturating_sub(1);
                        view.busy = d.turn.is_some() || view.queued > 0;
                        !view.busy
                    };
                    if idle {
                        env.emit(SessionEvent::State(State::Ready { awake: true }))
                            .await?
                    }
                }
            }
            Intent::Interrupt => d.interrupt(link).await?,
            Intent::Compact => {
                let params = json!({"threadId":d.native});
                d.optional(link, "thread/compact/start", params, Optional::Compact)
                    .await?;
            }
            Intent::Answer(id, answer) => {
                if d.requests.contains_key(&id) {
                    d.answer(link, &id, &answer).await?;
                }
            }
            Intent::Configure(change) => {
                // A change that needs a fresh process waits for the turn in flight.
                restart_when_quiet |= configure(d, link, spec, change).await?;
            }
        }
    }
}
async fn run(
    rt: std::sync::Weak<Runtime>,
    mut env: SessionEnv,
    spec: &mut StartSpec,
    slot: Slot,
    mut rx: mpsc::Receiver<Intent>,
    mut stop: watch::Receiver<Option<StopReason>>,
    (ready, done): (
        oneshot::Sender<Result<(), StartRefusal>>,
        watch::Sender<bool>,
    ),
) {
    let mut ready = Some(ready);
    let mut slot = Some(slot);
    let mut link: Option<Link> = None;
    let mut d = Driver::new(spec);
    let mut step = SessionStep::Locate;
    let session = async {
        let mut leases = std::mem::take(&mut env.first_attachments);
        let mut prompt = match &mut spec.launch {
            Launch::New { prompt } => prompt.take().map(|input| {
                let message = Message::new(&spec.provider, input);
                if message.turn.is_some() {
                    env.entry
                        .view
                        .lock()
                        .expect("view")
                        .accepted
                        .push_back(message.clone())
                }
                message
            }),
            _ => None,
        };
        loop {
            step = SessionStep::Locate;
            env.log.write(format_args!("phase={step}"));
            let loc = match &env.custom {
                Some(loc) => loc.clone(),
                None => tokio::time::timeout(
                    Duration::from_secs(10),
                    rt.upgrade()
                        .ok_or(Failure::Spawn)?
                        .located(&spec.provider, false),
                )
                .await
                .map_err(|_| Failure::SpawnTimeout)?
                .ok_or(Failure::NotInstalled)?,
            };
            if loc.below_floor {
                return Err::<(), _>(Failure::BelowFloor);
            }
            if loc.signed_in == SignedIn::No {
                return Err(Failure::SignedOut);
            }
            d = Driver::new(spec);
            step = SessionStep::Spawn;
            let initialized = tokio::time::timeout(
                Duration::from_secs(15),
                initialize(&env, &loc, spec, &mut d, &mut link),
            )
            .await
            .map_err(|_| {
                if link.is_some() {
                    Failure::HandshakeTimeout
                } else {
                    Failure::SpawnTimeout
                }
            })
            .and_then(|r| r);
            if let Some(l) = &link {
                env.log.write(format_args!(
                    "handshake_ms={} step={} success={}",
                    l.opened.elapsed().as_millis(),
                    l.step,
                    initialized.is_ok()
                ));
            }
            initialized?;
            let transport = link.as_mut().expect("initialized");
            if let Some(input) = prompt.take() {
                if let Some(link) = &input.link {
                    env.emit(SessionEvent::LinkedInput { link: link.clone() })
                        .await?;
                }
                env.hold_attachments(&input, std::mem::take(&mut leases), d.turn.as_ref());
                {
                    let mut v = env.entry.view.lock().expect("view");
                    v.busy = true;
                    v.queued = v.queued.max(1)
                }
                transport.step = SessionStep::FirstMessage;
                tokio::time::timeout(Duration::from_secs(15), async {
                    let events = d.send(transport, spec, &input.input, input.turn, None).await?;
                    env.apply(&mut d, events).await?;
                    while transport.input.pending() {
                        tokio::select! {
                            biased;
                            result = transport.input.one() => {
                                if let Some(event) = result? { env.apply(&mut d, vec![event]).await?; }
                            }
                            frame = transport.lines.next() => {
                                let frame = frame?.ok_or(Failure::Protocol)?;
                                let events = d.receive(transport, frame).await?;
                                env.apply(&mut d, events).await?;
                            }
                        }
                    }
                    Ok::<_, Failure>(())
                }).await.map_err(|_| Failure::FirstMessageTimeout)??;
            }
            transport.step = SessionStep::Session;
            if let Some(reply) = ready.take() {
                let _ = reply.send(Ok(()));
            }
            let restart = drive(&env, &mut d, transport, spec, &mut rx).await?;
            env.entry.view.lock().expect("view").ready = false;
            link.take().expect("live").stop().await;
            spec.launch = Launch::Continue(d.native.clone());
            if restart {
                continue;
            }
            drop(slot.take());
            {
                let mut v = env.entry.view.lock().expect("view");
                v.history.evict();
                v.stderr = None;
                v.awake = false;
                v.ready = true;
            }
            env.emit(SessionEvent::State(State::Ready { awake: false }))
                .await?;
            loop {
                match rx.recv().await {
                    Some(Intent::Send(input, Some(permit), staged)) => {
                        leases = staged;
                        slot = Some(permit);
                        prompt = Some(input);
                        break;
                    }
                    Some(Intent::Configure(change)) => asleep(spec, change),
                    // It fell asleep first: there is nothing to sum up now.
                    Some(Intent::Compact) => {}
                    _ => return Err(Failure::Overloaded),
                }
            }
        }
    };
    let failure = tokio::select! {biased;_=stop.changed()=>None,result=session=>result.err()};
    env.entry.view.lock().expect("view").ready = false;
    if let Some(reply) = ready {
        let _ = reply.send(Err(StartRefusal::SessionEnded));
    }
    {
        let mut v = env.entry.view.lock().expect("view");
        v.diagnostics.unknown_events = d.unknown;
        if let Some(l) = &link {
            v.diagnostics.malformed_lines = l.lines.malformed
        }
    }
    drop(rx);
    if failure.is_none() {
        let _ = env.emit(SessionEvent::State(State::Stopping)).await;
    }
    let mut completed = vec![];
    let step = link.as_ref().map_or(step, |l| l.step);
    if let Some(mut l) = link
        && failure.is_none()
    {
        if l.input.prepare_stop() {
            let _ = tokio::time::timeout(Duration::from_millis(200), async {
                if d.turn.is_some() {
                    let _ = d.interrupt(&mut l).await;
                }
                for request in d.requests.values().filter(|r| !r.answering) {
                    let reply = match d.provider {
                        Provider::Claude => claude::answer(request, &Answer::Cancel),
                        Provider::Codex => codex::answer(request, &Answer::Cancel),
                        Provider::Acp { .. } => acp::answer(request, &Answer::Cancel),
                    };
                    if let Ok(reply) = reply {
                        let _ = l.write(&reply).await;
                    }
                }
                let _ = l.input.flush(&mut completed).await;
            })
            .await;
        }
        let until = *env.entry.deadline.lock().expect("shutdown deadline");
        if let Some(until) = until {
            let _ = tokio::time::timeout_at(until, l.stop()).await;
        } else {
            l.stop().await;
        }
    }
    env.leases.lock().expect("turn attachment leases").clear();
    env.first_attachments.clear();
    drop(slot);
    let stderr = env.entry.view.lock().expect("view").stderr.take();
    let line = if let Some(mut stderr) = stderr {
        stderr_line(&stderr.finish().await)
    } else {
        None
    };
    if let Some(failure) = &failure {
        // Its name alone: the rest can hold words of the program.
        let why = format!("{failure:?}");
        let why = why.split(|c: char| !c.is_alphanumeric()).next();
        env.log.write(format_args!(
            "failed step={step} why={} stderr={}",
            why.unwrap_or("-"),
            line.as_deref().unwrap_or("-")
        ));
        let mut v = env.entry.view.lock().expect("view");
        v.diagnostics.failed_step = Some(step);
        v.diagnostics.failure_details = line;
    } else if let Some(line) = line {
        env.log.write(format_args!("stderr={line}"));
    }
    let reason = stop.borrow().clone().unwrap_or(StopReason::AppClosed);
    env.finish = Some(done.clone());
    let pending = env.pending.lock().expect("pending event").take();
    if let Some(event) = pending {
        let _ = env.events.deliver(event, &done).await;
    }
    let _ = env.apply(&mut d, completed).await;
    let _ = env.settle(&mut d).await;
    let outcome = failure
        .clone()
        .map(TurnOutcome::Failed)
        .unwrap_or(TurnOutcome::Interrupted);
    let accepted = std::mem::take(&mut env.entry.view.lock().expect("view").accepted);
    for message in accepted {
        let turn = message.turn.expect("accepted Claude turn");
        if d.turn.as_ref() == Some(&turn) {
            d.turn = None
        }
        let status = if failure.is_some() {
            ItemStatus::Failed
        } else {
            ItemStatus::Interrupted
        };
        let item = message.input.user_item(turn.clone(), status);
        let updated = env
            .entry
            .view
            .lock()
            .expect("view")
            .history
            .settle_user(item, message.revision);
        if let Ok(item) = updated {
            let _ = env.emit(SessionEvent::Item(item)).await;
        }
        let _ = env
            .emit(SessionEvent::TurnEnded {
                turn,
                outcome: outcome.clone(),
            })
            .await;
    }
    if let Some(turn) = d.turn.take() {
        let _ = env.emit(SessionEvent::TurnEnded { turn, outcome }).await;
    }
    let _ = env
        .emit(SessionEvent::State(
            failure.map(State::Failed).unwrap_or(State::Stopped(reason)),
        ))
        .await;
    if let Some(rt) = rt.upgrade() {
        let mut registry = rt.registry.lock().expect("sessions");
        registry.entries.remove(&env.entry.id);
        if !registry.closed {
            registry.recent.retain(|(id, _)| id != &env.entry.id);
            if registry.recent.len() == 512 {
                registry.recent.pop_front();
            }
            registry.recent.push_back((
                env.entry.id.clone(),
                env.entry.view.lock().expect("view").diagnostics.clone(),
            ));
        }
    }
    done.send_replace(true);
}

#[cfg(test)]
mod delivery_tests {
    use super::*;
    #[tokio::test]
    async fn reliable_staging_is_limited_by_bytes_before_message_count() {
        let (tx, _stalled) = mpsc::channel(1);
        let delivery = Delivery::new(tx);
        delivery.start();
        let id = SessionId(ulid::Ulid::new());
        let mut count = 0;
        loop {
            let event = HostEvent::Session {
                id: id.clone(),
                event: SessionEvent::TurnDiff {
                    turn: TurnId("turn".into()),
                    diff: "x".repeat(bounds::TURN_DIFF),
                },
            };
            if delivery.stage(event).is_some() {
                break;
            }
            count += 1;
        }
        assert!(count > 1 && count < bounds::EVENTS);
        let retained = STAGE_BYTES - delivery.bytes.available_permits();
        eprintln!("Staged {count} reliable diffs, {retained} / {STAGE_BYTES} charged bytes");
        assert!(retained <= STAGE_BYTES && STAGE_BYTES - retained < bounds::TURN_DIFF);
    }
}
