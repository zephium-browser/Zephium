//! What a window gives the launcher, which lies over any app, and does for
//! it. The launcher keeps nothing of a window but what it draws.

use std::sync::Arc;

use gpui::{AppContext as _, Context, RenderImage, SharedString, Task, Window};
use zephium_core::notes::{NoteCall, NoteResponse};
use zephium_find::words::Reader;
use zephium_find::{Found, Named, Thing, What};
use zephium_host::contract::Outcome;
use zephium_host::product::Book;
use zephium_ui::parts::Lead;

use super::field::Pick;
use super::places::keys::KNOWN;
use super::places::Act;
use super::Shell;
use crate::launcher::{Deed, Question};
use crate::model::{Ask, CardId, CardKind, Intent, Open, Origin, ResourceId};

/// The longest question that is answered without opening it. A yes is only
/// offered beside all that it is a yes to.
const WHOLE: usize = 150;

/// The app's own commands, by the names they have in Settings.
pub fn commands() -> Named {
    let own = KNOWN.iter().filter(|k| {
        matches!(k.group, "Pages" | "Places" | "Window")
            && !matches!(
                k.id,
                "launcher.toggle"
                    | "tab.close"
                    | "url.focus"
                    | "tab.recent.next"
                    | "tab.recent.previous"
            )
    });
    let thing = |k: &super::places::keys::Known| Thing::new(What::Command(k.id), k.name, 20.);
    Named(own.map(thing).collect())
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
                    about: need.about.clone(),
                    answers: answers
                        .map(|(words, kind, _)| (words.clone(), *kind))
                        .collect(),
                }
            })
            .collect()
    }

    pub fn over_due(&self) -> Vec<Found> {
        let today = self.today();
        let due = self.due_today().into_iter().filter(|task| !task.is_over());
        due.map(|task| {
            let late = task.due.is_some_and(|due| due < today);
            let when = match task.time {
                _ if late => "Overdue".into(),
                Some(time) => time,
                None => SharedString::default(),
            };
            Found::from(&Thing::new(What::Task(task.id), task.title, 0.).detail(when))
        })
        .collect()
    }

    /// Does what was picked. What stays behind the person's back, a note, a
    /// task or a page for later, says whether it was kept.
    pub fn over_act(
        &mut self,
        deed: Deed,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Task<bool>> {
        let pick = match deed {
            Deed::Go(what) => match what {
                What::App(_) | What::File(_) | What::Answer(_) => return None,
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
                What::Command(id) => Pick::Browser(KNOWN.iter().find(|k| k.id == id)?.id),
                What::Search { url, words } => Pick::Search { url, words },
                What::Focus(minutes) => Pick::Focus(minutes),
                What::NewTask(words) => return Some(self.over_task(&words, cx)),
            },
            Deed::Ask(words) => Pick::Agent(words),
            Deed::Note(words) => {
                let kept = self.store.link.book(Book::Call(NoteCall::Create {
                    request_id: ResourceId::generate().to_string(),
                    // A note is found by its first heading.
                    markdown: format!("# {words}\n"),
                }));
                return Some(cx.background_spawn(async move {
                    matches!(kept.await, Ok(NoteResponse::Applied { .. }))
                }));
            }
            Deed::Task(words) => return Some(self.over_task(&words, cx)),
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
                let need = self.waits().into_iter().find(|need| need.key == key)?;
                match need.opens {
                    Some(act) => self.need_act(&act, window, cx),
                    None => self.bring(super::places::Panel::Needs, cx),
                }
                return None;
            }
        };
        self.pick_spoken(pick, window, cx);
        None
    }

    fn over_task(&self, words: &str, cx: &Context<Self>) -> Task<bool> {
        let written = super::places::words::read(words, self.today());
        if written.title.is_empty() || written.labels.len() > 32 {
            return Task::ready(false);
        }
        let task = self.written_task(&written, false);
        self.over_kept(Ask::Edit(Intent::SaveTask(Box::new(task))), cx)
    }

    /// It answers here, however the window itself stands: it may be covered.
    fn over_kept(&self, ask: Ask, cx: &Context<Self>) -> Task<bool> {
        let settled = self.store.link.ask(ask).settled;
        cx.background_spawn(async move { matches!(settled.await, Ok(Outcome::Done(_))) })
    }
}
