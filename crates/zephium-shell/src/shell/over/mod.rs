//! What a window gives the launcher, which lies over any app, and does for
//! it. The launcher keeps nothing of a window but what it draws.

use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{App, AppContext as _, Context, RenderImage, SharedString, Task, Window};
use zephium_find::words::Reader;
use zephium_find::{doing::Doing, Found, Thing, What};
use zephium_host::contract::Outcome;
use zephium_host::page_tools::PageAsk;
use zephium_host::spot::Spot;
use zephium_ui::parts::Lead;
use zephium_ui::sign::Sign;

use super::field::Pick;
use super::places::keys::KNOWN;
use super::places::Act;
use super::{Place, Shell};
use crate::launcher::{Deed, Question, Told, Work};
use crate::model::{Ask, CardId, CardKind, Intent, Open, Origin, ResourceId};

pub mod commands;
use commands::Round;

/// The longest question that is answered without opening it. A yes is only
/// offered beside all that it is a yes to.
const WHOLE: usize = 150;

/// What the key of a run that waits begins with, where no window says more.
const RUN: &str = "run-";

/// How long a page may take to be there and load before going back to words
/// in it is forgotten.
const PATIENCE: Duration = Duration::from_secs(30);

/// Words to go back to, until their page can be asked for them.
pub(super) struct Returning {
    card: CardId,
    url: String,
    spot: Spot,
    asked: Instant,
    /// Its page has been in front.
    seen: bool,
}

/// Whether two addresses name one document: a page may write its own
/// fragment.
fn one_document(at: &str, asked: &str) -> bool {
    at.split('#').next() == asked.split('#').next()
}

/// What reads the words a person types, as their settings say.
pub fn reader(
    profile: zephium_core::ids::ProfileId,
    settings: &zephium_host::settings::Settings,
) -> Reader {
    use zephium_core::preferences::{Preference, PreferenceValue};
    let template = match settings.value(Preference::CustomSearch) {
        PreferenceValue::Text(template) => template,
        _ => String::new(),
    };
    Reader::new(
        profile,
        settings.shortcuts(),
        settings.search_engine(),
        template,
    )
}

impl Shell {
    /// Whose things these are, and the workspace they are looked at from.
    pub fn over_scope(&self) -> zephium_host::product::Scope {
        self.store.scope().0
    }

    /// Pages the person had in front of them, the last one first.
    pub fn over_places(&self) -> Vec<Found> {
        let Some(room) = self.workspace() else {
            return Vec::new();
        };
        let board = self.board.borrow();
        let place = |id: CardId| {
            let face = board.faces.get(&id)?;
            let card = self.card(id)?;
            if !matches!(card.kind, CardKind::Page(_)) {
                return None;
            }
            let url = self.store.address(id)?;
            let mut place = Found::from(&Thing::new(What::Card(room, id), face.title.clone(), 0.));
            place.key = zephium_find::pages::address(url).map(|address| format!("page:{address}"));
            place.url = Some(url.to_owned());
            Some(place)
        };
        self.recent_list().into_iter().filter_map(place).collect()
    }

    /// The page in front, and the round that runs, with its minutes.
    pub fn over_front(&self) -> (Option<String>, Option<(i64, bool)>) {
        let page = self.open_page_id().and_then(|id| self.page_address(id));
        let focus = self
            .focus_runs()
            .then(|| (self.focus_minutes_left(), self.focus_paused()));
        (page, focus)
    }

    /// Whether this is what is in front of the person here.
    pub fn over_shows(&self, what: &What) -> bool {
        let front = self.open_page_id();
        match what {
            What::Page(_) => front
                .and_then(|id| self.page_address(id))
                .is_some_and(|url| What::Page(url).key() == what.key()),
            What::Workspace(room) => front.is_none() && self.workspace() == Some(*room),
            _ => false,
        }
    }

    /// The address and the title of the page in front.
    pub fn over_page_in_front(&self) -> Option<(String, String)> {
        let id = self.open_page_id()?;
        let title = self.page_state(id).map(|page| page.title.clone());
        Some((self.page_address(id)?, title.unwrap_or_default()))
    }

    /// The address of the page in front, and where the words selected in it
    /// stand, once it has answered. None where its words may not be taken.
    pub fn over_spot_in_front(
        &self,
        _cx: &App,
    ) -> Option<(String, tokio::sync::oneshot::Receiver<Option<Spot>>)> {
        let id = self.open_page_id()?;
        let url = self.page_address(id)?;
        let spot = self.pages.borrow().task_spot(&self.store.link, id)?;
        Some((url, spot))
    }

    /// Goes back to words in a page: to the card that has this very address,
    /// else to a new one, and there to where they stood.
    pub fn over_go_to_spot(
        &mut self,
        url: String,
        spot: Spot,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.returning = None;
        let spot = spot.bounded();
        let mut cards = self.open_page_id().into_iter().chain(self.recent_list());
        if let Some(id) = cards.find(|&id| self.has_address(id, &url)) {
            self.return_to(id, url, spot);
            self.open_card(id, window, cx);
        } else {
            let page = Open::Page {
                url: url.clone(),
                title: String::new(),
            };
            let open = Intent::Open {
                content: page,
                origin: Origin::Field,
            };
            self.then_page(Ask::Edit(open), true, move |s, done, w, cx| {
                if let Some(id) = done.as_ref().and_then(|d| d.card) {
                    s.return_to(id, url, spot);
                }
                s.page_saved(Origin::Field, None, done, w, cx)
            });
        }
        cx.notify();
    }

    fn has_address(&self, id: CardId, url: &str) -> bool {
        matches!(self.card(id).map(|c| &c.kind), Some(CardKind::Page(_)))
            && !self.store.state.canvas.bindings.anonymous.contains(&id)
            && self.page_address(id).as_deref() == Some(url)
    }

    fn return_to(&mut self, card: CardId, url: String, spot: Option<Spot>) {
        self.returning = spot.map(|spot| Returning {
            card,
            url,
            spot,
            asked: Instant::now(),
            seen: false,
        });
    }

    /// Goes on to the words once their page is in front and has loaded. Any
    /// other page or card in between ends it. Looked at when the window is
    /// drawn, so nothing waits by itself.
    pub(super) fn find_spot(&mut self) {
        let Some(mut due) = self.returning.take() else {
            return;
        };
        if due.asked.elapsed() > PATIENCE {
            return;
        }
        if self.open_page_id() != Some(due.card) {
            // Before its card has come forward there is nothing to leave.
            if !due.seen {
                self.returning = Some(due);
            }
            return;
        }
        due.seen = true;
        let Some(page) = self.page_state(due.card).filter(|page| !page.loading) else {
            self.returning = Some(due);
            return;
        };
        if self.front.card != Some(due.card) || !self.front.tools.presented {
            self.returning = Some(due);
            return;
        }
        let there = self.page_address(due.card);
        if page.failed || !there.is_some_and(|at| one_document(&at, &due.url)) {
            return;
        }
        let ask = PageAsk::Spot {
            spot: due.spot.clone(),
            epoch: self.front.tools.epoch,
        };
        if self.pages.borrow().ask_page(due.card, ask).is_err() {
            self.returning = Some(due);
        }
    }

    /// The note the person has open.
    pub fn over_note(&self) -> Option<(zephium_core::product::ResourceId, String)> {
        self.note_in_sight()
    }

    /// Starts a round as long as the person's usual one, holds it or ends it.
    pub fn over_focus(&mut self, round: Round, cx: &mut Context<Self>) {
        match round {
            Round::Start => self.start_focus(self.focus_minutes(), None, cx),
            Round::Rest => self.toggle_focus(cx),
            Round::End => self.end_focus(cx),
        }
    }

    /// The page in front was loaded while its site was blocked otherwise.
    pub fn over_blocked(&mut self, cx: &mut Context<Self>) {
        self.reload_front(cx);
    }

    pub fn over_picture(&self, card: CardId) -> Option<Arc<RenderImage>> {
        self.board.borrow().media.picture(card)
    }

    pub fn over_icon(&self, site: &str) -> Option<Arc<RenderImage>> {
        self.board.borrow().media.site_icon(site)
    }

    pub fn over_waits(&self) -> Vec<Question> {
        let waits = self.waits().into_iter();
        waits
            .map(|need| {
                let told = need.told().replace('\n', " · ");
                let whole = told.chars().count() + need.asks.chars().count() <= WHOLE;
                let answers = need.answers.iter().filter(|_| whole);
                Question {
                    key: need.key.clone(),
                    lead: need.by.map_or(Lead::Sign(need.sign), Lead::Run),
                    asks: need.asks.clone(),
                    means: told.into(),
                    about: super::places::named(Some(need.about.clone()), Some(need.over.clone())),
                    answers: answers
                        .map(|(words, kind, _)| (words.clone(), *kind))
                        .collect(),
                }
            })
            .collect()
    }

    /// What agents do for the person or are done with. What waits for an
    /// answer is a question already.
    pub fn over_works(&self) -> Vec<Work> {
        use super::work::At as Stands;
        let jobs = self
            .jobs()
            .into_iter()
            .filter(|job| matches!(job.at, Stands::Working | Stands::Ready | Stands::Failed));
        jobs.map(|job| Work {
            run: job.id,
            title: job.title,
            going: job.at == Stands::Working,
            line: match (&job.at, job.line.is_empty()) {
                (Stands::Ready, true) => "Ready to read".into(),
                (Stands::Failed, true) => "It couldn’t go on".into(),
                _ => job.line,
            },
            lead: match (&job.doer, job.at) {
                (super::work::Doer::Agent(_), Stands::Working | Stands::Ready) => {
                    let maker = job.doer.maker();
                    maker.map_or(Lead::Sign(Sign::Agent), Lead::Maker)
                }
                (super::work::Doer::Workflow(_), Stands::Working | Stands::Ready) => {
                    Lead::Sign(Sign::Play)
                }
                _ => super::creature::leads(job.at.run()),
            },
        })
        .collect()
    }

    /// Asks an agent. The answer is this run's, in this window's workspace.
    pub fn over_ask(&self, words: &str, cx: &App) -> Task<Option<ResourceId>> {
        use zephium_host::cards::runs::{Request, RunAsk, MOST_WORDS};
        if words.len() > MOST_WORDS {
            return Task::ready(None);
        }
        let request = Request {
            spoken: false,
            does: false,
            picked: None,
            words: words.to_owned(),
            typed: true,
            selected: vec![],
            beside: false,
            workspace: false,
            workflows: vec![],
            before: vec![],
            aside: false,
            after: None,
        };
        let asked = self.store.link.ask(Ask::Run(RunAsk::Start(request)));
        cx.background_spawn(async move {
            match asked.settled.await {
                Ok(Outcome::Done(done)) => done.run.map(|key| key.run),
                _ => None,
            }
        })
    }

    /// How far a run is, and what it answered.
    pub fn over_told(&self, run: ResourceId) -> Option<Told> {
        self.store.state.runs.entries.get(&run).map(|row| told(row))
    }

    /// Its answer was read over the other apps, so nothing here has to say
    /// that it is there.
    pub fn over_read(&self, run: ResourceId) {
        use zephium_core::product::Intent;
        self.enqueue(Ask::Edit(Intent::Reviewed(run)));
    }

    /// A page of this window's workspace.
    pub fn over_found(&self, card: CardId) -> Option<Found> {
        let url = self.store.address(card)?.to_owned();
        let title = self.card(card).map(|card| card.title.to_string());
        let page = Thing::new(What::Page(url.clone()), title.unwrap_or_default(), 0.);
        let mut page = Found::from(&page);
        page.url = Some(url);
        Some(page)
    }

    /// Does what was picked. What stays behind the person's back says whether
    /// it was done.
    pub fn over_act(
        &mut self,
        deed: Deed,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Task<bool>> {
        let pick = match deed {
            Deed::Return {
                url,
                spot: Some(spot),
            } => {
                self.over_go_to_spot(url, spot, window, cx);
                return None;
            }
            Deed::Return { url, spot: None } => Pick::Go(url),
            Deed::Go(what) => match what {
                What::Page(url) | What::Site(url) => Pick::Go(url),
                What::Card(room, card) if Some(room) == self.workspace() => Pick::Card(card),
                What::Card(room, card) => Pick::Away(room, card),
                What::Own(app) => Pick::App(app),
                What::Workspace(room) => Pick::Workspace(room),
                What::Note(note) => Pick::Notebook(note),
                What::Task(task) => {
                    self.need_act(&Act::Task(task), window, cx);
                    return None;
                }
                What::Workflow(flow) => Pick::Workflow(flow),
                What::Command("focus") => {
                    self.over_focus(Round::Start, cx);
                    return None;
                }
                What::Command(id) => Pick::Browser(KNOWN.iter().find(|k| k.id == id)?.id),
                What::Search { url, words } => Pick::Search { url, words },
                What::Focus(minutes) => Pick::Focus(minutes),
                // Those are the computer's, the launcher's own or need no
                // window.
                What::App(_)
                | What::Copied(_)
                | What::File(_)
                | What::Files
                | What::Download(_)
                | What::Answer(_)
                | What::Turn(..)
                | What::Do(_)
                | What::NewTask(_)
                | What::Ask(_)
                | What::NewNote(_) => return None,
                What::Run(run) => {
                    self.open_work(run, window, cx);
                    return None;
                }
            },
            Deed::Ask(words) => Pick::Agent(words),
            Deed::Behind(url) => {
                let page = Open::Page {
                    url,
                    title: String::new(),
                };
                let open = Intent::Open {
                    content: page,
                    origin: Origin::Field,
                };
                return Some(self.over_kept(Ask::Edit(open), cx));
            }
            Deed::With(found, doing) => {
                self.over_with(*found, doing, window, cx);
                return None;
            }
            Deed::Settings(group) => {
                self.show_settings(group, cx);
                return None;
            }
            Deed::Answer(key, name) => {
                // Only the very question that was read: its key has its
                // number, and the answer is found by its words.
                let need = self.waits().into_iter().find(|need| need.key == key)?;
                let mut answers = need.answers.into_iter();
                let (.., act) = answers.find(|(words, ..)| *words == name)?;
                self.need_act(&act, window, cx);
                return None;
            }
            Deed::See(key) => {
                let need = self.waits().into_iter().find(|need| need.key == key);
                let run = key.strip_prefix(RUN).and_then(ResourceId::parse);
                match need.and_then(|need| need.opens).or(run.map(Act::Open)) {
                    Some(act) => self.need_act(&act, window, cx),
                    None => self.show_bell(cx),
                }
                return None;
            }
            Deed::Note(_) | Deed::Task(_) => return None,
        };
        self.pick_spoken(pick, window, cx);
        None
    }

    /// What only a window can do with a thing.
    fn over_with(
        &mut self,
        found: Found,
        doing: Doing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match (doing, found.what) {
            (Doing::Beside, What::Card(room, card)) if Some(room) == self.workspace() => {
                self.over_beside(card, window, cx);
            }
            (Doing::Beside, _) => {
                let Some(url) = found.url else { return };
                let page = Open::Page {
                    url,
                    title: found.name,
                };
                let open = Intent::Open {
                    content: page,
                    origin: Origin::Field,
                };
                self.then(Ask::Edit(open), |this, done, window, cx| {
                    if let Some(card) = done.and_then(|done| done.card) {
                        this.over_beside(card, window, cx);
                    }
                });
            }
            (Doing::Close, What::Card(_, card)) => self.remove(vec![card], window, cx),
            (Doing::Place, What::File(path)) => {
                if self.place != Place::Canvas {
                    self.go_back(window, cx);
                }
                let middle = window.viewport_size() / 2.;
                let at = gpui::point(middle.width, middle.height);
                self.drop_files(vec![path.into()], at, window, cx);
            }
            _ => {}
        }
    }

    /// Next to the page in front, or in front when there is none.
    fn over_beside(&mut self, card: CardId, window: &mut Window, cx: &mut Context<Self>) {
        match self.open_page_id() {
            Some(front) if front != card => self.put_beside(card, window, cx),
            _ => self.open_card(card, window, cx),
        }
    }

    /// It answers here, however the window itself stands: it may be covered.
    pub(super) fn over_kept(&self, ask: Ask, cx: &Context<Self>) -> Task<bool> {
        let settled = self.store.link.ask(ask).settled;
        cx.background_spawn(async move { matches!(settled.await, Ok(Outcome::Done(_))) })
    }
}

/// A task as it was written in one line, for this workspace.
pub fn task(
    words: &str,
    today: zephium_core::tasks::Date,
    room: Option<zephium_core::product::WorkspaceId>,
) -> Option<zephium_core::product::Task> {
    let written = super::places::words::read(words, today);
    if written.title.is_empty() || written.labels.len() > 32 {
        return None;
    }
    let mut task = super::connect::written_task(&written, today, false);
    task.context.workspace = room;
    Some(task)
}

/// Tasks for today, each with its hour.
pub fn due(
    tasks: &[zephium_core::product::TaskSummary],
    today: zephium_core::tasks::Date,
) -> Vec<Found> {
    tasks
        .iter()
        .map(|task| {
            let when = match &task.time {
                _ if task.due.is_some_and(|due| due < today) => "Overdue".into(),
                Some(time) => time.clone(),
                None => String::new(),
            };
            let thing = Thing::new(What::Task(task.id), task.title.clone(), 0.).detail(when);
            Found::from(&thing)
        })
        .collect()
}

/// Work that waits, as far as it is known without a window. What it asks is
/// read and answered in one.
pub fn waiting(waits: &[(zephium_core::product::Attention, String)]) -> Vec<Question> {
    use zephium_core::product::Attention::{Decision, Due, Inbox, Review};
    let question = |(what, name): &(_, String)| {
        let (run, asks) = match what {
            Decision(run) => (run, format!("“{name}” waits for your answer")),
            Review(run) => (run, format!("“{name}” is ready for you to look at")),
            Due(_) | Inbox(_) => return None,
        };
        Some(Question {
            key: format!("{RUN}{run}").into(),
            lead: Lead::Sign(Sign::Agent),
            asks: asks.into(),
            means: SharedString::default(),
            about: SharedString::default(),
            answers: Vec::new(),
        })
    };
    waits.iter().filter_map(question).collect()
}

/// Puts the look of this space on, for when no window does.
pub fn wear(
    settings: &zephium_host::settings::Settings,
    space: Option<zephium_core::product::SpaceId>,
    cx: &mut gpui::App,
) {
    super::places::settings::themes::wear(settings, space, cx);
}

/// The day it is for the person.
pub fn today() -> zephium_core::tasks::Date {
    use zephium_core::tasks::Date;
    let now = jiff::Zoned::now().date();
    let own = (|| {
        let year = now.year().try_into().ok()?;
        let (month, day) = (now.month().try_into().ok()?, now.day().try_into().ok()?);
        Date::new(year, month, day)
    })();
    own.or(Date::new(2000, 1, 1))
        .unwrap_or_else(|| unreachable!("the first of January is a day"))
}

/// How far a run is, and what it answered. No window is needed for it.
pub fn told(row: &zephium_host::cards::runs::RunView) -> Told {
    let words = row.answer.and(row.document.as_ref());
    let words = words.map(|doc| super::connect::agent::words_of(doc));
    let read = row.document.iter().flat_map(|doc| &doc.sources);
    let pages = read.filter_map(|source| {
        let (url, title) = source.page.as_ref()?;
        let page = Thing::new(What::Page(url.clone()), title.clone(), 0.);
        let mut page = Found::from(&page);
        page.url = Some(url.clone());
        Some(page)
    });
    Told {
        words: words.unwrap_or_else(|| row.streaming.to_string()),
        line: super::connect::agent::said_of(row),
        going: row.live,
        waits: row.live && (row.permission.is_some() || row.needs_page.is_some()),
        pages: pages.collect(),
    }
}

/// A run in a line, for where no window tells of it.
pub fn work(row: &zephium_host::cards::runs::RunView) -> Work {
    let told = super::connect::agent::said_of(row);
    let failed = !row.live && row.error.is_some();
    Work {
        run: row.key.run,
        title: row
            .words
            .lines()
            .next()
            .unwrap_or_default()
            .to_owned()
            .into(),
        going: row.live,
        line: match row.live || failed {
            true => told,
            false => "Ready to read".into(),
        },
        lead: Lead::Sign(if failed { Sign::Warning } else { Sign::Agent }),
    }
}
