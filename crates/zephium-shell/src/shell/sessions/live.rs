//! What ties the work drawn here to the agents that do it.

use std::sync::Arc;

use gpui::{Task, Window};
use zephium_host::cards::outside::protocol::{
    self as agent, Answer, NativeId, SessionEvent, State,
};
use zephium_host::cards::outside::{
    Action, Attachment, Launch, Message, Outside, Permission, Review, Selected, TurnChanges, Way,
};

use protocol::changes::repository::Undo;

use super::model::Work;
use super::*;

pub(super) type Key = zephium_host::cards::outside::Session;

/// One agent of this workspace, for as long as it is shown.
pub(in crate::shell) struct Live {
    pub key: Key,
    pub place: agent::Place,
    pub provider: agent::Provider,
    pub native: Option<NativeId>,
    /// How much it may do, as it is kept.
    way: Option<Way>,
    /// The model it said it began with.
    pub(super) model: Option<String>,
    /// Where it works, which may be a copy of the folder it works for.
    pub folder: Option<std::path::PathBuf>,
    pub home: Option<std::path::PathBuf>,
    /// It still runs, or can be woken where it is.
    pub here: bool,
    /// What the person has not answered yet, one after the other.
    permissions: std::collections::VecDeque<Permission>,
    /// Where it serves something.
    pub serves: Vec<std::net::SocketAddr>,
    pub served: Option<CardId>,
    _follow: Option<Task<()>>,
    answering: Option<Task<()>>,
    /// Puts back what its last turn changed.
    /// The way back from the last turn that changed something, and which.
    undo: Option<(Undo, protocol::TurnId)>,
    /// What was taken back, until it is told so.
    undone: Vec<String>,
    looking: Option<Task<()>>,
    /// What it was given here, for as long as it is known.
    pub(super) given: Vec<Given>,
    /// The last that was said to it, and with what.
    pub(super) asked: Option<(String, Vec<Given>)>,
    /// The page it made, and the task that shows it anew.
    pub(super) made: super::made::Made,
}

/// Said once, as that it asks is kept from then on.
const ASKS_NOW: &str = "It asks first from now on. How much it was allowed before is not known.";

impl Live {
    /// How it asks when it goes on, and whether that is only because nobody
    /// knows what it was told and it would not have asked by itself.
    pub(super) fn comes_back(&self) -> (Option<agent::ModeId>, bool) {
        let by_itself = self.place == agent::Place::OwnCopy && agent::reads_little(&self.provider);
        (
            Way::asks(self.way.as_ref()),
            self.way.is_none() && by_itself,
        )
    }
}

/// So many things are taken in at once before they are drawn.
const TOGETHER: usize = 512;

impl Shell {
    /// The agents of this workspace as the store has them now.
    pub(in crate::shell) fn read_sessions(&mut self, cx: &mut Context<Self>) {
        let Some(outside) = self.connected.outside.clone() else {
            return;
        };
        let scope = self.store.scope().0;
        self.working.reading = Some(cx.spawn(async move |this, cx| {
            let Ok(rows) = outside.conversations(scope).await else {
                return;
            };
            let visits = outside.visits(scope).await.unwrap_or_default();
            let _ = this.update(cx, |s, cx| {
                if s.store.scope().0 == scope {
                    s.take_visits(visits, cx);
                    s.take_sessions(outside, rows, cx);
                }
            });
        }));
    }

    fn take_sessions(
        &mut self,
        outside: Outside,
        rows: Vec<(
            Key,
            agent::Provider,
            zephium_host::cards::outside::Conversation,
        )>,
        cx: &mut Context<Self>,
    ) {
        self.working.remember(&rows);
        let rows: Vec<_> = rows.into_iter().filter(|(.., c)| !c.archived).collect();
        let gone: Vec<CardId> = self
            .working
            .live
            .keys()
            .filter(|card| !rows.iter().any(|(key, ..)| key.card == **card))
            // Its place is about to be taken by what goes on from it.
            .filter(|card| {
                self.working
                    .come
                    .as_ref()
                    .is_none_or(|c| c.before != **card)
            })
            .copied()
            .collect();
        for card in gone {
            self.drop_session(card, cx);
        }
        let mut fresh = vec![];
        for (key, provider, told) in rows {
            let title = told.title.clone();
            let actual = match told.place {
                agent::Place::Folder => told.folder.clone(),
                agent::Place::OwnCopy => told.copy.as_ref().map(|copy| copy.folder.clone()),
            };
            if let Some(live) = self.working.live.get_mut(&key.card) {
                live.folder = actual.clone();
                live.way = told.way;
                self.session_layer.update(cx, |l, cx| {
                    l.change(
                        key.card,
                        |w| {
                            w.title = title.into();
                            w.root = actual;
                        },
                        cx,
                    );
                });
                continue;
            }
            let folder = told.folder.as_deref().and_then(|f| f.file_name());
            let folder = folder.map(|f| f.to_string_lossy().into_owned());
            let mut work = Work::new(key.card, &provider, &title, folder.as_deref().unwrap_or(""));
            work.root = actual.clone();
            self.working.will_be(&mut work, &provider);
            if let Some(asks) = Way::asks(told.way.as_ref()) {
                work.mode = super::model::mode_name(&work.can, &asks.0);
            }
            work.queued = told.unsent.iter().cloned().map(Into::into).collect();
            work.state = State::Ready { awake: false };
            work.seen = true;
            work.undone = told.back.iter().map(|b| b.turn.clone()).collect();
            work.facts.points = told.points.clone();
            work.first = told.first;
            if told.place == agent::Place::OwnCopy {
                work.copy = super::model::Copy::Apart;
            }
            let untold = told.back.into_iter().flat_map(|b| b.untold).collect();
            if let Some(folder) = actual.clone() {
                self.what_it_brings(key.card, folder, provider.clone(), cx);
            }
            let before = self.working.before.remove(&key.card).unwrap_or_default();
            work.older = before.said;
            work.page = before.page.filter(|p| self.card(*p).is_some());
            self.session_layer.update(cx, |l, cx| l.add(work, cx));
            fresh.push(key.card);
            let follow = self.follow_session(outside.clone(), key, cx);
            self.working.live.insert(
                key.card,
                Live {
                    key,
                    provider,
                    native: told.native,
                    way: told.way,
                    model: None,
                    place: told.place,
                    folder: actual,
                    home: told.folder,
                    here: true,
                    permissions: Default::default(),
                    serves: vec![],
                    served: None,
                    _follow: Some(follow),
                    answering: None,
                    undo: None,
                    undone: untold,
                    looking: None,
                    given: vec![],
                    asked: None,
                    made: before.made,
                },
            );
        }
        for card in fresh {
            self.look_apart(card, cx);
            self.look_made(card, true, cx);
        }
        self.follow_copies(cx);
        self.place_sessions(cx);
        self.tell_sessions(cx);
        if let Some(run) = self.working.shows
            && let Some(card) = self.working.card_of(run)
        {
            self.working.shows = None;
            self.keep_draft(cx);
            self.working.chosen = Some(card);
            self.session_layer
                .update(cx, |l, cx| l.choose(Some(card), cx));
            self.show_session(card, cx);
        }
        if let Some(come) = self.working.come.take() {
            self.session_came(come, cx);
        }
        cx.notify();
    }

    /// Looks whether its folder brings something that was left out.
    fn what_it_brings(
        &self,
        card: CardId,
        folder: std::path::PathBuf,
        provider: agent::Provider,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| {
            let look = async move { agent::brings(&folder, &provider) };
            if cx.background_executor().spawn(look).await {
                let _ = this.update(cx, |s, cx| {
                    s.session_layer
                        .update(cx, |l, cx| l.change(card, |w| w.brings = true, cx));
                });
            }
        })
        .detach();
    }

    /// A new one takes the place that was kept for it.
    fn session_came(&mut self, come: Come, cx: &mut Context<Self>) {
        let card = come.card;
        if !self.run_cards().contains_key(&card) {
            // The store has not told of its card yet.
            self.working.come = Some(come);
            return;
        }
        self.session_layer.update(cx, |l, cx| {
            let before = l.work(come.before);
            let said = before.and_then(|w| w.sending.clone());
            let unread = before.map(|w| w.unread.clone()).unwrap_or_default();
            l.change(
                card,
                |w| {
                    if w.items.len() <= w.older.len() {
                        w.sending = said;
                    }
                    w.unread = unread;
                },
                cx,
            );
            l.goes_on_as(come.before, card);
            if come.before != card {
                l.remove(come.before, cx);
            }
        });
        self.working.live.remove(&come.before);
        if let Some(live) = self.working.live.get_mut(&card) {
            let said = Some(come.words).filter(|words| !words.is_empty());
            live.asked = said.map(|words| (words, come.given.clone()));
            live.given = come.given;
        }
        self.place_sessions(cx);
        if come.follows {
            self.keep_draft(cx);
            self.working.chosen = Some(card);
            self.session_layer
                .update(cx, |l, cx| l.choose(Some(card), cx));
        }
    }

    /// Goes to a piece of work, as near as it takes to read it.
    pub(in crate::shell) fn show_session(&mut self, card: CardId, cx: &mut Context<Self>) {
        if let Some(at) = self.session_layer.read(cx).bounds(card) {
            self.read_at(at, cx);
        }
    }

    /// Goes to where all of this reads well.
    pub(super) fn read_at(&mut self, at: Rect, cx: &mut Context<Self>) {
        let area = self.area();
        let zoom = (area.free.size.x / (at.size.x + 64.))
            .min(area.free.size.y / (at.size.y + 48.))
            .clamp(0.7, 1.);
        let off = area.free.center() - area.view.center();
        let center = Point::new(at.center().x - off.x / zoom, at.center().y - off.y / zoom);
        self.canvas.update(cx, |c, cx| {
            c.glide(zephium_canvas::model::Camera::new(center, zoom), cx)
        });
    }

    pub(super) fn drop_session(&mut self, card: CardId, cx: &mut Context<Self>) {
        self.working.live.remove(&card);
        if self.working.chosen == Some(card) {
            self.working.chosen = None;
        }
        self.session_layer.update(cx, |l, cx| l.remove(card, cx));
    }

    /// Forgets every agent of the workspace that is left.
    pub(in crate::shell) fn leave_sessions(&mut self, cx: &mut Context<Self>) {
        self.working.live.clear();
        self.working.visits.clear();
        self.working.told_parts.clear();
        self.working.chosen = None;
        self.working.reading = None;
        self.session_layer.update(cx, |l, cx| l.clear(cx));
    }

    /// Lays each piece of work where it stands in its row.
    pub(in crate::shell) fn place_sessions(&mut self, cx: &mut Context<Self>) {
        self.settle_rows(cx);
        self.settle_dock(self.store.state.canvas.cards.is_empty(), cx);
        self.tell_beside(cx);
        self.tell_parts(cx);
    }

    /// Everything it tells, from what is known now until it is gone. Where
    /// too much came at once it begins anew with what is known then.
    fn follow_session(&self, outside: Outside, key: Key, cx: &mut Context<Self>) -> Task<()> {
        use tokio::sync::broadcast::error::{RecvError, TryRecvError};
        cx.spawn(async move |this, cx| loop {
            let Ok(mut feed) = outside.feed(key).await else {
                // Nothing runs any more. What it did is still there.
                let items = outside.transcript(key, None).await.unwrap_or_default();
                let _ = this.update(cx, |s, cx| {
                    if let Some(live) = s.working.live.get_mut(&key.card) {
                        live.here = false;
                    }
                    s.session_layer.update(cx, |l, cx| {
                        l.change(key.card, |w| w.rest(items), cx);
                    });
                    cx.notify();
                });
                return;
            };
            let told = this.update(cx, |s, cx| {
                if let Some(start) = &feed.start {
                    s.session_named(key.card, start);
                }
                s.session_layer
                    .update(cx, |l, cx| l.change(key.card, |w| w.feed(&feed), cx));
                cx.notify();
            });
            if told.is_err() {
                return;
            }
            // It is kept, for this tells the agent that somebody looks.
            let events = &mut feed.events;
            loop {
                let first = match events.recv().await {
                    Ok(event) => event,
                    Err(RecvError::Lagged(_)) => break,
                    Err(RecvError::Closed) => break,
                };
                let mut many = vec![first];
                let mut behind = false;
                while many.len() < TOGETHER {
                    match events.try_recv() {
                        Ok(event) => many.push(event),
                        Err(TryRecvError::Lagged(_)) => {
                            behind = true;
                            break;
                        }
                        Err(_) => break,
                    }
                }
                if this
                    .update(cx, |s, cx| s.session_told(key, &many, cx))
                    .is_err()
                {
                    return;
                }
                if behind {
                    break;
                }
            }
        })
    }

    /// What the program calls it, by which it can go on later.
    fn session_named(&mut self, card: CardId, event: &SessionEvent) {
        if let SessionEvent::Started {
            native,
            model,
            capabilities,
            ..
        } = event
        {
            if let Some(live) = self.working.live.get_mut(&card) {
                live.native = Some(native.clone());
            }
            self.working.learn(card, model.as_ref(), Some(capabilities));
        }
    }

    fn session_told(&mut self, key: Key, events: &[Arc<SessionEvent>], cx: &mut Context<Self>) {
        let card = key.card;
        for event in events {
            self.session_named(card, event);
        }
        let begun = |e: &Arc<SessionEvent>| matches!(**e, SessionEvent::Started { .. });
        if events.iter().any(begun) {
            self.keep_coders(cx);
        }
        // Words alone change nothing around the canvas.
        let quiet = events
            .iter()
            .all(|e| matches!(**e, SessionEvent::Delta { .. }));
        let look = events.iter().any(|e| match &**e {
            SessionEvent::Item(item) => {
                item.status == agent::ItemStatus::Running
                    && matches!(item.body, agent::ItemBody::Command { .. })
            }
            SessionEvent::TurnEnded { .. } => true,
            _ => false,
        });
        self.session_layer.update(cx, |l, cx| {
            l.change(card, |w| events.iter().for_each(|e| w.take(e)), cx);
        });
        if !quiet {
            self.ask_next(card, cx);
        }
        if look {
            self.look_for_pages(card, cx);
        }
        // What it wrote can be seen as soon as it is there.
        let (mut files, mut ran, mut ends) = (false, false, false);
        for event in events {
            match &**event {
                SessionEvent::Item(item) if item.status != agent::ItemStatus::Running => {
                    let done = item.status == agent::ItemStatus::Done;
                    files |= done && matches!(item.body, agent::ItemBody::FileChange { .. });
                    // One that failed may have written before it did.
                    ran |= matches!(item.body, agent::ItemBody::Command { .. });
                }
                SessionEvent::TurnEnded { outcome, .. } => {
                    (ran, ends) = (true, true);
                    if *outcome == agent::TurnOutcome::Completed
                        && let Some(live) = self.working.live.get(&card)
                    {
                        self.working.signed.retain(|who| *who != live.provider);
                    }
                }
                _ => {}
            }
        }
        let waits = self.working.live.get(&card).is_some_and(|l| l.made.waits);
        if files || ends && waits {
            self.look_made(card, false, cx);
        } else if ran {
            self.look_written(card, cx);
        }
        if !quiet && self.tell_sessions(cx) {
            cx.notify();
        }
    }

    /// Keeps a request with the work it belongs to. Gives it back where it
    /// belongs to nothing shown here.
    pub(in crate::shell) fn keep_request(
        &mut self,
        permission: Permission,
        cx: &mut Context<Self>,
    ) -> Option<Permission> {
        let live = self
            .working
            .live
            .values_mut()
            .find(|l| l.key.run == permission.run);
        let (Some(live), true) = (live, permission.request().is_some()) else {
            return Some(permission);
        };
        let card = live.key.card;
        live.permissions.push_back(permission);
        self.ask_next(card, cx);
        cx.notify();
        None
    }

    /// Shows the next thing it asks, once the one before is settled.
    fn ask_next(&mut self, card: CardId, cx: &mut Context<Self>) {
        let Some(live) = self.working.live.get_mut(&card) else {
            return;
        };
        let work = self.session_layer.read(cx).work(card);
        let now = work.and_then(Work::request).map(|r| r.id.clone());
        let answered = work.is_some_and(|w| w.answered);
        let same = |p: &Permission| p.request().is_some_and(|r| Some(&r.id) == now.as_ref());
        live.permissions
            .retain(|p| p.pending() || answered && same(p));
        if live.permissions.iter().any(same) {
            return;
        }
        let next = live.permissions.front().and_then(|p| p.request()).cloned();
        let folder = live.folder.clone();
        if next.is_none() && now.is_none() {
            return;
        }
        self.session_layer.update(cx, |l, cx| {
            l.change(
                card,
                |w| match next {
                    Some(request) => w.asks(request, folder.as_deref()),
                    None => w.asking = None,
                },
                cx,
            );
        });
        let work = self.session_layer.read(cx).work(card);
        if let Some(yes) = work.and_then(Work::before) {
            self.respond(card, yes, cx);
        }
    }

    /// One of its own choices was pressed.
    /// What a coding agent waits for, where a person can answer it from
    /// anywhere.
    pub(in crate::shell) fn asks_plainly(
        &self,
        run: zephium_core::product::ResourceId,
    ) -> Option<(CardId, super::asks::Plainly)> {
        let card = self.working.card_of(run)?;
        let told = self.working.rows.get(&card)?;
        Some((card, told.plainly.clone()?))
    }

    pub(in crate::shell) fn answer_session(
        &mut self,
        card: CardId,
        n: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.answer_visit(card, super::asks::Pick::Choice(n), cx) {
            return;
        }
        let layer = self.session_layer.clone();
        let answer = layer.update(cx, |l, cx| {
            let mut answer = None;
            l.change(card, |w| answer = w.pick(n), cx);
            answer
        });
        if let Some(answer) = answer {
            self.respond(card, answer, cx);
            // Back to where they came from only to answer.
            if self.session_layer.read(cx).brief(card) && self.typed_words(cx).is_empty() {
                self.close_whole(window, cx);
            }
        }
    }

    /// Words of the person's own as the answer to what it asks.
    pub(super) fn answer_in_words(
        &mut self,
        card: CardId,
        words: String,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.working.visits.contains_key(&card) {
            return self.answer_visit(card, super::asks::Pick::Words(words), cx);
        }
        let layer = self.session_layer.clone();
        let answer = layer.update(cx, |l, cx| {
            let mut answer = None;
            let mut took = false;
            l.change(
                card,
                |w| {
                    took = w.asks_words();
                    let asking = w.asking.as_mut().filter(|_| took);
                    answer = asking.and_then(|a| a.picked(super::asks::Pick::Words(words)));
                },
                cx,
            );
            took.then_some(answer)
        });
        let took = answer.is_some();
        if let Some(Some(answer)) = answer {
            self.respond(card, answer, cx);
        }
        took
    }

    fn respond(&mut self, card: CardId, answer: Answer, cx: &mut Context<Self>) {
        let Some(live) = self.working.live.get_mut(&card) else {
            return;
        };
        let work = self.session_layer.read(cx).work(card);
        let request = work.and_then(Work::request);
        let refused = request.and_then(|r| {
            let Answer::Option(chosen) = &answer else {
                return None;
            };
            let option = r.options.iter().find(|o| o.native == *chosen)?;
            let no = matches!(
                option.kind,
                agent::OptionKind::Deny
                    | agent::OptionKind::DenyAndStop
                    | agent::OptionKind::Cancel
            );
            r.item.clone().filter(|_| no)
        });
        let asked = request.map(|r| r.id.clone());
        let same = |p: &&mut Permission| p.request().map(|r| &r.id) == asked.as_ref();
        let waits = live.permissions.iter_mut().find(same);
        let Some(receipt) = waits.and_then(|p| p.respond(answer)) else {
            self.ask_next(card, cx);
            self.notice("It no longer waits for this answer.", cx);
            return;
        };
        let done = |w: &mut Work| {
            w.answered = true;
            w.refused.extend(refused);
        };
        self.session_layer
            .update(cx, |l, cx| l.change(card, done, cx));
        live_answering(self, card, receipt, cx);
    }

    /// Stops what it is at. What it did stays.
    pub(in crate::shell) fn halt_session(&mut self, card: CardId, cx: &mut Context<Self>) {
        if self.stop_visit(card) {
            return;
        }
        self.session_act(card, Action::Pause, "It could not be stopped just now.", cx);
    }

    pub(in crate::shell) fn configure_session(
        &mut self,
        card: CardId,
        change: agent::ConfigChange,
        cx: &mut Context<Self>,
    ) {
        let (Some(outside), Some(live)) =
            (self.connected.outside.clone(), self.working.live.get(&card))
        else {
            return;
        };
        let (key, provider) = (live.key, live.provider.clone());
        let work = self.session_layer.read(cx).work(card);
        // One that does not run is told it when it goes on.
        let rests = !live.here || work.is_some_and(|w| matches!(w.state, State::Failed(_)));
        // The field says how it works, so it says it only once that is so.
        cx.spawn(async move |this, cx| {
            let done = outside.act(key, Action::Configure(change.clone())).await;
            let _ = this.update(cx, |s, cx| {
                if done.is_err() && !rests {
                    return s.notice("This can be changed once it has its answer.", cx);
                }
                s.working.keep_set(&provider, &change);
                s.keep_coders(cx);
                if let agent::ConfigChange::Mode(mode) = &change
                    && let Some(live) = s.working.live.get_mut(&card)
                {
                    live.way = Some(Way::Said(mode.clone()));
                }
                s.session_layer.update(cx, |l, cx| {
                    l.change(card, |w| w.configured(&change), cx);
                });
                cx.notify();
            });
        })
        .detach();
    }

    fn session_act(
        &mut self,
        card: CardId,
        action: Action,
        otherwise: &'static str,
        cx: &mut Context<Self>,
    ) {
        let (Some(outside), Some(live)) =
            (self.connected.outside.clone(), self.working.live.get(&card))
        else {
            return;
        };
        let key = live.key;
        cx.spawn(async move |this, cx| {
            if outside.act(key, action).await.is_err() {
                let _ = this.update(cx, |s, cx| s.notice(otherwise, cx));
            }
        })
        .detach();
    }

    /// Tells it something, now or once it is done with what it is at.
    pub(super) fn tell_session(
        &mut self,
        card: CardId,
        words: String,
        given: Vec<Given>,
        queue: bool,
        cx: &mut Context<Self>,
    ) {
        let anew = self.session_layer.update(cx, |l, _| {
            let anew = l.anew.filter(|(of, _)| *of == card);
            l.anew = None;
            anew
        });
        if let Some(anew) = anew {
            self.go_on_anew(anew, words, given, cx);
            return;
        }
        if self.tell_visitor(card, &words) {
            return;
        }
        let (Some(outside), Some(live)) =
            (self.connected.outside.clone(), self.working.live.get(&card))
        else {
            return;
        };
        if !live.here {
            self.go_on(card, words, given, cx);
            return;
        }
        let key = live.key;
        let folder = live
            .folder
            .clone()
            .filter(|_| live.place == agent::Place::Folder);
        let undone = live.undone.clone();
        let idle = self
            .session_layer
            .read(cx)
            .work(card)
            .is_some_and(|w| !w.works() && w.queued.is_empty());
        let (mut selected, files) = self.goes_along(&given);
        let pages = super::given::pages(&given);
        let scope = self.store.scope().0;
        let kept = SharedString::from(words.clone());
        let asked = (words.clone(), given.clone());
        if queue {
            let kept = kept.clone();
            self.session_layer
                .update(cx, |l, cx| l.change(card, |w| w.queued.push(kept), cx));
        }
        if idle {
            let shown = kept.clone();
            self.session_layer
                .update(cx, |l, cx| l.change(card, |w| w.sending = Some(shown), cx));
        }
        cx.spawn(async move |this, cx| {
            // How everything was before, so that the turn can be taken back.
            let review = match folder.filter(|_| idle) {
                Some(folder) => Review::repository(Some(key), folder).await.ok(),
                None => None,
            };
            let (review, changes) = review.unzip();
            let unread = Self::read_along(&outside, scope, &mut selected, &pages).await;
            let _ = this.update(cx, |s, _| s.as_they_lie(&mut selected));
            let sent = outside
                .message(
                    key,
                    Message {
                        words,
                        selected,
                        attachments: files,
                        queue,
                        review,
                        undone: undone.clone(),
                        ..Default::default()
                    },
                )
                .await;
            if sent.is_ok() {
                let had = given.clone();
                let _ = this.update(cx, |s, cx| {
                    if let Some(live) = s.working.live.get_mut(&card) {
                        live.undone.retain(|f| !undone.contains(f));
                        live.given.extend(had);
                        live.asked = Some(asked);
                    }
                    let told = |w: &mut Work| {
                        w.unread.retain(|u| !pages.contains_key(&u.page));
                        w.unread.extend(unread);
                    };
                    s.session_layer.update(cx, |l, cx| l.change(card, told, cx));
                    s.tell_beside(cx);
                });
            }
            let _ = this.update(cx, |s, cx| match sent {
                Ok(agent::SendDisposition::Started) if changes.is_some() => {
                    s.watch_turn(card, changes, cx);
                }
                Ok(agent::SendDisposition::Queued) if !queue => {
                    s.session_layer.update(cx, |l, cx| {
                        l.change(
                            card,
                            |w| {
                                w.sending = None;
                                w.queued.push(kept);
                            },
                            cx,
                        );
                    });
                }
                Ok(disposition) => {
                    // It had just finished, so this is what it is at now.
                    if queue && disposition != agent::SendDisposition::Queued {
                        s.session_layer.update(cx, |l, cx| {
                            l.change(card, |w| w.queued.retain(|q| *q != kept), cx)
                        });
                    }
                }
                Err(_) => s.unsaid(
                    card,
                    kept,
                    given,
                    queue,
                    "This did not reach it. Your words are still here.",
                    cx,
                ),
            });
        })
        .detach();
    }

    /// Keeps what a turn changed once it is over.
    fn watch_turn<E: 'static>(
        &mut self,
        card: CardId,
        changes: Option<tokio::sync::oneshot::Receiver<Result<TurnChanges, E>>>,
        cx: &mut Context<Self>,
    ) {
        let Some(changes) = changes else { return };
        cx.spawn(async move |this, cx| {
            // A turn that changed nothing leaves the way back from the one
            // before. Where it is not known what it changed there is none.
            let undo = match changes.await {
                Ok(Ok(turn)) => match turn.repository {
                    Some(Ok(undo)) if undo.edits().is_empty() => None,
                    Some(Ok(undo)) => Some(Some((undo, turn.turn))),
                    _ => Some(None),
                },
                _ => Some(None),
            };
            let _ = this.update(cx, |s, cx| {
                let Some(live) = s.working.live.get_mut(&card) else {
                    return;
                };
                if let Some(undo) = undo {
                    live.undo = undo;
                }
                let some = live.undo.is_some();
                s.session_layer
                    .update(cx, |l, cx| l.change(card, |w| w.undoes = some, cx));
            });
        })
        .detach();
        self.session_layer
            .update(cx, |l, cx| l.change(card, |w| w.undoes = false, cx));
    }

    pub(super) fn undo_turn(&mut self, card: CardId, cx: &mut Context<Self>) {
        let live = self.working.live.get_mut(&card);
        let Some((undo, turn)) = live.and_then(|l| l.undo.take()) else {
            return;
        };
        self.session_layer
            .update(cx, |l, cx| l.change(card, |w| w.undoes = false, cx));
        cx.spawn(async move |this, cx| {
            let done = tokio::task::spawn_blocking(move || {
                let names = undo.edits().iter().map(|e| e.path().display().to_string());
                let names: Vec<_> = names.collect();
                undo.restore().map(|()| names).map_err(|e| e.reason())
            })
            .await;
            let _ = this.update(cx, |s, cx| {
                if let Ok(Ok(names)) = &done {
                    if let Some(live) = s.working.live.get_mut(&card) {
                        live.undone.extend(names.iter().cloned());
                        let key = live.key;
                        s.keep_back(key, turn.clone(), names.clone(), cx);
                    }
                    s.session_layer
                        .update(cx, |l, cx| l.change(card, |w| w.undone.extend([turn]), cx));
                }
                match done {
                    Ok(Ok(names)) if names.len() == 1 => {
                        s.confirmed("One file is as it was before.", cx)
                    }
                    Ok(Ok(_)) => s.confirmed("The files are as they were before.", cx),
                    Ok(Err(why)) => s.notice(why, cx),
                    Err(_) => s.notice("This could not be taken back.", cx),
                }
            });
        })
        .detach();
    }

    /// Said in the talk after the app was closed as well.
    fn keep_back(
        &self,
        key: Key,
        turn: protocol::TurnId,
        files: Vec<String>,
        cx: &mut Context<Self>,
    ) {
        let Some(outside) = self.connected.outside.clone() else {
            return;
        };
        cx.spawn(async move |this, cx| {
            if outside.took_back(key, turn, files).await.is_err() {
                let words = "Taken back, but this will not be said once Zephium was closed.";
                let _ = this.update(cx, |s, cx| s.notice(words, cx));
            }
        })
        .detach();
    }

    /// Something did not arrive: the words go back where they were typed.
    fn unsaid(
        &mut self,
        card: CardId,
        words: SharedString,
        given: Vec<Given>,
        queued: bool,
        why: &'static str,
        cx: &mut Context<Self>,
    ) {
        if queued {
            self.session_layer.update(cx, |l, cx| {
                l.change(card, |w| w.queued.retain(|q| *q != words), cx)
            });
        }
        self.session_layer
            .update(cx, |l, cx| l.change(card, |w| w.sending = None, cx));
        self.working.drafts.insert(card, (words.to_string(), given));
        self.working.returned = Some(card);
        self.notice(why, cx);
    }

    /// Goes on where an agent stopped that no longer runs.
    pub(super) fn go_on(
        &mut self,
        card: CardId,
        words: String,
        given: Vec<Given>,
        cx: &mut Context<Self>,
    ) {
        let Some(live) = self.working.live.get(&card) else {
            return;
        };
        // A copy with nothing changed in it went when the agent did.
        let copy = live.folder.clone().filter(|f| f.is_dir());
        let folder = copy.or_else(|| live.home.clone());
        let (Some(native), Some(folder)) = (live.native.clone(), folder) else {
            self.unsaid(
                card,
                words.into(),
                given,
                false,
                "It cannot go on from here. Start a new one instead.",
                cx,
            );
            return;
        };
        let before = self
            .session_layer
            .read(cx)
            .work(card)
            .map(|w| w.items.clone());
        let (asks, unknown) = live.comes_back();
        self.launch_session(
            Starting {
                place: Some(live.place),
                provider: live.provider.clone(),
                folder,
                launch: agent::Launch::Continue(native),
                model: None,
                effort: None,
                mode: asks.clone(),
                begins: asks,
                words,
                given,
                instead: Some((live.key, before.unwrap_or_default())),
                over: None,
            },
            cx,
        );
        if unknown {
            self.notice(ASKS_NOW, cx);
        }
    }

    /// Puts what began this turn into the line, to say it differently.
    pub(super) fn say_anew(
        &mut self,
        card: CardId,
        turn: agent::TurnId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let found = self.session_layer.read(cx).work(card).and_then(|w| {
            let at = w.items.iter().position(|i| i.turn == turn)?;
            let words = w.items[at..].iter().find_map(|i| match &i.body {
                agent::ItemBody::User { text, .. } => Some(text.trim().to_owned()),
                _ => None,
            })?;
            Some((at, words))
        });
        let Some((at, words)) = found else {
            return;
        };
        self.choose_session(Some(card), window, cx);
        self.working.drafts.insert(card, (words, vec![]));
        self.open_words(window, cx);
        self.session_layer.update(cx, |l, cx| {
            l.anew = Some((card, at));
            cx.notify();
        });
        cx.notify();
    }

    pub(super) fn leave_anew(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let left = self.session_layer.update(cx, |l, cx| {
            cx.notify();
            l.anew.take()
        });
        if left.is_some() {
            self.set_field(String::new(), window, cx);
        }
        cx.notify();
    }

    /// Goes on from before what was said there, in a new talk that takes the
    /// place of this one. This one is put away and can be brought back.
    pub(super) fn go_on_anew(
        &mut self,
        (card, at): (CardId, usize),
        words: String,
        given: Vec<Given>,
        cx: &mut Context<Self>,
    ) {
        let (Some(outside), Some(live)) =
            (self.connected.outside.clone(), self.working.live.get(&card))
        else {
            return;
        };
        let (key, place, provider) = (live.key, live.place, live.provider.clone());
        let (home, copy) = (live.home.clone(), live.folder.clone());
        let (asks, unknown) = live.comes_back();
        let layer = self.session_layer.read(cx);
        let Some(work) = layer.work(card).filter(|w| at < w.items.len()) else {
            return;
        };
        let turn = work.items[at].turn.clone();
        let before = work.items[..at].to_vec();
        let shown = SharedString::from(words.clone());
        self.session_layer.update(cx, |l, cx| {
            l.change(card, |w| w.sending = Some(shown.clone()), cx)
        });
        cx.spawn(async move |this, cx| {
            let launch = outside.branch(key, Some(turn)).await;
            // Two would work over each other.
            let _ = outside.act(key, Action::Finish).await;
            let _ = this.update(cx, |s, cx| {
                if let Some(live) = s.working.live.get_mut(&card) {
                    live.here = false;
                    live._follow = None;
                }
                let begins = matches!(launch, Ok(agent::Launch::New { .. }));
                let folder = match begins {
                    true => home,
                    false => copy.or(home),
                };
                let (Ok(launch), Some(folder)) = (launch, folder) else {
                    let why = "It cannot go back that far any more.";
                    s.unsaid(card, shown, given, false, why, cx);
                    return;
                };
                s.launch_session(
                    Starting {
                        place: Some(place),
                        provider,
                        folder,
                        launch,
                        model: None,
                        effort: None,
                        mode: asks.clone(),
                        begins: asks,
                        words,
                        given,
                        instead: Some((key, before)),
                        over: None,
                    },
                    cx,
                );
                if unknown {
                    s.notice(ASKS_NOW, cx);
                }
            });
        })
        .detach();
    }

    /// Reading takes a moment, and a thing may have moved or been named anew
    /// meanwhile. It is still what was given.
    fn as_they_lie(&self, selected: &mut [Selected]) {
        let cards = &self.store.state.canvas.bindings.cards;
        for one in selected {
            let run = self.run_cards().get(&one.card);
            if let Some(changed) = cards.get(&one.card).copied().or(run.map(|c| c.changed)) {
                one.changed = changed;
            }
        }
    }

    /// What one says it did, for another one that looks it over. The two
    /// stand beside each other.
    fn said_by(&self, card: CardId, cx: &gpui::App) -> Option<Selected> {
        let work = self.session_layer.read(cx).work(card)?;
        let said = |i: &agent::Item| {
            matches!(i.body, agent::ItemBody::Agent { .. }) && i.status == agent::ItemStatus::Done
        };
        work.items.iter().any(said).then_some(())?;
        Some(Selected {
            card,
            changed: self.run_cards().get(&card)?.changed,
            quote: None,
            words: None,
        })
    }

    /// The things of the canvas and the files that go along with some words.
    fn goes_along(&mut self, given: &[Given]) -> (Vec<Selected>, Vec<Attachment>) {
        let cards = &self.store.state.canvas.bindings.cards;
        let mut selected = vec![];
        let mut files = vec![];
        for g in given {
            match g {
                Given::Card { card, .. } => {
                    if let Some(changed) = cards.get(card) {
                        selected.push(Selected {
                            card: *card,
                            changed: *changed,
                            quote: None,
                            words: self.working.read.remove(card),
                        });
                    }
                }
                Given::File(path) => files.push(Attachment::File(path.clone())),
                Given::Spot {
                    page, title, words, ..
                } => {
                    if let Some(changed) = cards.get(page) {
                        let page = Selected {
                            card: *page,
                            changed: *changed,
                            quote: None,
                            words: None,
                        };
                        super::point::point_out(&mut selected, page, title, words);
                    }
                }
            }
        }
        (selected, files)
    }

    pub(super) fn launch_session(&mut self, start: Starting, cx: &mut Context<Self>) {
        let Some(outside) = self.connected.outside.clone() else {
            return;
        };
        let rests = match self.room_for_one(cx) {
            Ok(rests) => rests,
            Err(why) => {
                self.unstarted(why, start, cx);
                return;
            }
        };
        let scope = self.store.scope().0;
        let (mut selected, files) = self.goes_along(&start.given);
        let Starting {
            place,
            provider,
            folder,
            launch,
            model,
            effort,
            mode,
            begins,
            words,
            given,
            instead,
            over,
        } = start;
        selected.extend(over.and_then(|card| self.said_by(card, cx)));
        let words = match words.trim().is_empty() {
            true => super::given::CARE.to_owned(),
            false => words,
        };
        self.working.starting = true;
        let set = self.working.set(&provider);
        let (model, effort) = (model.or(set.model), effort.or(set.effort));
        let plain = model.is_none() && matches!(launch, agent::Launch::New { .. });
        // Every maker names asking first in its own way.
        let chosen = mode.clone();
        let mode = mode.unwrap_or_else(|| {
            let asks = match provider {
                agent::Provider::Acp { .. } => "default",
                _ => "ask",
            };
            agent::ModeId(asks.into())
        });
        let begins = begins.as_ref().unwrap_or(&mode);
        let begins = match begins.0.as_str() {
            "default" => "ask",
            named => named,
        };
        let begins = super::model::mode_name(&Default::default(), begins);
        // It is there with the words before the agent itself is.
        let shown = SharedString::from(words.clone());
        let old = instead.as_ref().map(|(key, _)| key.card);
        let (title, by_given) = super::given::title(&words, &given, |card| {
            self.store.address(card).is_some_and(super::given::an_issue)
        });
        let pages = super::given::pages(&given);
        let here = match old {
            Some(old) => old,
            None => {
                let id = zephium_core::product::ResourceId::generate().bytes();
                let here = CardId::from(u128::from_be_bytes(id));
                let name = folder.file_name().map(|f| f.to_string_lossy());
                let mut work = Work::new(here, &provider, &title, name.as_deref().unwrap_or(""));
                work.root = Some(folder.clone());
                work.state = State::Starting(agent::Phase::Launching);
                self.working.will_be(&mut work, &provider);
                work.reads = pages.len();
                let over = over.and_then(|card| self.run_cards().get(&card));
                let row = over.map(|card| card.group).or(self.row_given(&given));
                work.row = row.or_else(|| self.row_in(&folder));
                self.session_layer.update(cx, |l, cx| l.add(work, cx));
                self.place_sessions(cx);
                self.working.chosen = Some(here);
                self.show_beside(here, &given, cx);
                here
            }
        };
        self.session_layer.update(cx, |l, cx| {
            let told = |w: &mut Work| {
                w.sending = Some(shown);
                w.mode = begins;
            };
            l.change(here, told, cx);
        });
        let titled = old.and_then(|old| self.session_layer.read(cx).work(old));
        let titled = titled.map(|w| w.title.to_string());
        let titled = titled.or_else(|| by_given.then_some(title));
        let again = super::New {
            place,
            mode: chosen.clone(),
            ..super::New::begin(provider.clone(), Some(folder.clone()), false)
        };
        cx.notify();
        cx.spawn(async move |this, cx| {
            let kept = words.clone();
            if let Some(key) = rests {
                let _ = outside.act(key, Action::Finish).await;
            }
            let unread = Self::read_along(&outside, scope, &mut selected, &pages).await;
            let _ = this.update(cx, |s, _| s.as_they_lie(&mut selected));
            let _ = this.update(cx, |s, cx| {
                let told = |w: &mut Work| {
                    w.reads = 0;
                    w.unread = unread;
                };
                s.session_layer.update(cx, |l, cx| l.change(here, told, cx));
            });
            let or_there = place.is_none();
            let place = match place {
                Some(place) => place,
                None => zephium_host::cards::outside::place_in(folder.clone()).await,
            };
            if place == agent::Place::OwnCopy {
                let _ = this.update(cx, |s, cx| {
                    s.session_layer.update(cx, |l, cx| {
                        l.change(here, |w| w.copy = super::model::Copy::Making, cx)
                    })
                });
            }
            // How everything was before, so that it can be taken back. Only
            // what begins anew can be told that.
            let review = match launch {
                agent::Launch::New { .. } if place == agent::Place::Folder => {
                    Review::repository(None, folder.clone()).await.ok()
                }
                _ => None,
            };
            let (review, changes) = review.unzip();
            let freely = chosen.as_ref().is_some_and(|m| m.0 == "edits");
            let there = (provider.clone(), folder.clone());
            let started = async {
                // What was said before it was known where it is to work.
                if freely && !outside.begins(there.0, there.1, Some(place)).await.may {
                    return Err("Nobody edits freely in this folder. Let it ask first.");
                }
                let spec = agent::StartSpec {
                    id: agent::SessionId(
                        u128::from_be_bytes(zephium_core::product::ResourceId::generate().bytes())
                            .into(),
                    ),
                    provider,
                    folder,
                    launch,
                    model,
                    effort,
                    mode,
                    mcp: None,
                    own_setup: false,
                    place,
                    copy_of: None,
                    attachments_dir: Default::default(),
                    #[cfg(target_os = "macos")]
                    group_record: None,
                };
                let launch = Launch {
                    scope,
                    spec,
                    words,
                    selected,
                    share_library: false,
                    access: None,
                    or_there,
                    chosen: chosen.is_some(),
                };
                let made = outside.converse_reviewed(launch, files, review).await;
                let made = made.map_err(|_| {
                    "It did not start. Is it installed, and its folder still there?"
                })?;
                // What goes on is still the same work.
                if let Some(title) = titled {
                    let _ = outside.rename(made, title).await;
                }
                Ok(made)
            }
            .await;
            let _ = this.update(cx, |s, cx| {
                s.working.starting = false;
                if old.is_none() && started.is_err() {
                    s.session_layer.update(cx, |l, cx| l.remove(here, cx));
                }
                match started {
                    Ok(key) => {
                        let follows = old.is_some() || s.working.chosen == Some(here);
                        let come = Come {
                            card: key.card,
                            before: here,
                            follows,
                            plain,
                            words: kept,
                            given,
                        };
                        s.session_started(key, instead, come, cx);
                        s.watch_turn(key.card, changes, cx);
                    }
                    Err(why) if old.is_some() => {
                        s.unsaid(here, kept.into(), given, false, why, cx);
                    }
                    Err(why) => {
                        if s.working.chosen == Some(here) {
                            s.working.chosen = None;
                        }
                        s.working.new = Some(again);
                        s.look_begins(cx);
                        s.working.unsent = Some((kept, given));
                        s.working.again = true;
                        s.notice(why, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Only so many programs run at once. The one that rests the longest
    /// gives its place to the next; it goes on when it is told something.
    fn room_for_one(&mut self, cx: &mut Context<Self>) -> Result<Option<Key>, &'static str> {
        let here = self.working.live.values().filter(|l| l.here);
        if here.count() < agent::bounds::LIVE {
            return Ok(None);
        }
        let layer = self.session_layer.read(cx);
        let rests = |card: &CardId| {
            let work = layer.work(*card);
            work.is_some_and(|w| !w.works() && w.request().is_none() && w.queued.is_empty())
        };
        let free = self.working.live.iter_mut();
        let free = free.filter(|(card, l)| l.here && l.serves.is_empty() && rests(card));
        let Some((_, live)) = free.min_by_key(|(_, l)| l.key.run) else {
            return Err(
                "As many agents as can run at once are at work. Stop one, or wait for one.",
            );
        };
        live.here = false;
        live._follow = None;
        Ok(Some(live.key))
    }

    /// A task that was given to an agent waits until there is room. One that
    /// rests makes it, as for what is begun by hand.
    pub(in crate::shell) fn make_room(&mut self, cx: &mut Context<Self>) {
        use zephium_core::product as p;
        let now = self.clock_ms();
        let waits = self.work.given.iter().any(|t| {
            t.state == p::WorkState::Planned
                && t.after.is_empty()
                && matches!(t.assignment.doer, p::Doer::Coding { .. })
                && t.assignment.start_ms.is_none_or(|at| at <= now)
        });
        if !waits {
            return;
        }
        if let (Some(outside), Ok(Some(key))) =
            (self.connected.outside.clone(), self.room_for_one(cx))
        {
            cx.spawn(async move |_, _| {
                let _ = outside.act(key, Action::Finish).await;
            })
            .detach();
        }
    }

    /// Nothing began. What was typed is in the field again.
    fn unstarted(&mut self, why: &'static str, start: Starting, cx: &mut Context<Self>) {
        if let Some((old, _)) = start.instead {
            self.unsaid(old.card, start.words.into(), start.given, false, why, cx);
            return;
        }
        self.working.new = Some(super::New {
            place: start.place,
            mode: start.mode,
            ..super::New::begin(start.provider, Some(start.folder), false)
        });
        self.look_begins(cx);
        self.working.unsent = Some((start.words, start.given));
        self.working.again = true;
        self.notice(why, cx);
        cx.notify();
    }

    pub(super) fn session_started(
        &mut self,
        key: Key,
        instead: Option<(Key, Vec<agent::Item>)>,
        come: Come,
        cx: &mut Context<Self>,
    ) {
        if self.store.scope().0 != key.scope {
            return;
        }
        if let Some((old, before)) = instead {
            let live = self.working.live.get_mut(&old.card);
            let mut made = live
                .map(|l| std::mem::take(&mut l.made))
                .unwrap_or_default();
            made.goes_over();
            let page = self.session_layer.read(cx).work(old.card);
            let page = page.and_then(|w| w.page);
            let before = Before {
                said: before,
                page,
                made,
            };
            self.working.before.insert(key.card, before);
            if let Some(outside) = self.connected.outside.clone() {
                cx.spawn(async move |_, _| {
                    let _ = outside.archive(old, true).await;
                })
                .detach();
            }
        }
        if come.plain {
            self.working.plain.insert(key.run);
            self.working.learn(key.card, None, None);
        }
        self.working.come = Some(come);
        self.read_sessions(cx);
    }

    /// Looks whether it serves a page now.
    fn look_for_pages(&mut self, card: CardId, cx: &mut Context<Self>) {
        let (Some(outside), Some(live)) = (
            self.connected.outside.clone(),
            self.working.live.get_mut(&card),
        ) else {
            return;
        };
        let key = live.key;
        live.looking = Some(cx.spawn(async move |this, cx| {
            // A server takes a moment until it listens.
            for wait in [1u64, 3, 8] {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(wait))
                    .await;
                let Ok(found) = outside.previews(key).await else {
                    return;
                };
                let some = !found.is_empty();
                let told = this.update(cx, |s, cx| {
                    if let Some(live) = s.working.live.get_mut(&card)
                        && live.serves != found
                    {
                        live.serves = found.clone();
                        let first = found.first().map(|a| a.port());
                        s.session_layer.update(cx, |l, cx| {
                            l.change(card, |w| w.serves = first, cx);
                        });
                        cx.notify();
                    }
                });
                if some || told.is_err() {
                    return;
                }
            }
        }));
    }

    /// Puts the page it serves beside it, and shows both.
    pub(super) fn open_served(
        &mut self,
        card: CardId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (Some(outside), Some(live)) =
            (self.connected.outside.clone(), self.working.live.get(&card))
        else {
            return;
        };
        let (key, Some(&address)) = (live.key, live.serves.first()) else {
            return;
        };
        cx.spawn_in(window, async move |this, cx| {
            let opened = outside.open_preview(key, address).await;
            let _ = this.update(cx, |s, cx| match opened {
                Ok(page) => {
                    if let Some(live) = s.working.live.get_mut(&card) {
                        live.served = Some(page);
                    }
                    s.made_opened(card, page, false, cx);
                }
                Err(_) => s.notice("The page is not served any more.", cx),
            });
        })
        .detach();
    }

    /// The person asked to see it, so it is their own page from now on, as
    /// with every page of an agent they open. An agent's own pages never
    /// reach an address on this computer.
    pub(super) fn visit_served(&self, page: CardId) {
        let bindings = &self.store.state.canvas.bindings;
        let Some(changed) = bindings.cards.get(&page) else {
            return;
        };
        if !bindings.anonymous.contains(&page) {
            return;
        }
        self.then_page(
            crate::model::Ask::Visit(page, *changed),
            false,
            move |this, done, _, cx| {
                if done.is_some() {
                    this.board.borrow_mut().crashed.remove(&page);
                    this.pages.borrow_mut().reload(page);
                    this.canvas.update(cx, |_, cx| cx.notify());
                    cx.notify();
                }
            },
        );
    }
}

/// What a work has of the one it goes on from.
#[derive(Default)]
pub(super) struct Before {
    said: Vec<agent::Item>,
    page: Option<CardId>,
    made: super::made::Made,
}

fn live_answering(
    shell: &mut Shell,
    card: CardId,
    receipt: tokio::sync::oneshot::Receiver<bool>,
    cx: &mut Context<Shell>,
) {
    let task = cx.spawn(async move |this, cx| {
        let arrived = receipt.await.unwrap_or(false);
        let _ = this.update(cx, |s, cx| {
            s.session_layer.update(cx, |l, cx| {
                l.change(card, |w| w.answered = false, cx);
            });
            s.ask_next(card, cx);
            if !arrived {
                s.notice("It no longer waits for this answer.", cx);
            }
        });
    });
    if let Some(live) = shell.working.live.get_mut(&card) {
        live.answering = Some(task);
    }
}
