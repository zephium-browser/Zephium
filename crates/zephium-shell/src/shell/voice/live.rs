use super::*;
use crate::pages::runs::Selection;
use status::RunLine;
use zephium_host::voice::live::{Action, Event, Failure, Session, Status};

pub(super) struct Active {
    pub(super) session: Session,
    line: Entity<Spoken>,
    turn: Option<Turn>,
    muted: bool,
    pub(super) answer: Option<u64>,
}

struct Turn {
    page: Option<CardId>,
    navigation: Option<zephium_core::ports::engine::NavigationPresentationId>,
    selected: Vec<Selection>,
    quote: Option<tokio::sync::oneshot::Receiver<Option<String>>>,
    search: Option<CardId>,
    results: Vec<u64>,
}

impl Turn {
    fn capture(s: &Shell, cx: &gpui::App) -> Self {
        let page = s.front_card();
        let cards = page.map_or_else(|| s.canvas_selection(cx), |id| vec![id]);
        let bindings = &s.store.state.canvas.bindings.cards;
        let selected = cards
            .into_iter()
            .filter_map(|card| {
                Some(Selection {
                    card,
                    changed: *bindings.get(&card)?,
                    quote: None,
                })
            })
            .collect();
        Self {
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
        }
    }
    fn valid(&self, s: &Shell, cx: &gpui::App) -> bool {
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

fn label(action: Action) -> &'static str {
    match action {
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
        Failure::Network => "Can’t reach live voice.",
        Failure::Account => "Live voice needs a connected account.",
        Failure::Limit => "Voice limit reached.",
        Failure::Protocol => "Live voice couldn’t continue.",
        Failure::Device(Fault::Unsupported) => "Choose a microphone with echo cancellation.",
        Failure::Device(f) => island::voice::help(f).0,
        Failure::Stopped => "Voice stopped.",
    }
}

impl Shell {
    pub(in crate::shell) fn live_available(&self) -> bool {
        static LOCAL: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        cfg!(debug_assertions)
            && !cfg!(any(test, feature = "check-app"))
            && self.store.link.temporary
            && !self.store.link.private
            && *LOCAL.get_or_init(|| {
                std::env::var("ZEPHIUM_MODEL_ORIGIN")
                    .is_ok_and(|origin| origin.trim_end_matches('/') == "http://127.0.0.1:8787")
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
        if !self.asking.is_empty() || !self.outside.is_empty() || self.flow.stop.is_some() {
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
        let (session, mut incoming) =
            Session::start_local(m::ResourceId::generate().to_string(), control.clone());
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
                            || !w.is_window_active()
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
        let line = cx.new(|_| Spoken {
            loud: [0.; 5],
            words: "Connecting…".into(),
            own: true,
        });
        self.voice.live = Some(Active {
            session,
            line: line.clone(),
            turn: None,
            muted: false,
            answer: None,
        });
        self.show_voice(Some(Voice::Live(line, false)), cx);
        self.listen_keys(cx);
    }
    pub(in crate::shell) fn mute_live(&self, muted: bool) {
        if let Some(active) = &self.voice.live {
            active.session.mute(muted)
        }
    }

    fn live_event(&mut self, event: Event, w: &mut Window, cx: &mut Context<Self>) {
        let Some(active) = self.voice.live.as_ref() else {
            return;
        };
        let line = active.line.clone();
        let was_muted = active.muted;
        let mut levels = [0.; 5];
        let mut muted = active.muted;
        let words = match event {
            Event::Usage(_) => return,
            Event::Connecting => {
                if let Some(active) = &mut self.voice.live {
                    active.turn = None;
                    active.answer = None;
                }
                "Connecting…"
            }
            Event::Hearing => {
                let turn = Turn::capture(self, cx);
                if let Some(active) = &mut self.voice.live {
                    active.turn = Some(turn)
                }
                "Listening"
            }
            Event::Listening(value) => {
                levels = value;
                muted = false;
                "Listening"
            }
            Event::Muted => {
                muted = true;
                "Muted"
            }
            Event::Thinking => "Thinking…",
            Event::Speaking => "Speaking",
            Event::Call(call) => {
                if !call.current() {
                    return;
                }
                let text = label(call.action);
                let status = self
                    .voice
                    .live
                    .as_mut()
                    .and_then(|a| a.turn.take())
                    .filter(|t| t.valid(self, cx))
                    .map_or(Status::Unavailable, |t| {
                        self.act_live(call.action, call.text.trim(), t, w, cx)
                    });
                call.finish(status);
                if matches!(status, Status::Unavailable) {
                    "Couldn’t do that here."
                } else {
                    text
                }
            }
            Event::Ended(reason) => {
                self.cancel_voice(cx);
                if reason != Failure::Stopped {
                    self.show_voice(Some(Voice::Disconnected(issue(reason))), cx);
                }
                return;
            }
        };
        let previous = line.read(cx);
        if previous.words == words && previous.loud == levels && was_muted == muted {
            return;
        }
        line.update(cx, |l, cx| {
            l.words = words.into();
            l.loud = levels;
            l.own = words != "Speaking";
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
            || self.flow.stop.is_some()
            || self.places.open.is_some()
            || zephium_host::voice::contains_recognized_secret(text)
            || (action != Action::Status && text.is_empty())
            || text.len() > 1024
            || text.chars().any(|c| c.is_control() && c != '\n')
        {
            return Status::Unavailable;
        }
        match action {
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
            Action::Task => self.voice_task(text, cx),
            Action::Arrange => {
                let [item] = turn.selected.as_slice() else {
                    return Status::Unavailable;
                };
                let Some(card) = self.card(item.card) else {
                    return Status::Unavailable;
                };
                let name = text.to_lowercase();
                let mut matches = self
                    .cards()
                    .iter()
                    .filter(|c| c.id != card.id && c.title.to_lowercase() == name);
                let Some(other) = matches.next() else {
                    return Status::Unavailable;
                };
                if matches.next().is_some() || self.is_run_card(card) {
                    return Status::Unavailable;
                }
                let mut next = other.bounds.rect().end();
                next.y = other.bounds.rect().origin.y;
                let gap = zephium_canvas::model::search::BESIDE;
                let mut at = card.bounds.rect();
                at.origin = next;
                at.origin.x += gap;
                if self
                    .cards()
                    .iter()
                    .any(|c| c.id != card.id && c.bounds.rect().overlaps(at))
                {
                    return Status::Unavailable;
                }
                self.canvas_intent(
                    &self.canvas.clone(),
                    &CanvasIntent::Place(vec![(canvas_id(card.id), at)]),
                    w,
                    cx,
                );
            }
            Action::Read | Action::Agent => {
                if crate::shell::watch::request(text).is_some() {
                    return Status::Unavailable;
                }
                if action == Action::Read && turn.selected.is_empty() {
                    return Status::Unavailable;
                }
                if let (Some(mut quote), Some(item)) = (turn.quote, turn.selected.first_mut()) {
                    match quote.try_recv() {
                        Ok(Some(value)) if value.len() <= 4096 => item.quote = Some(value),
                        Ok(None) => {}
                        _ => return Status::Unavailable,
                    }
                }
                let serial = self.question_serial;
                self.begin_agent(text.to_owned(), None, (turn.selected, false), w, cx);
                if self.question_serial == serial {
                    return Status::Unavailable;
                }
                if let Some(active) = &mut self.voice.live {
                    active.answer = Some(self.question_serial)
                }
            }
            Action::Coding => return self.request_coding(text, w, cx),
            Action::Status => {
                return match self.run_line() {
                    Some(RunLine::Starting { .. } | RunLine::Working { .. }) => Status::Running,
                    Some(RunLine::Done { .. }) => Status::Finished,
                    Some(RunLine::Asking { .. }) => Status::NeedsPermission,
                    Some(_) => Status::Stopped,
                    None => Status::Unavailable,
                }
            }
        }
        Status::Submitted
    }

    fn request_coding(&mut self, text: &str, w: &mut Window, cx: &mut Context<Self>) -> Status {
        let Some(host) = self.connected.outside.clone() else {
            return Status::Unavailable;
        };
        let Some((name, task)) = text.split_once('\n') else {
            return Status::Unavailable;
        };
        if name.is_empty()
            || name.len() > 40
            || !name.bytes().all(|b| b.is_ascii_alphabetic() || b == b' ')
            || task.trim().is_empty()
        {
            return Status::Unavailable;
        }
        let scope = self.store.scope().0;
        let choice = w.prompt(
            gpui::PromptLevel::Info,
            &format!("Ask {name} to work in a folder you choose?"),
            Some(task),
            &["Cancel", "Choose folder"],
            cx,
        );
        let (name, task) = (name.to_owned(), task.to_owned());
        self.voice.coding = Some(cx.spawn_in(w, async move |weak, cx| {
            if choice.await != Ok(1) {
                return;
            }
            let Ok(paths) = weak.update(cx, |_, cx| {
                cx.prompt_for_paths(gpui::PathPromptOptions {
                    files: false,
                    directories: true,
                    multiple: false,
                    prompt: Some("Start agent".into()),
                })
            }) else {
                return;
            };
            let Ok(Ok(Some(mut paths))) = paths.await else {
                return;
            };
            let Some(folder) = paths.pop() else { return };
            if weak.update(cx, |s, _| s.store.scope().0 == scope).ok() != Some(true) {
                return;
            }
            let result =
                tokio::spawn(async move { host.start_named(scope, name, task, folder).await })
                    .await;
            let _ = weak.update_in(cx, |s, w, cx| {
                if s.store.scope().0 != scope {
                    return;
                }
                if let Ok(Ok(run)) = result {
                    s.view_agent(run, w, cx)
                } else {
                    s.notice("Couldn’t start that agent. Check that it’s installed.", cx)
                }
            });
        }));
        Status::Waiting
    }
}

#[cfg(test)]
mod tests;
