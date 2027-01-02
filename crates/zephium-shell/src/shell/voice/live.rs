use super::*;
use gpui::SharedString;
pub(super) mod points;
mod said;
mod view;
mod work;
use crate::pages::runs::Selection;
use crate::shell::connect::agent::{Whose, With};
use status::RunLine;
use view::Snapshot;
use zephium_host::voice::live::{Action, Event, Failure, Session, Status};

pub(super) struct Active {
    pub(super) session: Session,
    line: Entity<Spoken>,
    turn: Option<Turn>,
    muted: bool,
    /// Connected, so there is something to mute.
    open: bool,
    history: String,
    /// What is said and answered now. What was before stands in the talk.
    now: said::Exchange,
    /// It was told something of theirs.
    private: bool,
    /// Where they talk.
    scope: zephium_core::product::Scope,
    incomplete: bool,
    draft: Option<SharedString>,
    proposal: Option<work::Proposal>,
    points: points::Points,
    /// The system asks for the microphone, or did until just now.
    asks: Asks,
    /// Its words were cut off, and what the person says instead isn't known yet.
    cut: bool,
    /// Something was done or said to what was heard last.
    replied: bool,
    limits: Option<(u32, u64, bool)>,
    pub(super) answer: Option<u64>,
    /// When somebody last spoke, or something of theirs was at work.
    heard: Instant,
}

enum Asks {
    No,
    Now,
    Since(Instant),
}

struct Turn {
    view: Snapshot,
    page: Option<CardId>,
    navigation: Option<zephium_core::ports::engine::NavigationPresentationId>,
    selected: Vec<Selection>,
    quote: Option<tokio::sync::oneshot::Receiver<Option<String>>>,
    search: Option<CardId>,
    results: Vec<u64>,
    /// Something of the same request was already done.
    also: bool,
}

impl Turn {
    fn capture(s: &Shell, point: Option<Point>, cx: &gpui::App) -> Self {
        let page = s.front_card();
        let cards = page.map_or_else(|| s.canvas_selection(cx), |id| vec![id]);
        let bindings = &s.store.state.canvas.bindings.cards;
        let selected: Vec<_> = cards
            .into_iter()
            .filter_map(|card| {
                Some(Selection {
                    card,
                    changed: *bindings.get(&card)?,
                    quote: None,
                })
            })
            .collect();
        let found = if s.place == Place::Canvas {
            s.search.read(cx).spoken_names()
        } else {
            vec![]
        };
        Self {
            view: Snapshot::new(s, &selected, point, found),
            page,
            navigation: page.and_then(|id| s.store.state.pages.cards.get(&id)?.navigation),
            selected,
            quote: page.and_then(|id| s.pages.borrow().task_selection(&s.store.link, id)),
            search: s.search.read(cx).card(),
            results: if s.place == Place::Canvas {
                s.search.read(cx).spoken_pages()
            } else {
                vec![]
            },
            also: false,
        }
    }
    /// For what else was asked for in the same breath. Only what stays here and
    /// can be taken back may follow, since what they see has changed by then.
    fn further(s: &Shell, cards: view::Numbers, cx: &gpui::App) -> Self {
        let mut next = Self::capture(s, None, cx);
        next.view.cards = cards;
        next.quote = None;
        next.also = true;
        next
    }
    fn valid(&self, s: &Shell, cx: &gpui::App) -> bool {
        // What was done first is still changing it.
        if self.also {
            return true;
        }
        if self.page != s.front_card()
            || self.navigation
                != self
                    .page
                    .and_then(|id| s.store.state.pages.cards.get(&id)?.navigation)
        {
            return false;
        }
        if self.page.is_none()
            && self
                .selected
                .iter()
                .map(|sel| sel.card)
                .ne(s.canvas_selection(cx))
        {
            return false;
        }
        self.selected
            .iter()
            .all(|sel| s.store.state.canvas.bindings.cards.get(&sel.card) == Some(&sel.changed))
    }
}

const REFUSED: &str = "Couldn’t do that here.";
/// A microphone nobody speaks into is a forgotten one.
const QUIET: Duration = Duration::from_secs(120);

/// It stays on the canvas and can be taken back.
fn stays(action: Action) -> bool {
    matches!(
        action,
        Action::Search
            | Action::Open
            | Action::Result
            | Action::Note
            | Action::Task
            | Action::Find
            | Action::Arrange
            | Action::Hide
    )
}

fn label(action: Action) -> &'static str {
    match action {
        Action::Find => "Finding the card…",
        Action::Answer => "Answering…",
        Action::Close => "Closing…",
        Action::Hide => "Hiding it…",
        Action::Save => "Review what to keep",
        Action::Assign => "Planning work…",
        Action::Search => "Searching…",
        Action::Open | Action::Result => "Opening…",
        Action::Note => "Adding a note…",
        Action::Task => "Adding a task…",
        Action::Arrange => "Moving the card…",
        Action::Agent | Action::Coding => "Starting an agent…",
        Action::Read => "Reading…",
        Action::Status => "Checking progress…",
    }
}

fn issue(f: Failure) -> &'static str {
    match f {
        Failure::Service => "Live voice isn’t available right now.",
        Failure::Credit => "There isn’t enough credit to start live voice.",
        Failure::Daily => "Today’s voice allowance is used up.",
        Failure::Network => "Can’t reach live voice. Check your connection.",
        Failure::Account => "Live voice needs a connected account.",
        Failure::Limit => "This talk reached its limit.",
        Failure::Protocol => "Live voice couldn’t continue.",
        Failure::Device(Fault::Unsupported) => "Choose a microphone with echo cancellation.",
        Failure::Device(f) => capsule::voice::help(f).0,
        Failure::Quiet => "It was quiet, so I stopped listening.",
        Failure::Stopped => "Voice stopped.",
    }
}

impl Shell {
    pub(in crate::shell) fn live_available(&self) -> bool {
        !self.store.link.private && !cfg!(any(test, feature = "check-app"))
    }

    /// The system's own question takes the window's place in front, and gives
    /// it back a moment after the answer.
    pub(super) fn asks_microphone(&self) -> bool {
        self.voice.live.as_ref().is_some_and(|a| match a.asks {
            Asks::No => false,
            Asks::Now => true,
            Asks::Since(at) => at.elapsed() < Duration::from_secs(2),
        })
    }

    pub(in crate::shell) fn start_live(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.starting() || self.voice.job.is_some() {
            return;
        }
        self.cancel_voice(cx);
        if !self.live_available() {
            // Keep ordinary dictation available outside the local service.
            return self.toggle_voice(w, cx);
        }
        if !self.asking.is_empty() || !self.outside.is_empty() {
            return self.notice("Answer the question on screen first.", cx);
        }
        let control = Arc::new(Control::default());
        #[cfg(windows)]
        {
            let started = Instant::now();
            if !self.voice_window_ready(w, cx) || !self.voice.windows.active_since(started) {
                return;
            }
            self.voice.windows.started = Some(started);
            self.voice.windows.recording(&control);
        }
        let scope = self.store.scope().0;
        let (session, mut incoming) = self.store.link.live_voice(control.clone());
        self.attach_live(session, cx);
        let current = control.clone();
        let task = cx.spawn_in(w, async move |weak, cx| {
            while let Some(event) = incoming.recv().await {
                if weak
                    .update_in(cx, |s, w, cx| {
                        if !s.current_voice(&current) {
                            return false;
                        }
                        if current.stopped()
                            || s.store.scope().0 != scope
                            || (!w.is_window_active() && !s.asks_microphone())
                            || !w.is_visible()
                        {
                            s.cancel_voice(cx);
                            return false;
                        }
                        s.live_event(event, w, cx);
                        s.current_voice(&current)
                    })
                    .ok()
                    != Some(true)
                {
                    break;
                }
            }
        });
        self.voice.job = Some(Job {
            control,
            _task: task,
        });
    }

    fn attach_live(&mut self, session: Session, cx: &mut Context<Self>) {
        let line = cx.new(|_| Spoken::new("Connecting…"));
        self.voice.wave = Some(self.sounds_like(&line, cx));
        self.voice.live = Some(Active {
            session,
            line: line.clone(),
            turn: None,
            muted: false,
            open: false,
            history: String::new(),
            now: Default::default(),
            private: false,
            scope: self.store.scope().0,
            incomplete: false,
            draft: None,
            asks: Asks::No,
            cut: false,
            replied: false,
            limits: None,
            proposal: None,
            points: Default::default(),
            answer: None,
            heard: Instant::now(),
        });
        self.show_voice(Some(Voice::Live(line, false)), cx);
        self.listen_keys(cx);
    }
    pub(in crate::shell) fn live_limits(&self) -> Option<(u32, u64, bool)> {
        self.voice.live.as_ref()?.limits
    }
    pub(in crate::shell) fn live_open(&self) -> bool {
        self.voice.live.as_ref().is_some_and(|a| a.open)
    }
    pub(in crate::shell) fn mute_live(&self, muted: bool) {
        if let Some(active) = &self.voice.live {
            active.session.mute(muted)
        }
    }

    fn live_event(&mut self, event: Event, w: &mut Window, cx: &mut Context<Self>) {
        let Some(active) = self.voice.live.as_mut() else {
            return;
        };
        if matches!(
            event,
            Event::Hearing
                | Event::Thinking
                | Event::Speaking
                | Event::Sounding(_)
                | Event::Call(_)
        ) {
            active.heard = Instant::now();
        }
        let open = !matches!(event, Event::Asking | Event::Connecting(_));
        if active.open != open {
            active.open = open;
            cx.notify();
        }
        let line = active.line.clone();
        let was_muted = active.muted;
        let mut levels = [0.; 5];
        let mut muted = active.muted;
        if matches!(active.asks, Asks::Now) && !matches!(event, Event::Asking) {
            active.asks = Asks::Since(Instant::now());
        }
        if !matches!(
            event,
            Event::Limits { .. }
                | Event::Usage(_)
                | Event::Interrupted
                | Event::Hearing
                | Event::Listening(_)
                | Event::Sounding(_)
        ) {
            active.cut = false;
        }
        let words = match event {
            Event::Asking => {
                active.asks = Asks::Now;
                "Allow the microphone to talk with Zephium"
            }
            Event::Limits {
                seconds,
                micros,
                low,
            } => {
                active.limits = Some((seconds, micros, low));
                // This comes every few seconds, also while muted.
                if self.store.state.runs.at_work() {
                    active.heard = Instant::now();
                } else if active.heard.elapsed() >= QUIET {
                    return self.live_event(Event::Ended(Failure::Quiet), w, cx);
                }
                cx.notify();
                return;
            }
            Event::Caption {
                own,
                words,
                complete,
            } => {
                if words.trim().is_empty() {
                    return;
                }
                if zephium_host::voice::contains_recognized_secret(&words) {
                    active.incomplete |= complete;
                    return self.said_secret(own, cx);
                }
                self.said_words(own, &words, complete, cx);
                let Some(active) = &mut self.voice.live else {
                    return;
                };
                if complete {
                    if own && let Some(t) = &mut active.turn {
                        t.view.heard = words.clone();
                    }
                    if active.history.len() + words.len() + 12 <= 32_768 {
                        active
                            .history
                            .push_str(if own { "You — " } else { "Zephium — " });
                        active.history.push_str(&words);
                        active.history.push('\n');
                    } else {
                        active.incomplete = true;
                    }
                }
                // What was heard is written down slowly. It no longer takes the
                // place of the answer.
                if own && active.replied {
                    line.update(cx, |l, cx| {
                        l.hears(words.into());
                        cx.notify()
                    });
                    return;
                }
                active.replied |= !own;
                let words: SharedString = words.into();
                active.draft = Some(words.clone());
                line.update(cx, |l, cx| {
                    l.says(words, own);
                    cx.notify()
                });
                return;
            }
            Event::Waiting => {
                active.turn = None;
                active.draft = None;
                if active.answer.is_none() {
                    self.let_go_points(cx);
                }
                spoken::LISTENS
            }
            Event::Interrupted => {
                active.draft = None;
                active.cut = true;
                spoken::CUT
            }
            Event::Usage(_) => return,
            Event::Connecting(again) => {
                if let Some(active) = &mut self.voice.live {
                    active.turn = None;
                    active.answer = None;
                    active.draft = None;
                }
                if again {
                    "Connection lost. Connecting again…"
                } else {
                    "Connecting…"
                }
            }
            Event::Hearing => {
                active.replied = false;
                self.said_again();
                self.follow_hand(w, cx);
                let point =
                    (self.place == Place::Canvas).then(|| self.drop_world(w.mouse_position(), cx));
                let turn = Turn::capture(self, point, cx);
                let view = turn.view.describe(self, &turn.selected);
                if let Some(active) = &mut self.voice.live {
                    active.draft = None;
                    active.session.describe(view);
                    active.turn = Some(turn)
                }
                if self.voice.live.as_ref().is_some_and(|a| a.cut) {
                    spoken::CUT
                } else {
                    spoken::LISTENS
                }
            }
            Event::Listening(value) => {
                levels = value;
                muted = false;
                if !was_muted && (active.draft.is_some() || active.cut) {
                    if line.read(cx).loud != levels {
                        line.update(cx, |l, cx| {
                            l.sounds(levels);
                            cx.notify()
                        })
                    }
                    return;
                }
                spoken::LISTENS
            }
            Event::Sounding(value) => {
                line.update(cx, |l, cx| {
                    l.sounds(value);
                    cx.notify()
                });
                return;
            }
            Event::Muted => {
                muted = true;
                "Microphone off"
            }
            // Words that are there already say more than the state does.
            Event::Thinking | Event::Speaking => {
                let own = matches!(event, Event::Thinking);
                active.replied |= !own;
                let active = match own {
                    true => {
                        self.leave_hand();
                        let Some(active) = self.voice.live.as_mut() else {
                            return;
                        };
                        active
                    }
                    false => active,
                };
                if active.draft.is_some() && line.read(cx).own == own {
                    line.update(cx, |l, cx| {
                        l.quiet();
                        cx.notify()
                    });
                    return;
                }
                if own {
                    "Thinking…"
                } else {
                    spoken::SPEAKS
                }
            }
            Event::Call(call) => {
                if !call.current() {
                    return;
                }
                active.replied = true;
                let text = label(call.action);
                self.said_call(cx);
                let turn = self.voice.live.as_mut().and_then(|a| a.turn.take());
                let mut status = Status::Unavailable;
                if let Some(turn) = turn.filter(|t| t.valid(self, cx)) {
                    let cards = turn.view.cards.clone();
                    status = self.act_live(call.action, call.text.trim(), turn, w, cx);
                    if stays(call.action) {
                        let turn = Turn::further(self, cards, cx);
                        if let Some(active) = &mut self.voice.live {
                            active.turn = Some(turn)
                        }
                    }
                }
                self.said_done(call.action, status);
                call.finish(status);
                if matches!(status, Status::Unavailable) {
                    REFUSED
                } else {
                    text
                }
            }
            Event::Ended(reason) => {
                self.cancel_voice(cx);
                if reason != Failure::Stopped {
                    let setting = match reason {
                        Failure::Device(f @ Fault::MicrophoneDenied) => capsule::voice::help(f).1,
                        _ => "",
                    };
                    let again = match reason {
                        Failure::Quiet | Failure::Limit => "Go on",
                        _ => "Try again",
                    };
                    self.show_voice(Some(Voice::Disconnected(issue(reason), setting, again)), cx);
                }
                return;
            }
        };
        let previous = line.read(cx);
        if previous.words == words && previous.loud == levels && was_muted == muted {
            return;
        }
        line.update(cx, |l, cx| {
            let own = words != spoken::SPEAKS;
            if own != l.own || matches!(words, "Thinking…" | "Microphone off") {
                l.quiet();
            }
            (l.words, l.own, l.said) = (words.into(), own, false);
            if words == spoken::LISTENS || words == spoken::CUT {
                l.sounds(levels);
            } else {
                l.loud = levels;
            }
            cx.notify()
        });
        if let Some(active) = &mut self.voice.live
            && active.muted != muted
        {
            active.muted = muted;
            active.turn = None;
            self.show_voice(Some(Voice::Live(line, muted)), cx);
        }
    }

    fn arrange_live(
        &mut self,
        text: &str,
        turn: &Turn,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Status {
        let lines = text.trim().to_lowercase();
        let (source, target) = match lines.as_str() {
            "these" | "these two" if turn.selected.len() == 2 => ("right", "left"),
            _ => lines.split_once('\n').unwrap_or(("this", &lines)),
        };
        let resolve = |r: &str| {
            let id = turn.view.get(self, r.trim(), &turn.selected)?;
            Some((id, self.card(id)?.bounds.rect()))
        };
        let Some((id, from)) = resolve(source) else {
            return Status::Unavailable;
        };
        if self.card(id).is_none_or(|c| self.is_run_card(c)) {
            return Status::Unavailable;
        }
        let gap = zephium_canvas::model::search::BESIDE;
        let mut wanted = from;
        // On its own, a side is the card that lies there. After a card, it is
        // the way to move it.
        match target.trim() {
            way @ ("left" | "right" | "up" | "down") if source != "right" => {
                let by = match way {
                    "left" => Point::new(-from.size.x - gap, 0.),
                    "right" => Point::new(from.size.x + gap, 0.),
                    "up" => Point::new(0., -from.size.y - gap),
                    _ => Point::new(0., from.size.y + gap),
                };
                wanted.origin = from.origin + by;
            }
            other => {
                let Some((other, beside)) = resolve(other) else {
                    return Status::Unavailable;
                };
                if other == id {
                    return Status::Unavailable;
                }
                wanted.origin = Point::new(beside.end().x + gap, beside.origin.y);
            }
        }
        let others = self.cards().iter().filter(|c| c.id != id);
        let mut taken: Vec<_> = others.map(|c| c.bounds.rect()).collect();
        taken.extend(self.answer_room(cx));
        let at = zephium_canvas::model::search::free_place(wanted, &taken, gap / 2.);
        if self.place != Place::Canvas {
            self.go_back(w, cx)
        }
        self.canvas_intent(
            &self.canvas.clone(),
            &CanvasIntent::Place(vec![(canvas_id(id), at)]),
            w,
            cx,
        );
        let camera = self.canvas.read(cx).camera();
        let to = camera::reveal(camera, at.expand(Point::new(gap, gap)), self.area());
        self.canvas.update(cx, |c, cx| c.glide(to, cx));
        Status::Submitted
    }

    /// Closes what they look at or name: a list, the panel beside, a page.
    /// All of it comes back, by opening it again or by undoing.
    fn close_spoken(
        &mut self,
        text: &str,
        turn: &Turn,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Status {
        let named = text.trim().to_lowercase();
        if let Some(list) = self.places.open {
            if named != "this" && named != format!("{list:?}").to_lowercase() {
                return Status::Unavailable;
            }
            self.show_panel(None, cx);
            return Status::Submitted;
        }
        if named == "chat" {
            if !self.aside_out() {
                return Status::Unavailable;
            }
            self.toggle_talk(w, cx);
            return Status::Submitted;
        }
        let Some(id) = turn.view.get(self, text, &turn.selected) else {
            return Status::Unavailable;
        };
        let Some(card) = self.card(id).filter(|c| !self.store.unsaved(c)) else {
            return Status::Unavailable;
        };
        let page = matches!(card.kind, CardKind::Page(_));
        // In front, it goes as it does by the keys. On the canvas only a page
        // is closed. Anything else there would be taken away.
        if self.front_card() == Some(id) {
            self.close_card(w, cx)
        } else if page {
            self.remove(vec![id], w, cx)
        } else {
            return Status::Unavailable;
        }
        Status::Submitted
    }

    /// The cards of these numbers, where they point at each or have chosen it.
    fn cards_named(&self, refs: &[&str], turn: &Turn) -> Option<Vec<Selection>> {
        let each = refs.iter().map(|reference| {
            let card = turn.view.get(self, reference, &turn.selected)?;
            let meant = turn.view.is_pointed(card)
                || turn.selected.iter().any(|s| s.card == card)
                || turn.view.get(self, "this", &turn.selected) == Some(card);
            if !meant || turn.page.is_some_and(|page| page != card) {
                return None;
            }
            Some(Selection {
                card,
                changed: *self.store.state.canvas.bindings.cards.get(&card)?,
                quote: None,
            })
        });
        each.collect()
    }

    fn act_live(
        &mut self,
        action: Action,
        text: &str,
        mut turn: Turn,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Status {
        if self.store.link.private
            || !self.asking.is_empty()
            || !self.outside.is_empty()
            || (self.flow.stop.is_some() && !matches!(action, Action::Answer | Action::Status))
            || self
                .voice
                .live
                .as_ref()
                .is_some_and(|a| a.proposal.is_some())
            || (self.places.open.is_some() && action != Action::Close)
            || zephium_host::voice::contains_recognized_secret(text)
            || (action != Action::Status && text.is_empty())
            || (turn.also && !stays(action))
            || text.len() > 1024
            || text.chars().any(|c| c.is_control() && c != '\n')
        {
            return Status::Unavailable;
        }
        match action {
            Action::Answer => return self.answer_live(&turn.view, text, cx),
            Action::Hide => return self.hide_spoken(text, turn.page, cx),
            Action::Save | Action::Coding | Action::Assign => {
                return self.propose_voice(action, text, w, cx)
            }
            Action::Close => return self.close_spoken(text, &turn, w, cx),
            Action::Find => {
                let Some(id) = turn.view.get(self, text, &turn.selected) else {
                    return Status::Unavailable;
                };
                if self.card(id).is_none() {
                    return Status::Unavailable;
                }
                if self.place != Place::Canvas {
                    self.go_back(w, cx)
                }
                self.bring_into_view(id, cx);
            }
            Action::Search => {
                if crate::shell::watch::request(text).is_some() {
                    return Status::Unavailable;
                }
                let Some(pick) = self.spoken_search(text) else {
                    return Status::Unavailable;
                };
                self.pick_spoken(pick, w, cx);
            }
            Action::Open => {
                if let Some(id) = turn.view.get(self, text, &turn.selected) {
                    if !self.card(id).is_some_and(|c| {
                        matches!(
                            c.kind,
                            CardKind::Note(_)
                                | CardKind::Page(_)
                                | CardKind::Task(_)
                                | CardKind::Search(_)
                                | CardKind::Answer(_)
                                | CardKind::AgentSession(_)
                        )
                    }) {
                        return Status::Unavailable;
                    }
                    self.open_card(id, w, cx);
                    return Status::Submitted;
                }
                if !text.contains('.')
                    || !text
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'))
                {
                    return Status::Unavailable;
                }
                let Ok(site) = url::Url::parse(&format!("https://{text}/")) else {
                    return Status::Unavailable;
                };
                if !core::public_page(&site) {
                    return Status::Unavailable;
                }
                self.pick_spoken(field::Pick::Go(site.into()), w, cx);
            }
            Action::Result => {
                let Ok(n) = text.parse::<usize>() else {
                    return Status::Unavailable;
                };
                if self.place != Place::Canvas
                    || !self.search.update(cx, |s, cx| {
                        s.card() == turn.search && s.spoken_result(n, &turn.results, cx)
                    })
                {
                    return Status::Unavailable;
                }
            }
            Action::Note => self.new_note(text.into()),
            Action::Task => self.voice_task(&text.replace('\n', " "), cx),
            Action::Arrange => return self.arrange_live(text, &turn, w, cx),
            Action::Read | Action::Agent => {
                let (refs, text) = points::named(text);
                if text.is_empty() || crate::shell::watch::request(text).is_some() {
                    return Status::Unavailable;
                }
                let (pieces, mut cards): (Vec<_>, Vec<_>) =
                    refs.into_iter().partition(|r| r.starts_with('#'));
                let Some(meant) = self.meant(turn.page, &pieces) else {
                    return Status::Unavailable;
                };
                if !pieces.is_empty() {
                    // They mean these, whatever is selected.
                    turn.quote = None;
                } else if action == Action::Read && cards.is_empty() && turn.selected.is_empty() {
                    cards.push("this");
                }
                if !cards.is_empty() {
                    let Some(named) = self.cards_named(&cards, &turn) else {
                        return Status::Unavailable;
                    };
                    turn.selected = named;
                }
                if action == Action::Read && turn.selected.is_empty() {
                    return Status::Unavailable;
                }
                if let (Some(mut quote), Some(item)) = (turn.quote, turn.selected.first_mut()) {
                    match quote.try_recv() {
                        Ok(Some(value)) if value.len() <= 4096 => item.quote = Some(value),
                        Ok(None) => {}
                        // Only a question about it cannot do without.
                        _ if action == Action::Agent => {}
                        _ => return Status::Unavailable,
                    }
                }
                let serial = self.question_serial;
                if self.aside_out() {
                    // Who is named there gets it only after a look.
                    if self.hands_on(text).is_some() {
                        return Status::Unavailable;
                    }
                    self.voice.meant = meant;
                    self.converse(Some((text.to_owned(), Whose::Told)), w, cx);
                    self.voice.meant = Default::default();
                } else if !self.replies(text, w, cx) {
                    if let (Some(quote), Some(first)) = (meant.quote, turn.selected.first_mut()) {
                        first.quote = Some(quote);
                    }
                    let about = With {
                        selected: turn.selected,
                        whose: Whose::Told,
                        aside: self.aside_out(),
                        picked: meant.picked,
                        ..Default::default()
                    };
                    self.begin_agent(text.to_owned(), None, about, w, cx);
                }
                if self.question_serial == serial {
                    return Status::Unavailable;
                }
                if let Some(active) = &mut self.voice.live {
                    let line = active.line.clone();
                    active.answer = Some(self.question_serial);
                    if self.voice_here() {
                        line.update(cx, |l, _| l.taken());
                    }
                }
            }

            Action::Status => {
                if self.flow.stop.is_some() {
                    return Status::NeedsPermission;
                }
                if !text.is_empty() {
                    let mut matching = self.store.state.runs.entries.values().filter(|r| {
                        Some(r.key.workspace) == self.store.scope().0.workspace
                            && r.by
                                .as_ref()
                                .is_some_and(|by| by.eq_ignore_ascii_case(text))
                    });
                    let Some(run) = matching.next() else {
                        return Status::Unavailable;
                    };
                    if matching.next().is_some() {
                        return Status::Unavailable;
                    }
                    return if run.permission.is_some() || run.needs_page.is_some() {
                        Status::NeedsPermission
                    } else if run.live {
                        Status::Running
                    } else if run.error.is_none()
                        && run.state == zephium_core::product::TaskState::Done
                    {
                        Status::Finished
                    } else {
                        Status::Stopped
                    };
                }
                return match self.run_line() {
                    Some(RunLine::Starting { .. } | RunLine::Working { .. }) => Status::Running,
                    Some(RunLine::Done { .. }) => Status::Finished,
                    Some(RunLine::Asking { .. } | RunLine::Question { .. }) => {
                        Status::NeedsPermission
                    }
                    Some(_) => Status::Stopped,
                    None => Status::Idle,
                };
            }
        }
        Status::Submitted
    }
}

#[cfg(test)]
pub(in crate::shell) mod tests;
