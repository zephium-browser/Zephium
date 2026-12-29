//! A program at work. The person sees it on the canvas like a run of
//! Zephium's own, may say something to it, answers what it asks and stops it.
use super::*;
use std::{
    collections::HashMap,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
use workspace::{Action, Activity, Command, Event, Permission};

/// How long the work stays open while nothing is asked of it.
const IDLE: Duration = Duration::from_secs(300);
/// How long after its last command it counts as at rest.
const REST: Duration = Duration::from_secs(2);
/// How long a stop holds, whatever the program tries meanwhile.
const HELD: Duration = Duration::from_secs(300);
/// How long the person may take to answer. A page read longer ago than two
/// minutes has to be read again before anything is pressed on it.
const ANSWER: Duration = Duration::from_secs(110);

/// What a program said it is at.
struct Tells {
    scope: Scope,
    run: ResourceId,
    line: String,
    at: Instant,
}
/// One that works is heard of at least this often.
const HEARD: Duration = Duration::from_secs(60);

#[derive(Default)]
pub(super) struct Visits {
    live: Mutex<HashMap<String, Arc<Visit>>>,
    stopped: Mutex<HashMap<String, Instant>>,
    /// Where each program worked last.
    homes: Mutex<HashMap<String, WorkspaceId>>,
    /// What each said it is at: a task it took, or its own work.
    tells: Mutex<HashMap<String, Tells>>,
    opening: tokio::sync::Mutex<()>,
}

pub(super) struct Visit {
    pub session: outside::Session,
    pub client: String,
    pub label: String,
    revoked: watch::Receiver<bool>,
    /// Started by the person inside Zephium, with a session of its own.
    launched: bool,
    /// It says itself how far it is, so nobody else ends its work.
    tells: AtomicBool,
    state: Mutex<State>,
    over: watch::Sender<bool>,
    /// Something is asked of it again.
    begun: tokio::sync::Notify,
    asking: tokio::sync::Mutex<()>,
}

struct ReadPage {
    card: CardId,
    url: String,
    text: Arc<str>,
    picture: Option<String>,
    read_ms: i64,
}

struct State {
    read: std::collections::HashSet<CardId>,
    notes: usize,
    answer: bool,
    used: Instant,
    busy: usize,
    said: Vec<String>,
    asks: HashMap<ResourceId, oneshot::Sender<bool>>,
    texts: Vec<ReadPage>,
    offers: Option<(CardId, Revision, Vec<Action>)>,
    /// What searches found, with more than is kept on the canvas.
    subjects: Vec<(CardId, Arc<zephium_search::Subject>)>,
}

/// Counts a command of the visit while it runs.
pub(super) struct Turn(pub(super) Arc<Visit>);
impl std::ops::Deref for Turn {
    type Target = Visit;
    fn deref(&self) -> &Visit {
        &self.0
    }
}
impl Drop for Turn {
    fn drop(&mut self) {
        let mut state = self.0.state();
        state.busy -= 1;
        state.used = Instant::now();
    }
}

impl Visit {
    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
    pub fn key(&self) -> Key {
        let scope = self.session.scope;
        Key {
            profile: scope.profile,
            space: scope.space,
            workspace: scope.workspace.unwrap_or_else(|| 0.into()),
            run: self.session.run,
        }
    }
    pub fn origin(&self) -> Origin {
        Origin::Agent(self.session.card)
    }
    fn turn(self: &Arc<Self>) -> Turn {
        self.state().busy += 1;
        self.begun.notify_one();
        Turn(self.clone())
    }
    /// Ends the command at once when the person stops the work.
    pub async fn unless_stopped<T>(&self, work: impl Future<Output = Told<T>>) -> Told<T> {
        let mut over = self.over.subscribe();
        tokio::select! {
            biased;
            _ = over.wait_for(|over| *over) => Err(Refusal::Stopped),
            result = work => result,
        }
    }
    /// What the person said to it since its last command.
    pub fn said(&self) -> Vec<String> {
        std::mem::take(&mut self.state().said)
    }
    pub fn text(&self, card: CardId, url: &str) -> Option<Arc<str>> {
        let state = self.state();
        let row = state
            .texts
            .iter()
            .find(|t| t.card == card && t.url == url)?;
        Some(row.text.clone())
    }
    pub fn forget_text(&self, card: CardId) {
        self.state().texts.retain(|t| t.card != card);
    }
    pub fn source(&self, card: &Card, url: &str) -> Told<workspace::Source> {
        let state = self.state();
        let row = state
            .texts
            .iter()
            .find(|t| t.card == card.id && t.url == url)
            .ok_or_else(|| {
                Refusal::say(
                    "Read every cited page again in this workspace before putting the answer.",
                )
            })?;
        Ok(workspace::Source::guest(
            card,
            url.to_owned(),
            &row.text,
            row.picture.clone(),
            row.read_ms,
        ))
    }
    pub fn keep_text(&self, card: CardId, url: String, text: Arc<str>, picture: Option<String>) {
        let mut state = self.state();
        state.texts.retain(|t| t.card != card);
        if state.texts.len() == 8 {
            state.texts.remove(0);
        }
        state.texts.push(ReadPage {
            card,
            url,
            text,
            picture,
            read_ms: jiff::Timestamp::now().as_millisecond(),
        });
    }
    pub fn step(&self, web: &dyn Web, step: Activity) {
        {
            let mut state = self.state();
            match step {
                Activity::Read(id, _) => {
                    state.read.insert(id);
                }
                Activity::Note(_) => state.notes += 1,
                Activity::Answer(_) => state.answer = true,
                _ => {}
            }
        }
        web.tell(self.session.run, Event::Step(step));
    }
    pub fn keep_subject(&self, card: CardId, subject: Arc<zephium_search::Subject>) {
        let mut state = self.state();
        if state.subjects.len() == 8 {
            state.subjects.remove(0);
        }
        state.subjects.push((card, subject));
    }
    /// Only the latest list counts: a page is one document at a time.
    pub fn offer(&self, card: CardId, changed: Revision, actions: Vec<Action>) {
        self.state().offers = Some((card, changed, actions));
    }
    pub fn take_offer(&self, card: CardId, number: u16) -> Told<(Revision, Action)> {
        let (of, changed, mut actions) = self.state().offers.take().ok_or(Refusal::Conflict)?;
        let at = usize::from(number).checked_sub(1);
        match at.filter(|&at| of == card && at < actions.len()) {
            Some(at) => Ok((changed, actions.swap_remove(at))),
            None => Err(Refusal::say(
                "That number is not in the latest list of this page. use without press shows it again.",
            )),
        }
    }
}

impl Visits {
    pub fn home(&self, client: &str) -> Option<WorkspaceId> {
        self.homes.lock().ok()?.get(client).copied()
    }
    pub fn settle(&self, client: &str, workspace: WorkspaceId) {
        if let Ok(mut homes) = self.homes.lock() {
            homes.insert(client.into(), workspace);
        }
    }
    fn told(&self, client: &str) -> Option<(Scope, ResourceId)> {
        let tells = self.tells.lock().ok()?;
        tells.get(client).map(|t| (t.scope, t.run))
    }
    /// What it said last, where that is long ago by now.
    fn long_ago(&self, client: &str) -> Option<(ResourceId, String)> {
        let mut tells = self.tells.lock().ok()?;
        let tells = tells.get_mut(client)?;
        (tells.at.elapsed() > HEARD).then(|| {
            tells.at = Instant::now();
            (tells.run, tells.line.clone())
        })
    }
    fn tell(&self, client: &str, at: Option<Tells>) {
        if let Ok(mut tells) = self.tells.lock() {
            match at {
                Some(at) => tells.insert(client.into(), at),
                None => tells.remove(client),
            };
        }
    }
    /// The run a program is at in this workspace without having said what
    /// it does.
    pub fn untold(&self, at: &Place) -> Option<ResourceId> {
        let live = self.live.lock().ok()?;
        let visit = live.get(&at.caller.client)?;
        let here = visit.session.scope == at.scope && !visit.launched;
        (here && !visit.tells.load(Ordering::Relaxed) && !*visit.over.borrow())
            .then_some(visit.session.run)
    }
    pub fn live(&self) -> Vec<Arc<Visit>> {
        self.live
            .lock()
            .map(|l| l.values().cloned().collect())
            .unwrap_or_default()
    }
    pub fn subject(&self, client: &str, card: CardId) -> Option<Arc<zephium_search::Subject>> {
        let live = self.live.lock().ok()?;
        let state = live.get(client)?.state();
        let row = state.subjects.iter().find(|s| s.0 == card)?;
        Some(row.1.clone())
    }
    fn held(&self, client: &str) -> bool {
        self.stopped.lock().is_ok_and(|mut stopped| {
            stopped.retain(|_, at| at.elapsed() < HELD);
            stopped.contains_key(client)
        })
    }
}

impl WorkspaceControl {
    pub(super) fn may_work(&self, at: &Place) -> Told<()> {
        if self.visits.held(&at.caller.client) {
            return Err(Refusal::Stopped);
        }
        Ok(())
    }
    /// The visit this command belongs to, begun if need be.
    pub(super) async fn visit(&self, at: &Place, words: &str) -> Told<Turn> {
        let web = self.web()?;
        let client = &at.caller.client;
        self.may_work(at)?;
        // What it does belongs to what it said it is at.
        let told = self.visits.told(client);
        let told = told.filter(|(scope, _)| *scope == at.scope && at.caller.session.is_none());
        let _one = self.visits.opening.lock().await;
        let found = self
            .visits
            .live
            .lock()
            .map_err(|_| Refusal::Unavailable)?
            .get(client)
            .filter(|v| !*v.over.borrow())
            .cloned();
        if let Some(visit) = found {
            let same = told.is_none_or(|(_, run)| visit.session.run == run);
            if visit.session.scope == at.scope && same && !*visit.revoked.borrow() {
                visit.tells.fetch_or(told.is_some(), Ordering::Relaxed);
                self.still_there(at).await;
                return Ok(visit.turn());
            }
            // It moved on to another workspace. The work here is done.
            self.leave(&visit, TaskState::Done).await;
        }
        let label = at.caller.label.clone();
        let title = zephium_control::reply::line(words, 120);
        let owner = ResourceId::parse(client).ok_or(Refusal::Scope)?;
        let launched = at.caller.session.as_deref().and_then(ResourceId::parse);
        let session = {
            let (scope, label, title) = (at.scope, label.clone(), title.clone());
            at.step(Right::Change, move |w| {
                if let Some(run) = launched {
                    let record = w.records.sessions.get(&run).ok_or(Refusal::NotFound)?;
                    if record.session.scope != scope {
                        return Err(Refusal::Bound);
                    }
                    return Ok(record.session);
                }
                let session = match told.filter(|(_, run)| w.goes_on(scope, *run)) {
                    Some((_, run)) => w.visit_on(scope, run, title, label),
                    None => w.begin_visit(scope, title, label),
                };
                let session = session.map_err(refusal)?;
                w.records
                    .sessions
                    .get_mut(&session.run)
                    .ok_or(Refusal::Unavailable)?
                    .client = Some(owner);
                Ok(session)
            })
            .await?
        };
        // What it was at has ended meanwhile, so this is something new.
        let told = told.filter(|(_, run)| *run == session.run);
        if told.is_none() && launched.is_none() {
            self.visits.tell(client, None);
        }
        let visit = Arc::new(Visit {
            session,
            client: client.clone(),
            label,
            revoked: at.revoked.clone(),
            launched: launched.is_some(),
            tells: AtomicBool::new(told.is_some()),
            state: Mutex::new(State {
                read: Default::default(),
                notes: 0,
                answer: false,
                used: Instant::now(),
                busy: 0,
                said: vec![],
                asks: HashMap::new(),
                texts: vec![],
                offers: None,
                subjects: vec![],
            }),
            over: watch::channel(false).0,
            asking: Default::default(),
            begun: Default::default(),
        });
        let asks = match web.begin(visit.key(), owner, &visit.label, &title) {
            Ok(asks) => asks,
            Err(error) => {
                self.leave(&visit, TaskState::Cancelled).await;
                return Err(refusal(error));
            }
        };
        self.visits
            .live
            .lock()
            .map_err(|_| Refusal::Unavailable)?
            .insert(client.clone(), visit.clone());
        let turn = visit.turn();
        tokio::spawn(self.clone().attend(visit, asks, at.revoked.clone()));
        Ok(turn)
    }

    async fn attend(
        self,
        visit: Arc<Visit>,
        mut asks: workspace::Commands,
        mut revoked: watch::Receiver<bool>,
    ) {
        let mut over = visit.over.subscribe();
        let mut rests = false;
        let state = loop {
            let ask = tokio::select! {
                biased;
                _ = over.wait_for(|over| *over) => return,
                _ = revoked.wait_for(|cut| *cut) => break TaskState::Cancelled,
                ask = asks.recv() => ask,
                () = visit.begun.notified() => {
                    rests = false;
                    continue;
                }
                () = tokio::time::sleep(if rests { Duration::from_secs(20) } else { REST }) => {
                    let (busy, used) = {
                        let state = visit.state();
                        (state.busy > 0, state.used)
                    };
                    if !busy && used.elapsed() >= IDLE {
                        break TaskState::Done;
                    }
                    if !busy
                        && !rests
                        && used.elapsed() >= REST
                        && let Some(web) = &self.web
                    {
                        web.rest(visit.session.run);
                        rests = true;
                    }
                    continue;
                }
            };
            match ask {
                Some(Command::Correct(words)) => {
                    if let Some(web) = &self.web {
                        web.tell(visit.session.run, Event::Heard(words.clone()));
                    }
                    let mut state = visit.state();
                    if state.said.len() < 8 {
                        state.said.push(words);
                    }
                }
                Some(Command::Decide(id, yes)) => {
                    if let Some(answer) = visit.state().asks.remove(&id) {
                        let _ = answer.send(yes);
                    }
                }
                Some(Command::Stop | Command::Pause) => {
                    if let Ok(mut stopped) = self.visits.stopped.lock() {
                        stopped.insert(visit.client.clone(), Instant::now());
                    }
                    if visit.launched {
                        let _ = self.stops.send(visit.session);
                    }
                    break TaskState::Cancelled;
                }
                None => break TaskState::Done,
            }
        };
        self.leave(&visit, state).await;
    }

    /// Its place in the book of those that work now is free again.
    fn over(&self, visit: &Arc<Visit>) -> bool {
        if visit.over.send_replace(true) {
            return false;
        }
        if let Ok(mut live) = self.visits.live.lock()
            && live
                .get(&visit.client)
                .is_some_and(|v| Arc::ptr_eq(v, visit))
        {
            live.remove(&visit.client);
        }
        true
    }

    fn end(&self, visit: &Arc<Visit>, state: TaskState) {
        if self.over(visit)
            && let Some(web) = &self.web
        {
            web.end(visit.session.run, state);
        }
    }

    pub(super) async fn leave(&self, visit: &Arc<Visit>, state: TaskState) {
        if !self.over(visit) {
            return;
        }
        let tells = visit.tells.load(Ordering::Relaxed);
        let stopped = state == TaskState::Cancelled;
        if tells && stopped {
            self.visits.tell(&visit.client, None);
        }
        // Going quiet does not end what it said it is at.
        if !visit.launched && (!tells || stopped) {
            let step = match state {
                TaskState::Done => {
                    let s = visit.state();
                    work_summary(s.read.len(), s.notes, s.answer, false)
                }
                _ => "Stopped".to_owned(),
            };
            let _ = self.product.status(visit.session, state, step).await;
        }
        if let Some(web) = &self.web {
            web.end(visit.session.run, state);
        }
    }

    /// The program said what it is at. That is the work a person sees, with
    /// everything it opens and leaves.
    pub(super) async fn tells(&self, at: &Place, run: ResourceId, line: &str, named: bool) {
        self.begins(at, run, line);
        let Ok(visit) = self.visit(at, line).await else {
            return;
        };
        if named {
            let _ = self
                .product
                .name_session(visit.session, line.to_owned())
                .await;
        }
        self.says(&visit, line).await;
    }
    fn begins(&self, at: &Place, run: ResourceId, line: &str) {
        let tells = Tells {
            scope: at.scope,
            run,
            line: line.to_owned(),
            at: Instant::now(),
        };
        self.visits.tell(&at.caller.client, Some(tells));
    }
    /// What it does shows that it still works, also where it says nothing.
    async fn still_there(&self, at: &Place) {
        if let Some((run, line)) = self.visits.long_ago(&at.caller.client) {
            let say = |client| Drive::Say {
                client,
                run,
                state: WorkState::Working,
                line,
            };
            let _ = self.say(at.clone(), say).await;
        }
    }

    /// It goes on with what it said it is at, also after it was quiet.
    pub(super) async fn returns(&self, at: &Place, run: ResourceId, line: &str) {
        self.begins(at, run, line);
        let _ = self.visit(at, line).await;
    }

    /// One line in its own words, for the person to read.
    async fn says(&self, visit: &Visit, line: &str) {
        if let Some(web) = &self.web {
            web.tell(visit.session.run, Event::Text(line.to_owned()));
        }
        let _ = self.product.said(visit.session, line.to_owned()).await;
    }

    /// It is done with it, or could not do it.
    pub(super) async fn told_end(&self, at: &Place, run: ResourceId, line: &str, state: TaskState) {
        self.visits.tell(&at.caller.client, None);
        let visit = self.visits.live().into_iter();
        let visit = visit.into_iter().find(|v| v.session.run == run);
        match visit {
            Some(visit) => {
                self.says(&visit, line).await;
                visit.tells.store(true, Ordering::Relaxed);
                self.end(&visit, state);
            }
            // It said nothing for a while, and its card is still there.
            None => {
                let _ = self.product.said_of(at.scope, run, line.to_owned()).await;
            }
        }
    }

    /// Settles all work before the profile closes.
    pub async fn close(&self) {
        for visit in self.visits.live() {
            self.leave(&visit, TaskState::Done).await;
        }
    }

    /// One question at a time, in the place where runs ask theirs.
    pub(super) async fn ask(
        &self,
        name: catalog::Name,
        visit: &Visit,
        card: CardId,
        effect: workspace::Effect,
        target: String,
        (preview, cost): (String, Option<String>),
    ) -> Told<bool> {
        if !name.goes(effect.reach()) {
            return Err(Refusal::Scope);
        }
        let web = self.web()?;
        let _one = visit.asking.lock().await;
        let id = ResourceId::generate();
        let (send, answer) = oneshot::channel();
        // Dropping a cancelled call also withdraws its live question, and a
        // yes that nobody waits for any more.
        struct Question<'a>(&'a Visit, ResourceId, &'a dyn Web, Activity);
        impl Drop for Question<'_> {
            fn drop(&mut self) {
                self.0.state().asks.remove(&self.1);
                self.2.tell(self.0.session.run, Event::Step(self.3));
            }
        }
        let mut question = Question(visit, id, web.as_ref(), Activity::Declined);
        visit.state().asks.insert(id, send);
        let run = visit.session.run;
        let step = |s| web.tell(run, Event::Step(s));
        let say = |state, words| self.product.status(visit.session, state, words);
        web.tell(
            run,
            Event::Permission(Permission {
                id,
                card,
                effect,
                target,
                preview,
                cost,
                why: String::new(),
            }),
        );
        step(Activity::Asked(card, effect));
        let _ = say(TaskState::NeedsYou, "Waiting for your decision").await;
        let answer = tokio::time::timeout(ANSWER, answer).await;
        let _ = say(TaskState::Running, "Continued").await;
        if matches!(answer, Ok(Ok(true))) {
            question.3 = Activity::Approved;
        }
        drop(question);
        match answer {
            Ok(Ok(yes)) => Ok(yes),
            _ => Err(Refusal::Unanswered),
        }
    }
}

impl Worker<'_> {
    /// A run and its card for a program from outside.
    fn begin_visit(
        &mut self,
        scope: Scope,
        title: String,
        label: String,
    ) -> Result<outside::Session, Error> {
        if self.records.sessions.len() >= 256 {
            self.forget_oldest_visit(scope);
        }
        let session = self.open_session(scope, title, vec![], provider(&label), None)?;
        self.settle_down(&session, &[])?;
        Ok(session)
    }
    fn goes_on(&self, scope: Scope, run: ResourceId) -> bool {
        matches!(self.read(scope, Query::Task(run)), Ok(View::Task(t)) if !t.state.closed())
    }
    /// The card for a run it was given or began itself.
    fn visit_on(
        &mut self,
        scope: Scope,
        run: ResourceId,
        title: String,
        label: String,
    ) -> Result<outside::Session, Error> {
        if let Some(record) = self.records.sessions.get(&run) {
            return match record.session.scope == scope {
                true => Ok(record.session),
                false => Err(Error::Conflict),
            };
        }
        if self.records.sessions.len() >= 256 {
            self.forget_oldest_visit(scope);
        }
        let View::Task(task) = self.read(scope, Query::Task(run))? else {
            return Err(Error::Missing);
        };
        let given = task.context.cards;
        let origin = given.first().copied().map_or(Origin::Field, Origin::Card);
        let title = match task.title.trim().is_empty() {
            true => title,
            false => task.title,
        };
        let session = self.shown_session(scope, run, title, origin, provider(&label))?;
        self.settle_down(&session, &given)?;
        Ok(session)
    }
    /// It lies at the right of what it was given, or under everything.
    fn settle_down(&mut self, session: &outside::Session, given: &[CardId]) -> Result<(), Error> {
        let snapshot = self.snapshot(session.scope)?;
        let canvas = snapshot.canvas.as_ref().ok_or(Error::Missing)?;
        let others = || canvas.cards.iter().filter(|c| c.id != session.card);
        let end = |b: &Bounds| (b.x + i32::from(b.width), b.y + i32::from(b.height));
        let size = |x, y| Bounds {
            x,
            y,
            width: WORK.0,
            height: WORK.1,
        };
        let free = |at: &Bounds| !others().any(|c| overlap(at, &c.bounds));
        let mine = || others().filter(|c| given.contains(&c.id));
        let beside = mine()
            .map(|c| end(&c.bounds).0)
            .max()
            .zip(mine().map(|c| c.bounds.y).min());
        let beside = beside.map(|(x, y)| size(x + APART, y)).filter(free);
        let below = || {
            let left = others().map(|c| c.bounds.x).min().unwrap_or_default();
            let foot = others().map(|c| end(&c.bounds).1).max();
            size(left, foot.map_or(0, |foot| foot + APART))
        };
        let place = Intent::Place {
            card: session.card,
            bounds: beside.unwrap_or_else(below),
            by: PlacedBy::System,
        };
        self.apply(session.scope, snapshot.revision, place)
            .map(|_| ())
    }
    fn forget_oldest_visit(&mut self, scope: Scope) {
        let old = self.records.sessions.iter().find_map(|(&id, r)| {
            let gone = match self.read(r.session.scope, Query::Task(id)) {
                Ok(View::Task(t)) => t.state.closed(),
                _ => true,
            };
            (gone && r.session.scope.profile == scope.profile && r.visiting()).then_some(id)
        });
        if let Some(id) = old {
            self.records.sessions.remove(&id);
        }
    }
    /// Whether this program put the card there itself.
    pub(super) fn made_by(&self, scope: Scope, card: &Card, caller: &Caller) -> bool {
        // Following a link from a program's page does not give it the person's new card.
        let parent = match (card.kind.clone(), card.origin) {
            (CardKind::AgentSession(_), _) => card.id,
            (_, Origin::Agent(id)) => id,
            _ => return false,
        };
        self.records.sessions.values().any(|r| {
            r.session.card == parent
                && r.session.scope.space == scope.space
                && r.session.scope.profile == scope.profile
                && match caller.session.as_deref() {
                    Some(run) => ResourceId::parse(run) == Some(r.session.run),
                    None => r.client.is_some_and(|id| id.to_string() == caller.client),
                }
        })
    }
    /// What it opens and leaves lies in rows at the right of its words, or
    /// past what it did, where the person started it here.
    pub(super) fn lay_out(
        &mut self,
        visit: &outside::Session,
        card: CardId,
    ) -> Result<Card, Error> {
        const GAP: i32 = 40;
        const PAGE: (u16, u16) = (480, 360);
        /// Two rows of two are read from nearer than one of four.
        const ROW: i32 = 2;
        let scope = visit.scope;
        let guest = self
            .records
            .sessions
            .get(&visit.run)
            .is_some_and(outside::SessionRecord::visiting);
        let snapshot = self.snapshot(scope)?;
        let canvas = snapshot.canvas.as_ref().ok_or(Error::Missing)?;
        let of = |id| {
            canvas
                .cards
                .iter()
                .find(|c| c.id == id)
                .ok_or(Error::Missing)
        };
        let (session, item) = (of(visit.card)?, of(card)?);
        let from = session.bounds.x
            + match guest {
                true => WORDS,
                false => i32::from(WORK.0) + APART,
            };
        let (width, height) = match item.kind {
            CardKind::Page(_) => PAGE,
            _ => (item.bounds.width, item.bounds.height),
        };
        let spot = |n: i32| Bounds {
            x: from + (n % ROW) * (i32::from(PAGE.0) + GAP),
            y: session.bounds.y + (n / ROW) * (i32::from(PAGE.1) + GAP),
            width,
            height,
        };
        let taken = |at: &Bounds| {
            let mut others = canvas.cards.iter();
            others.any(|c| {
                // Searches are told in its words and drawn nowhere else.
                ![card, visit.card].contains(&c.id)
                    && !matches!(c.kind, CardKind::Search(_))
                    && overlap(at, &c.bounds)
            })
        };
        let bounds = match item.kind {
            CardKind::Search(_) => session.bounds,
            _ => (0..64)
                .map(spot)
                .find(|at| !taken(at))
                .unwrap_or_else(|| spot(64)),
        };
        let place = Intent::Place {
            card,
            bounds,
            by: PlacedBy::System,
        };
        self.apply(scope, snapshot.revision, place)?;
        self.card(scope, card)
    }
}

/// How large a piece of work is on the canvas, and where in it its words end.
const WORK: (u16, u16) = (800, 460);
pub(super) const WORDS: i32 = 408;
const APART: i32 = 96;

pub(super) fn overlap(a: &Bounds, b: &Bounds) -> bool {
    a.x < b.x + i32::from(b.width)
        && b.x < a.x + i32::from(a.width)
        && a.y < b.y + i32::from(b.height)
        && b.y < a.y + i32::from(a.height)
}

fn provider(label: &str) -> zephium_agents::Provider {
    zephium_agents::Provider::Acp {
        preset_or_custom: format!("visit:{label}"),
    }
}
impl outside::SessionRecord {
    fn visiting(&self) -> bool {
        self.guest().is_some()
    }
    /// The name of a program that came in by itself.
    pub(crate) fn guest(&self) -> Option<&str> {
        match &self.provider {
            zephium_agents::Provider::Acp { preset_or_custom } => {
                preset_or_custom.strip_prefix("visit:")
            }
            _ => None,
        }
    }
}
