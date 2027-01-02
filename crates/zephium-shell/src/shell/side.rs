//! Home in the card: who is at work, the space, its workspaces with what is
//! in the open one, and the apps. What it shows is built here from the
//! window's projection and drawn by `zephium_ui::parts::sidebar`.

mod carry;
mod days;
mod drag;
mod menus;
mod names;
mod outline;
mod peek;
mod spaces;
mod subjects;
mod swipe;
use outline::Outline;
use swipe::Swipe;
use zephium_canvas::model::Selection;

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    div, point, px, AnyElement, AppContext as _, Context, Div, Entity, FocusHandle,
    InteractiveElement, IntoElement, KeyDownEvent, MouseButton, ParentElement, Pixels, RenderImage,
    ScrollHandle, SharedString, Stateful, Styled, Window, WindowControlArea,
};
use gpui_component::input::InputState;
use zephium_ui::parts::sidebar::{
    OutlineKey, RowKey, Sidebar, SidebarActions, SidebarApp, SidebarModel, SidebarRow, Told,
};
use zephium_ui::parts::tools::DoingRow;
use zephium_ui::parts::{AppIcon, Lead, RunState, Turning};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{size, ActiveLook as _};

use super::board::run_state as card_run;
use super::field::card_sign;
use super::menu::Subject;
use super::places::{PlaceIntent, TaskRow, TaskState};
use super::tools::SideLayer;
use super::{creature, Chrome, Place, Shell};
use crate::model::{self as m, CardId, CardKind, ResourceId, WorkspaceId};
use zephium_host::contract::{Content, WorkspaceRow};

pub(super) use names::{chosen, NO_TITLE};
use peek::quick_look;
pub(super) use zephium_ui::parts::sidebar::keys;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Renaming {
    Item(CardId),
    Workspace(WorkspaceId),
    Space(m::SpaceId),
}

pub struct SideState {
    /// Apps by their place, and what a picture says of them.
    #[cfg(test)]
    pub(super) pretends: Vec<(usize, &'static str)>,
    #[cfg(test)]
    pub(super) top: bool,
    #[cfg(test)]
    pub(super) tells: Vec<(usize, &'static str, &'static str)>,
    pub renaming: Option<(Renaming, Entity<InputState>, gpui::Subscription)>,
    sound: Arc<std::collections::BTreeMap<ResourceId, bool>>,
    pub(super) layer: Entity<SideLayer>,
    selection: Selection,
    laid_out: bool,
    drag: Option<drag::Drag>,
    /// What is held over the window while it is dragged out of the card.
    lifted: Option<AnyElement>,
    targets: zephium_ui::parts::sidebar::DropAreas,
    outline: Outline,
    /// The months whose days show.
    months: std::collections::HashSet<u32>,
    /// The subjects the person was in. What was unfolded stays so.
    been: RefCell<std::collections::HashSet<u128>>,
    /// Which rows hold something, and whether it shows, as last drawn.
    shown: RefCell<HashMap<RowKey, bool>>,
    swipe: Swipe,
    swipe_frame: bool,

    dropped: bool,
    pub pinned: Option<WorkspaceId>,
    /// The pinned place that is looked into, and the wait before it.
    glance: (Option<ResourceId>, Option<gpui::Task<()>>),
    /// The pictures of the workspaces.
    covers: HashMap<WorkspaceId, Arc<RenderImage>>,
    previewing: Option<u128>,
    warm: Option<std::time::Instant>,
    /// The keyboard's place while the sidebar has it.
    pub focus: FocusHandle,
    /// Everything in the card, whichever tool it is.
    pub(super) card_focus: FocusHandle,
    cursor: Option<RowKey>,
    pub(super) list: ScrollHandle,
    /// What was last scrolled into view, so the person can scroll away.
    revealed: Rc<std::cell::Cell<Option<RowKey>>>,
    /// The note named like its workspace, as it was read, and what it says
    /// first.
    namesake: (Namesake, Option<gpui::Task<()>>),
    /// A workspace to rename once the window has moved into it.
    rename_on_arrival: Option<WorkspaceId>,
    /// The apps' icons, each made once from its picture.
    icons: RefCell<crate::media::Cache<ResourceId, (Arc<RenderImage>, AppIcon), { 1 << 20 }>>,
}

type Namesake = (Option<(CardId, i64)>, Option<SharedString>);

impl SideState {
    /// Something from it is in the hand.
    pub(super) fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// The card is away, and nothing in it is halfway any more.
    pub(super) fn put_away(&mut self) {
        self.swipe.hide();
        self.laid_out = false;
        self.lifted = None;
    }

    // A camera move also notifies the canvas. Only a new selection changes the rows.
    pub(super) fn follow_selection(&mut self, selection: &Selection) -> bool {
        if selection.focus == self.selection.focus && selection.ids == self.selection.ids {
            return false;
        }
        self.selection.clone_from(selection);
        true
    }

    pub(super) fn new(
        cx: &mut Context<Shell>,
        choices: zephium_core::preferences::PreferenceValue,
    ) -> Self {
        let focus = cx.focus_handle();
        let owner = cx.weak_entity();
        let layer = cx.new(|_| SideLayer(owner));
        Self {
            #[cfg(test)]
            pretends: Vec::new(),
            #[cfg(test)]
            top: false,
            #[cfg(test)]
            tells: Vec::new(),
            renaming: None,
            sound: Default::default(),
            layer,
            selection: Selection::default(),
            laid_out: false,
            drag: None,
            lifted: None,
            targets: Default::default(),
            outline: Outline::load(choices),
            months: Default::default(),
            been: Default::default(),
            shown: Default::default(),
            swipe: Swipe::default(),
            swipe_frame: false,

            dropped: false,
            pinned: None,
            glance: (None, None),
            covers: HashMap::new(),
            warm: None,
            previewing: None,
            focus,
            card_focus: cx.focus_handle(),
            cursor: None,
            list: ScrollHandle::default(),
            revealed: Default::default(),
            namesake: Default::default(),
            rename_on_arrival: None,

            icons: RefCell::default(),
        }
    }
}

pub(super) fn workspace_key(id: WorkspaceId) -> RowKey {
    RowKey::Workspace(u128::from_be_bytes(id.bytes()))
}

pub(super) fn card_key(id: CardId) -> RowKey {
    RowKey::Item(OutlineKey::Record(super::canvas_id(id)))
}

/// "(3) Inbox": how a page says that something new is in it.
fn counts(title: &str) -> bool {
    let inside = title
        .split_once('(')
        .and_then(|(_, rest)| rest.split_once(')'));
    inside.is_some_and(|(n, _)| {
        let n = n.trim_end_matches('+');
        (1..=3).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_digit())
    })
}

impl Shell {
    pub(super) fn save_scroll(&self) {
        let offset = f32::from(-self.side.list.offset().y).round() as u32;
        if offset != self.store.state.places.sidebar_scroll {
            self.enqueue(m::Ask::SidebarScroll(offset));
        }
    }
    pub(super) fn restore_scroll(&mut self) {
        self.side.cursor = None;
        self.side.revealed.set(None);
        self.side.previewing = None;
        self.side.list.set_offset(point(
            px(0.),
            -px(self.store.state.places.sidebar_scroll as f32),
        ));
    }
    pub(super) fn sound_changed(&mut self) -> bool {
        let now = self.store.link.feeds().app_sound.borrow().clone();
        if Arc::ptr_eq(&self.side.sound, &now) {
            return false;
        }
        self.side.sound = now;
        true
    }
    fn side_apps(&self) -> Vec<SidebarApp> {
        let board = self.board.borrow();
        let sound = self.store.link.feeds().app_sound.borrow();
        let apps = self
            .store
            .state
            .places
            .apps
            .iter()
            .enumerate()
            .map(|(i, app)| {
                let site = crate::media::site(&app.url);
                let pages = self.store.state.canvas.app_pages.iter();
                let mut pages = pages.filter(|p| p.app == app.id);
                let selected = self
                    .open_page_id()
                    .and_then(|id| self.store.state.canvas.app(id))
                    .is_some_and(|p| p.app == app.id);
                // What it told while the person was elsewhere, or counts in
                // its own title.
                let told = self
                    .page_notices
                    .iter()
                    .any(|row| Some(row.site()) == site.as_deref());
                let news = !selected && (told || pages.any(|p| p.open && counts(&p.title)));
                SidebarApp {
                    shortcut: if i < 8 {
                        self.keys_of(&format!("tab.select.{}", i + 1))
                    } else if i + 1 == self.store.state.places.apps.len() {
                        self.keys_of("tab.select.last")
                    } else {
                        None
                    },
                    name: app.title.clone().into(),
                    icon: board.site_icon(site.as_deref().unwrap_or("")).map_or_else(
                        || {
                            self.side
                                .icons
                                .borrow_mut()
                                .get(&app.id)
                                .map(|(_, icon)| icon.clone())
                                .unwrap_or_else(|| AppIcon::Letter(app.title.clone().into()))
                        },
                        |picture| self.app_icon(app.id, picture),
                    ),
                    selected,
                    open: self
                        .store
                        .state
                        .canvas
                        .app_pages
                        .iter()
                        .any(|p| p.app == app.id && p.open),
                    sound: sound.get(&app.id) == Some(&true)
                        && !self
                            .store
                            .state
                            .canvas
                            .app_pages
                            .iter()
                            .any(|p| p.app == app.id && p.muted),
                    key: u128::from_be_bytes(app.id.bytes()),
                    news,
                }
            });
        #[cfg(test)]
        let apps = apps.map(|mut app| {
            let at = self.store.state.places.apps.iter();
            let at = at.map(|a| u128::from_be_bytes(a.id.bytes()));
            let at = at.enumerate().find(|(_, key)| *key == app.key);
            for (n, says) in &self.side.pretends {
                if at.is_some_and(|(i, _)| i == *n) {
                    app.open |= matches!(*says, "open" | "front");
                    app.selected |= *says == "front";
                    app.news |= *says == "news";
                }
            }
            app
        });
        apps.collect()
    }

    /// The last things the pinned places told, the newest first.
    fn pins_told(&self) -> Vec<Told> {
        const MOST: usize = 2;
        let apps = &self.store.state.places.apps;
        let board = self.board.borrow();
        let lead = |app: usize| {
            let site = apps.get(app).and_then(|app| crate::media::site(&app.url));
            let picture = site.and_then(|site| board.site_icon(&site));
            picture.map_or(Lead::Sign(Sign::Bell), Lead::Picture)
        };
        #[cfg(test)]
        if !self.side.tells.is_empty() {
            let told = self.side.tells.iter().map(|(app, words, when)| Told {
                app: *app,
                lead: lead(*app),
                words: (*words).into(),
                when: Some((*when).into()),
            });
            return told.collect();
        }
        let rows = self.page_notices.iter().rev().filter_map(|row| {
            let of = |app: &zephium_core::product::App| {
                crate::media::site(&app.url).as_deref() == Some(row.site())
            };
            let app = apps.iter().position(of)?;
            let (title, body) = (row.text.title.trim(), row.text.body.trim());
            let words = match (title.is_empty(), body.is_empty()) {
                (false, false) => format!("{title}: {body}"),
                _ => format!("{title}{body}"),
            };
            let when = crate::pages::workflows::Clock::local_at(row.at);
            Some(Told {
                app,
                lead: lead(app),
                words: words.into(),
                when: when.map(|(_, minute)| super::places::words::clock(minute).into()),
            })
        });
        rows.take(MOST).collect()
    }

    fn app_icon(&self, app: ResourceId, picture: Arc<RenderImage>) -> AppIcon {
        let mut icons = self.side.icons.borrow_mut();
        match icons.get(&app) {
            Some((of, icon)) if Arc::ptr_eq(of, &picture) => icon.clone(),
            _ => {
                let icon = AppIcon::drawn(picture.clone());
                let size = crate::media::bytes(&picture);
                icons.insert(app, (picture, icon.clone()), size, drop);
                icon
            }
        }
    }

    fn workspace_row(
        &self,
        workspace: &WorkspaceRow,
        name: SharedString,
        run: Option<RunState>,
    ) -> SidebarRow {
        let here = Some(workspace.id) == self.workspace();
        let day = workspace.day.filter(|_| !self.store.link.private);
        let lead = if workspace.day.is_some() && day.is_none() {
            Lead::Sign(Sign::Private)
        } else if day.is_some() {
            Lead::Sign(Sign::Today)
        } else {
            self.workspace_lead(workspace, &name)
        };
        let cover = workspace
            .day
            .is_none()
            .then(|| self.cover(workspace, &name));
        let mut row = SidebarRow::new(workspace_key(workspace.id), name, lead);
        if cover.is_some() {
            let going_on = self.going_on(workspace.id);
            row.about = going_on.map(|(_, said)| said).or_else(|| {
                let pages = workspace.pages.iter().take(3);
                let pages: Vec<&str> = pages.map(|page| &**page).collect();
                (!pages.is_empty()).then(|| pages.join(", ").into())
            });
            row.cover = cover;
        }
        row.moves = workspace.day.is_none();
        row.described = workspace.day.is_none() && workspace.name.is_empty();
        row.strong = here;
        row.run = run;
        row.asks = match run.map(creature::leads) {
            Some(Lead::By(RunState::Waiting, who)) => Some(who),
            _ => None,
        };
        row.end = day.and_then(|day| short_day(&day.to_string()));
        row
    }

    /// Everything the workspace in front holds, in its order. A program from
    /// outside is here while it works; what it left stands for itself. An agent
    /// that was put away, or that another went on from, is not here.
    fn outline_rows(&self, ids: &[CardId]) -> Vec<SidebarRow> {
        let canvas = &self.store.state.canvas;
        let cards = canvas.cards.iter().map(|c| (c.id, c.as_ref()));
        let cards: HashMap<_, _> = cards.collect();
        ids.iter()
            .filter(|id| !self.working.away.contains(id))
            .filter_map(|&id| {
                let card = canvas.run_cards.get(&id);
                if card.is_some_and(|card| self.is_of_chat(card)) {
                    return None;
                }
                let card = card.or_else(|| cards.get(&id).copied())?;
                // A program that only looked has nothing to show. What it left
                // stands for itself.
                if self.is_visit(id) && !self.working.rows.contains_key(&id) {
                    return None;
                }
                let mut row = self.card_row(card);
                row.moves = true;
                // The workspace has its name already.
                if row.name.trim() == canvas.workspace.name.trim()
                    && let Some(says) = self.note_says(card)
                {
                    row.name = says;
                }
                if let Some(told) = self.working.rows.get(&id) {
                    row.kind = "coding agent";
                    row.name = told.name.clone();
                    row.described = false;
                    row.lead = Lead::Maker(told.maker);
                    row.run = told.run;
                    row.end = told.end.clone();
                    row.chosen = self.working.chosen == Some(id);
                } else if let CardKind::AgentSession(run) = card.kind {
                    row.kind = "agent";
                    let state = self
                        .running
                        .as_ref()
                        .filter(|_| self.connected.agent.key.is_some_and(|k| k.run == run))
                        .map_or(RunState::Done, |r| run_state(&r.view.now));
                    row.lead = creature::leads(state);
                }
                Some(row)
            })
            .collect()
    }

    /// What a note says after its name, where that is the name of the
    /// workspace.
    fn note_says(&self, card: &m::Card) -> Option<SharedString> {
        let (of, says) = &self.side.namesake.0;
        says.clone()
            .filter(|_| *of == Some((card.id, card.changed)))
    }

    /// Reads that, once for as long as the note stays as it is.
    pub(super) fn read_namesake(&mut self, cx: &mut Context<Self>) {
        let name = self.store.state.canvas.workspace.name.trim();
        let mut notes = self.cards().iter();
        let note = notes.find(|card| {
            matches!(card.kind, CardKind::Note(_)) && !name.is_empty() && card.title.trim() == name
        });
        let of = note.map(|card| (card.id, card.changed));
        if self.side.namesake.0 .0 == of {
            return;
        }
        let works = of.map(|(card, _)| {
            let read = self.store.link.content(card);
            cx.spawn(async move |this, cx| {
                let Ok(Content::Note(text)) = read.await else {
                    return;
                };
                let _ = this.update(cx, |this, cx| {
                    let known = &mut this.side.namesake.0;
                    if known.0 == of {
                        known.1 = super::whole::first_line_of(&text);
                        cx.notify();
                    }
                });
            })
        });
        self.side.namesake = ((of, None), works);
    }

    pub(super) fn card_row(&self, card: &m::Card) -> SidebarRow {
        let board = self.board.borrow();
        let id = card.id;
        let face = board.faces.get(&id);
        let site = face
            .and_then(|face| face.site.clone())
            .or_else(|| self.store.address(id).and_then(crate::media::site));
        let title = face
            .map(|face| face.title.to_string())
            .filter(|title| !title.trim().is_empty())
            .or_else(|| (!card.title.trim().is_empty()).then(|| card.title.clone()));
        let (title, described) = match (title, &card.kind) {
            (Some(title), CardKind::Note(_)) if title == "Note" => ("Empty note".into(), true),
            (Some(title), CardKind::Page(_)) => match &site {
                Some(site) => (
                    zephium_core::item::title_without_site(&title, site).to_owned(),
                    false,
                ),
                None => (title, false),
            },
            (Some(title), _) => (title, false),
            (None, CardKind::Note(_)) => ("Empty note".into(), true),
            (None, CardKind::Page(_)) => (
                site.as_ref()
                    .map_or_else(|| "Page".into(), ToString::to_string),
                true,
            ),
            (None, CardKind::Answer(_)) => ("Answer".into(), true),
            (None, CardKind::AgentSession(_)) => ("Agent".into(), true),
            (None, _) => ("File".into(), true),
        };
        let run = board.runs.get(&id).map(|(state, _)| card_run(*state));
        // An agent at work leads with its state; once done, the card is
        // itself again.
        let lead = match run.filter(|run| *run != RunState::Done) {
            Some(run) => creature::leads(run),
            None if face.is_some_and(|f| f.pdf) => Lead::Sign(Sign::Pdf),
            None => board
                .icon(id, site.as_deref())
                .map_or(Lead::Sign(card_sign(&card.kind)), Lead::Picture),
        };
        let name = if self.store.unsaved_edits(card) {
            format!("Unsaved · {title}")
        } else {
            title
        };
        let mut row = SidebarRow::new(card_key(id), name, lead);
        row.described = described;
        if let Some(address) = self.store.address(id) {
            row.address = address.to_owned().into();
        }
        row.indicators = super::capture::signs(self.page_devices(id));
        if self.shown_card() != Some(id)
            && let Some(line) = board.interruptions.get(&id)
        {
            row.name = line.words.into();
            row.described = false;
        }
        if let Some(page) = self.page_state(id).filter(|p| p.audible) {
            let sign = if page.muted {
                Sign::SoundOff
            } else {
                Sign::Sound
            };
            row.lead = Lead::Sign(sign);
        }
        row.kind = match card.kind {
            CardKind::Page(_) => "page",
            CardKind::Note(_) => "note",
            CardKind::Task(_) => "task",
            CardKind::Image(_) | CardKind::Piece(_) => "picture",
            CardKind::File(_) => "file",
            CardKind::Answer(_) => "answer",
            _ => "card",
        };
        row
    }

    /// Everything the sidebar shows, as plain values.
    pub(super) fn sidebar_model(&self, window: &Window, cx: &gpui::App) -> SidebarModel {
        let places = &self.store.state.places;
        let runs = self.workspace_runs();
        let rows = self.workspace_names().map(|(workspace, name)| {
            let run = runs.get(&workspace.id).copied();
            let mut row = self.workspace_row(workspace, name, run);
            if Some(workspace.id) == self.workspace() {
                self.fill_open(&mut row, workspace.id);
            }
            row
        });
        let mut rows: Vec<_> = rows.collect();
        outline::distinguish(&mut rows, &places.active);
        self.rest_unused(&mut rows);
        let named = rows.iter().position(|row| row.moves);
        if let Some(at) = named {
            let head = SidebarRow::new(
                RowKey::Head(0),
                self.tr("Workspaces"),
                Lead::Sign(Sign::Canvas),
            );
            rows.insert(at, head);
        }
        let mut days = self.day_rows();
        if let Some(here) = self.workspace().filter(|w| self.is_past(*w)) {
            let key = days::day_key(here);
            let months = days.iter_mut().flat_map(|row| match row.key {
                RowKey::Month(_) => row.inside.iter_mut().collect(),
                _ => vec![row],
            });
            if let Some(row) = months.into_iter().find(|row| row.key == key) {
                row.strong = true;
                self.fill_open(row, here);
            }
        }
        rows.extend(days);
        // A private window begins with nothing, so it lists nothing.
        if self.store.link.private && self.cards().is_empty() {
            rows.clear();
        }
        fn folds(rows: &[SidebarRow], shown: &mut HashMap<RowKey, bool>) {
            for row in rows {
                shown.extend(row.arrow.map(|open| (row.key, open)));
                folds(&row.inside, shown);
            }
        }
        let mut shown = self.side.shown.borrow_mut();
        shown.clear();
        folds(&rows, &mut shown);
        drop(shown);
        let space = places
            .spaces
            .iter()
            .find(|space| space.id == self.store.state.places.space);
        let current = self.workspace();
        let keyboard = self.side.focus.is_focused(window) && window.last_input_was_keyboard();
        let mut model = SidebarModel {
            width: Some(self.tools.width()),
            // The person's apps stay with the person.
            apps: if self.store.link.private {
                Vec::new()
            } else {
                self.side_apps()
            },
            #[cfg(test)]
            apps_last: !self.side.top,
            #[cfg(not(test))]
            apps_last: true,
            told: self.pins_told(),
            space: match space {
                _ if self.store.link.private => "Private".into(),
                Some(space) => space.name.clone().into(),
                None => "".into(),
            },
            rows,
            current: current.map(|w| u128::from_be_bytes(w.bytes())),
            cursor: self.side.cursor.filter(|_| keyboard),
            menu: match self.menu_subject(cx) {
                Some(Subject::Row(key)) => Some(key),
                _ => None,
            },
            renaming: self
                .side
                .renaming
                .as_ref()
                .and_then(|(what, _, _)| match what {
                    Renaming::Workspace(w) => Some(workspace_key(*w)),
                    Renaming::Space(_) => None,
                    Renaming::Item(id) => Some(card_key(*id)),
                }),
            private: self.store.link.private,
            new_keys: None,
        };
        // One thing is chosen: what the window shows, or else where you are.
        if self.places.open.is_some() || model.apps.iter().any(|app| app.selected) {
            model.rows.iter_mut().for_each(unchoose);
        } else if model.chosen().is_none()
            && let Some(here) = current
            && let Some(row) = find_mut(&mut model.rows, &|key| {
                key == workspace_key(here) || key == days::day_key(here)
            })
        {
            row.chosen = true;
        }
        model
    }

    /// Everything in the workspace in front, under its row.
    fn fill_open(&self, row: &mut SidebarRow, id: WorkspaceId) {
        let selection = &self.side.selection;
        self.fill_outline(row, id);
        for child in &mut row.inside {
            if let RowKey::Item(OutlineKey::Record(id)) = child.key {
                // Whoever is spoken to stands out, not what was chosen for it
                // to be given.
                let spoken = self.working.chosen;
                child.selected =
                    self.place == Place::Canvas && spoken.is_none() && selection.ids.contains(&id);
                child.chosen = self.front_card() == Some(id.into()) || spoken == Some(id.into());
            }
        }
        // Whoever works here tells it with its own row.
        if row.arrow == Some(true) {
            row.run = None;
        }
        self.join_rows(&mut row.inside);
        row.inside = self.by_subject(std::mem::take(&mut row.inside));
    }

    /// Pages that are open beside each other share the row of the first.
    fn join_rows(&self, rows: &mut Vec<SidebarRow>) {
        let Some(first) = self.place.card() else {
            return;
        };
        let at = |rows: &[SidebarRow], id| rows.iter().position(|row| row.key == card_key(id));
        for id in self.beside_cards().into_iter().filter(|id| *id != first) {
            if let (Some(from), Some(_)) = (at(rows, id), at(rows, first)) {
                let mate = rows.remove(from);
                if let Some(to) = at(rows, first) {
                    rows[to].beside.push(mate);
                }
            }
        }
        if let Some(row) = at(rows, first).map(|at| &mut rows[at]) {
            row.chosen |= row.beside.iter().any(|mate| mate.chosen);
        }
    }

    /// Who is at work, or waits, outside the workspace that is open: the first
    /// few of them. In this one they stand in the list.
    fn at_work(&self, cx: &Context<Self>) -> Vec<AnyElement> {
        const MOST: usize = 3;
        // The agent's own place says it while it is open.
        if self.aside_out() {
            return vec![];
        }
        let tasks = self.places.tasks.tasks.iter();
        // Those with a workspace in the list stand under it.
        let listed = |t: &TaskRow| {
            t.workspace.as_ref().is_some_and(|w| {
                let mut listed = self.store.state.places.active.iter();
                listed.any(|row| row.id == w.0) || Some(w.0) == self.workspace()
            })
        };
        let mut runs: Vec<_> = tasks
            .filter(|t| t.run && matches!(t.state, TaskState::Running | TaskState::Waiting))
            .filter(|t| !listed(t))
            .collect();
        runs.sort_by_key(|t| t.state != TaskState::Waiting);
        runs.into_iter()
            .take(MOST)
            .map(|task| self.work_row(b"doin", task, cx).into_any_element())
            .collect()
    }

    /// One piece of an agent's work: how it stands, and the way to it.
    /// When it ended, where only that tells it from another run that reads
    /// the same.
    pub(super) fn twin_when(&self, task: &TaskRow) -> SharedString {
        fn line(task: &TaskRow) -> Option<&SharedString> {
            task.outcome.as_ref().map(|o| &o.line)
        }
        let when = |task: &TaskRow| task.outcome.as_ref().and_then(|o| o.when.clone());
        let Some(own) = when(task) else {
            return SharedString::default();
        };
        let twin = self.places.tasks.tasks.iter().any(|other| {
            other.run
                && other.id != task.id
                && other.title == task.title
                && other.detail == task.detail
                && line(other) == line(task)
                && when(other).as_ref() != Some(&own)
        });
        match twin {
            true => own,
            false => SharedString::default(),
        }
    }

    pub(super) fn work_row(
        &self,
        role: &'static [u8; 4],
        task: &TaskRow,
        cx: &Context<Self>,
    ) -> DoingRow {
        let id = task.id;
        let (mark, otherwise) = match task.state {
            TaskState::Waiting => (RunState::Waiting, "Needs you"),
            TaskState::Running => (RunState::Working(Turning::Going), "At work"),
            TaskState::Failed => (RunState::Failed, super::work::FAILED),
            _ => (RunState::Done, "Done"),
        };
        let about = match (&task.detail, &task.workspace) {
            (detail, _) if !detail.is_empty() => detail.clone(),
            (_, Some((_, name))) if !name.is_empty() => name.clone(),
            _ => self.tr(otherwise).into(),
        };
        DoingRow::new(
            zephium_ui::element_id(role, u128::from_be_bytes(id.bytes())),
            self.run_mark(id, mark, size::icon_l(), &cx.look()),
            task.title.clone(),
            about,
        )
        .when(self.twin_when(task))
        .on_press(self.on_shell(cx, move |s, window, cx| {
            s.place_intent(PlaceIntent::OpenTask(id), window, cx)
        }))
    }

    /// Home, as large as the card.
    pub(super) fn home_card(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if let Some(w) = self.side.rename_on_arrival
            && Some(w) == self.workspace()
        {
            self.rename_workspace(w, window, cx);
        }
        self.prepare_neighbours(cx);
        self.read_covers(cx);
        let mut model = self.sidebar_model(window, cx);
        self.side.lifted = self.carrying(&mut model, window, cx);
        let list = self.side.list.clone();
        let revealed = self.side.revealed.clone();
        if !self.side.laid_out {
            self.side.laid_out = true;
            window.on_next_frame({
                let layer = self.side.layer.downgrade();
                move |_, cx| {
                    if let Some(layer) = layer.upgrade() {
                        cx.notify(layer.entity_id());
                    }
                }
            });
        }
        let focused = self
            .side
            .selection
            .focus
            .map(|id| RowKey::Item(OutlineKey::Record(id)));
        let reveal = move |model: &SidebarModel| {
            let selected = focused.filter(|&key| {
                model
                    .rows
                    .iter()
                    .filter(|row| row.arrow == Some(true))
                    .any(|row| row.inside.iter().any(|r| r.key == key && r.selected))
            });
            let seen = model.cursor.or(selected).or_else(|| model.chosen());
            if seen != revealed.get() && list.bounds().size.height > px(0.) {
                revealed.set(seen);
                if let Some(key) = seen {
                    model.reveal(key, &list);
                }
            }
        };
        reveal(&model);
        let editor = model.renaming.and_then(|key| match key {
            RowKey::Workspace(w) => self.editor(Renaming::Workspace(w.into()), cx),
            RowKey::Item(OutlineKey::Record(id)) => self.editor(Renaming::Item(id.into()), cx),
            _ => None,
        });
        let space_editor = self.editor(Renaming::Space(self.store.state.places.space), cx);
        // The list says it all where it is open.
        let listed = self.places.open == Some(super::places::Panel::Downloads);
        let download = (!listed)
            .then(|| self.downloads_line(cx))
            .flatten()
            .map(|line| line.set_in().into_any_element());
        let marks = self.space_marks(cx);
        let over_apps = (download.is_some() || marks.is_some()).then(|| {
            div()
                .flex()
                .flex_col()
                .children(download)
                .children(marks)
                .into_any_element()
        });
        let (offers, offered) = (self.offered_places(cx), self.offered_apps(cx));
        let sidebar = Sidebar::new(model, self.sidebar_actions(cx))
            .offers(offers)
            .offered(offered)
            .inset(self.side_inset())
            .slide(self.swipe_offset(), self.neighbour(), self.reduce())
            .doing(self.at_work(cx))
            .over_apps(over_apps)
            .editor(editor)
            .space_editor(space_editor)
            .space_mark(self.space_mark())
            .space_menu((!self.store.link.private).then(|| self.space_menu(cx)))
            .list(&self.side.list)
            .focus(&self.side.focus);
        div()
            .size_full()
            .on_drop(cx.listener(|s, paths: &gpui::ExternalPaths, window, cx| {
                // The list overlays the canvas. A session behind it is not the recipient.
                let at = s.drop_world(window.mouse_position(), cx);
                let files = paths
                    .paths()
                    .iter()
                    .take(16)
                    .filter(|path| zephium_host::documents::pdf(path))
                    .cloned()
                    .collect();
                s.drop_files_at(files, at, window, cx);
            }))
            .child(self.track_pointer(cx))
            .child(sidebar)
            .into_any_element()
    }

    /// What of Home stands outside the card: a pinned quick look, and what is
    /// in the hand.
    pub(super) fn beside_home(
        &mut self,
        card: gpui::Bounds<Pixels>,
        cx: &mut Context<Self>,
    ) -> impl Iterator<Item = AnyElement> + use<> {
        let pinned = self.side.pinned.map(|w| {
            let peek = self.peek(w);
            gpui::deferred(
                gpui::anchored()
                    .snap_to_window()
                    .position(point(card.right(), card.top() + card.size.height / 3.))
                    .child(quick_look(&peek, cx)),
            )
            .into_any_element()
        });
        let glance = self.app_glance(cx).map(|look| {
            gpui::deferred(
                gpui::anchored()
                    .snap_to_window()
                    .anchor(gpui::Anchor::BottomLeft)
                    .position(point(card.right(), card.bottom()))
                    .child(look),
            )
            .into_any_element()
        });
        let looks = pinned.into_iter().chain(glance);
        looks.chain(self.side.lifted.take())
    }

    fn sidebar_actions(&self, cx: &mut Context<Self>) -> SidebarActions {
        type Act<T> = fn(&mut Shell, T, &mut Window, &mut Context<Shell>);
        fn hears<T: 'static>(
            cx: &Context<Shell>,
            act: Act<T>,
        ) -> Option<zephium_ui::parts::Changed<T>> {
            let shell = cx.weak_entity();
            Some(Rc::new(move |value, window, cx| {
                let _ = shell.update(cx, |this, cx| act(this, value, window, cx));
            }))
        }
        fn looks(
            cx: &Context<Shell>,
            look: fn(&Shell, u128, &gpui::App) -> AnyElement,
        ) -> zephium_ui::parts::sidebar::PeekView {
            let shell = cx.weak_entity();
            Rc::new(move |id, _, cx| match shell.upgrade() {
                Some(shell) => look(shell.read(cx), id, cx),
                None => div().into_any_element(),
            })
        }
        let does = |act: fn(&mut Shell, &mut Window, &mut Context<Shell>)| {
            let shell = cx.weak_entity();
            Some(Rc::new(move |window: &mut Window, cx: &mut gpui::App| {
                let _ = shell.update(cx, |this, cx| act(this, window, cx));
            }) as zephium_ui::parts::Handler)
        };
        let (keyed, peeked) = (cx.weak_entity(), cx.weak_entity());
        SidebarActions {
            on_app: hears(cx, |this, app, window, cx| {
                this.open_app_at(app, window, cx)
            }),
            on_new_workspace: does(Shell::create_workspace),
            on_row: hears(cx, |this, (key, clicks), window, cx| {
                this.row_clicked(key, clicks, window, cx)
            }),
            on_fold: hears(cx, |this, key, _, cx| this.fold_row(key, cx)),
            on_close: hears(cx, |this, key, w, cx| this.remove_row(key, w, cx)),
            on_menu: hears(cx, |this, (key, at), window, cx| {
                if !matches!(
                    key,
                    RowKey::Item(OutlineKey::Slot(_)) | RowKey::Head(_) | RowKey::Month(_)
                ) {
                    this.open_menu(Subject::Row(key), at, window, cx);
                }
            }),
            pickup: hears(cx, |s, (from, at), _, _| s.pickup(from, at)),
            targets: self.side.targets.clone(),
            moving: self.side.drag.as_ref().filter(|d| d.lifted).map(|d| d.from),
            over: self.side.drag.as_ref().and_then(|d| d.over),
            on_drop: hears(cx, |this, (from, to), w, cx| {
                this.drop_side(from, to, w, cx)
            }),
            on_app_menu: hears(cx, |this, (id, at), w, cx| {
                this.open_menu(Subject::App(id.into()), at, w, cx)
            }),
            on_remove_app: hears(cx, |s, id, w, cx| s.remove_app(id.into(), w, cx)),
            on_app_close: hears(cx, |s, id, _, _| {
                let close = zephium_core::product::AppAction::Close(id.into());
                s.enqueue(m::Ask::App(close));
            }),
            on_key: Some(Rc::new(move |event, window, cx| {
                let _ = keyed.update(cx, |this, cx| this.sidebar_key(event, window, cx));
            })),
            preview_change: hears(cx, |s, (id, open), _, cx| {
                if open {
                    s.side.previewing = Some(id);
                } else if s.side.previewing == Some(id) {
                    s.side.previewing = None;
                    s.side.warm = Some(cx.background_executor().now());
                }
                gpui::App::notify(cx, s.side.layer.entity_id());
            }),
            warm: self.side.previewing.is_some()
                || self.side.warm.is_some_and(|then| {
                    cx.background_executor()
                        .now()
                        .saturating_duration_since(then)
                        < zephium_ui::motion::MENU_IN
                }),
            page_peek: Some(looks(cx, |s, id, cx| s.page_peek(id.into(), cx))),
            subject_peek: Some(looks(cx, |s, id, cx| s.subject_peek(id.into(), cx))),
            on_app_hover: hears(cx, |s, (id, over), _, cx| {
                s.app_hovered(id.into(), over, cx)
            }),
            peek: Some(Rc::new(move |id, _, cx| {
                let Some(shell) = peeked.upgrade() else {
                    return div().into_any_element();
                };
                let peek = shell.read(cx).peek(id.into());
                quick_look(&peek, cx)
            })),
        }
    }

    fn row_clicked(
        &mut self,
        key: RowKey,
        clicks: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.side.cursor = Some(key);
        self.side.rename_on_arrival = None;
        match key {
            RowKey::Workspace(id) if clicks >= 2 => self.rename_workspace(id.into(), window, cx),
            RowKey::Workspace(id) => {
                self.switch_workspace(id.into(), window, cx);
                self.side.focus.focus(window, cx);
            }
            RowKey::Day(id) => {
                self.switch_workspace(id.into(), window, cx);
                self.side.focus.focus(window, cx);
            }
            RowKey::Subject(id) => {
                let asked = self.subject_named(id.into()).asked;
                match asked.filter(|_| self.place == Place::Canvas) {
                    Some(card) => self.go_to(card, cx),
                    None => self.fold_row(key, cx),
                }
                self.side.focus.focus(window, cx);
            }
            RowKey::Month(_) => self.fold_row(key, cx),
            RowKey::Head(_) | RowKey::Item(OutlineKey::Slot(_)) => {}
            RowKey::Item(OutlineKey::Record(id)) => {
                let id = CardId::from(id);
                let keys = window.modifiers();
                if self.place == Place::Canvas
                    && clicks == 1
                    && (keys.shift || keys.secondary(cx))
                    && self.card(id).is_some()
                {
                    self.canvas.update(cx, |canvas, cx| {
                        canvas.selection.select(super::canvas_id(id), true);
                        cx.notify();
                    });
                    self.side.focus.focus(window, cx);
                } else if self.working.rows.contains_key(&id) {
                    self.go_back(window, cx);
                    if clicks >= 2 {
                        self.open_whole(id, None, window, cx);
                    } else {
                        self.choose_session(Some(id), window, cx);
                        self.show_session(id, cx);
                    }
                } else if self.run_cards().contains_key(&id) {
                    self.go_back(window, cx);
                    self.face_answer(cx);
                } else if clicks >= 2 || self.place != Place::Canvas {
                    self.open_card(id, window, cx);
                } else {
                    self.go_to(id, cx);
                    self.side.focus.focus(window, cx);
                }
            }
        }
        cx.notify();
    }

    /// Arrow keys walk the outline. Return opens the focused item.
    fn sidebar_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.cancel_key(e, cx)
            || self.side.renaming.is_some()
            || !self.side.focus.is_focused(window)
        {
            return;
        }
        let model = self.sidebar_model(window, cx);
        let keys = model.keys();
        let at = self
            .side
            .cursor
            .or_else(|| model.chosen())
            .and_then(|cursor| keys.iter().position(|key| *key == cursor));
        if self.side.cursor.is_none() {
            self.side.cursor = model.chosen();
        }
        let k = &e.keystroke;
        let command = if cfg!(target_os = "macos") {
            k.modifiers.platform
        } else {
            k.modifiers.control
        };
        match k.key.as_str() {
            "down" | "up" if !command => {
                let Some(last) = keys.len().checked_sub(1) else {
                    return;
                };
                let next = match (at, k.key == "down") {
                    (None, true) => 0,
                    (None, false) => last,
                    (Some(i), true) => (i + 1).min(last),
                    (Some(i), false) => i.saturating_sub(1),
                };
                self.side.cursor = Some(keys[next]);
            }
            "f2" => match self.side.cursor.or_else(|| model.chosen()) {
                Some(RowKey::Workspace(w)) => self.rename_workspace(w.into(), window, cx),
                Some(RowKey::Item(OutlineKey::Record(id))) => {
                    self.rename_item(id.into(), window, cx)
                }
                _ => return,
            },
            "f10" if k.modifiers.shift => {
                if let Some(key) = self.side.cursor.or_else(|| model.chosen()) {
                    let bounds = self.side.list.bounds();
                    let at = at.unwrap_or_default();
                    self.open_menu(
                        Subject::Row(key),
                        point(
                            bounds.center().x,
                            bounds.top()
                                + self.side.list.offset().y
                                + size::row() * (at + 1) as f32,
                        ),
                        window,
                        cx,
                    );
                }
            }
            "left" => {
                let open = |key| model.row(key).is_some_and(|r| r.arrow == Some(true));
                match self.side.cursor {
                    Some(key) if open(key) => self.fold_row(key, cx),
                    // To what holds it.
                    Some(key) => {
                        if let Some(holder) = model.holder(key) {
                            self.side.cursor = Some(holder);
                        }
                    }
                    None => {}
                }
            }
            "right" => {
                if let Some(key) = self.side.cursor {
                    if model.row(key).is_some_and(|r| r.arrow == Some(false)) {
                        self.fold_row(key, cx);
                    } else if let Some(first) = model.row(key).and_then(|r| r.inside.first()) {
                        self.side.cursor = Some(first.key);
                    } else if let RowKey::Workspace(id) | RowKey::Day(id) = key {
                        self.switch_workspace(id.into(), window, cx);
                    }
                }
            }
            "enter" => match self.side.cursor.or_else(|| model.chosen()) {
                Some(RowKey::Workspace(w)) => self.switch_workspace(w.into(), window, cx),
                Some(key) => self.row_clicked(key, 2, window, cx),
                None => return,
            },
            "backspace" | "delete" if command => {
                if let Some(cursor) = self.side.cursor.or_else(|| model.chosen()) {
                    self.remove_row(cursor, window, cx);
                }
            }
            "escape" => {
                self.side.cursor = None;
                self.return_focus(window, cx);
            }
            letter
                if !command
                    && !k.modifiers.alt
                    && letter.chars().count() == 1
                    && letter.chars().all(char::is_alphanumeric) =>
            {
                let start = at.map_or(0, |i| i + 1);
                let letter = letter.to_lowercase();
                if let Some(&next) =
                    keys.iter()
                        .cycle()
                        .skip(start)
                        .take(keys.len())
                        .find(|&&key| {
                            model
                                .row(key)
                                .is_some_and(|row| row.name.to_lowercase().starts_with(&letter))
                        })
                {
                    self.side.cursor = Some(next);
                }
            }
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn remove_app(&mut self, id: ResourceId, window: &mut Window, cx: &mut Context<Self>) {
        self.side.dropped = true;
        self.side.focus.focus(window, cx);
        self.enqueue(m::Ask::App(zephium_core::product::AppAction::Remove(id)));
    }

    /// Takes a row away: a workspace until undone, a card as the canvas does.
    fn remove_row(&mut self, key: RowKey, window: &mut Window, cx: &mut Context<Self>) {
        match key {
            RowKey::Workspace(w) => self.remove_workspace(w.into(), window, cx),
            RowKey::Subject(id) => {
                let cards = self.cards_of(id.into());
                self.side.dropped = true;
                self.remove(cards, window, cx);
                self.side.focus.focus(window, cx);
                self.side.cursor = None;
            }
            RowKey::Day(_) | RowKey::Month(_) | RowKey::Head(_) => {}
            RowKey::Item(OutlineKey::Slot(_)) => {}
            RowKey::Item(OutlineKey::Record(id)) if self.working.knows(id.into()) => {
                self.put_away(id.into(), cx);
            }
            RowKey::Item(OutlineKey::Record(id)) if self.card(id.into()).is_none() => {}
            RowKey::Item(OutlineKey::Record(id)) => {
                let id = CardId::from(id);
                self.side.dropped = true;
                self.remove(vec![id], window, cx);
                self.side.focus.focus(window, cx);
                self.side.cursor = None;
            }
        }
    }

    fn remove_workspace(&mut self, w: WorkspaceId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ws) = self.store.state.places.active.iter().find(|x| x.id == w) else {
            return;
        };
        if ws.day.is_some() {
            return;
        }
        if Some(w) == self.workspace()
            && let Some(today) = self
                .store
                .state
                .places
                .active
                .iter()
                .find(|x| x.day.is_some())
                .map(|x| x.id)
        {
            self.switch_workspace(today, window, cx);
        }
        self.side.cursor = None;
        self.side.dropped = false;
        self.enqueue(m::Ask::RemoveWorkspace(w));
        self.side.focus.focus(window, cx);
        cx.notify();
    }

    /// Brings back the workspace removed last from the sidebar, when the
    /// sidebar has the keyboard. Whether it did.
    pub(super) fn undo_in_sidebar(&mut self, window: &Window, cx: &mut Context<Self>) -> bool {
        if !self.side.focus.is_focused(window) {
            return false;
        }
        if self.side.dropped || self.store.state.places.removed_workspace.is_none() {
            self.enqueue(m::Ask::Undo);
            return true;
        }
        let Some(w) = self.store.state.places.removed_workspace else {
            return false;
        };
        self.enqueue(m::Ask::RestoreWorkspace(w));
        self.side.cursor = Some(workspace_key(w));
        cx.notify();
        true
    }
}

/// What a workspace is called until it has a name or something in it.
const UNNAMED: &str = "New workspace";

fn find_mut<'a>(
    rows: &'a mut [SidebarRow],
    is: &impl Fn(RowKey) -> bool,
) -> Option<&'a mut SidebarRow> {
    rows.iter_mut().find_map(|row| match is(row.key) {
        true => Some(row),
        false => find_mut(&mut row.inside, is),
    })
}

fn unchoose(row: &mut SidebarRow) {
    row.chosen = false;
    row.selected = false;
    row.inside.iter_mut().for_each(unchoose);
    row.beside.iter_mut().for_each(unchoose);
}

pub(super) fn run_state(now: &super::answer::Now) -> RunState {
    use super::answer::Now;
    match now {
        Now::Starting => RunState::Starting,
        Now::Working(_) | Now::Stopping => RunState::Working(Turning::Going),
        Now::Stopped(_) => RunState::Stopped,
        Now::Failed { .. } => RunState::Failed,
        Now::NotSetUp | Now::NeedsPage(_) | Now::Asks(_) => RunState::Waiting,
        Now::Done(_) => RunState::Done,
    }
}

/// "17 Dec" from a day written `YYYY-MM-DD`.
fn short_day(day: &str) -> Option<SharedString> {
    let mut parts = day.split('-');
    let _ = parts.next()?;
    let m: usize = parts.next()?.parse().ok()?;
    let d: u32 = parts.next()?.parse().ok()?;
    let month = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ]
    .get(m.checked_sub(1)?)?;
    Some(format!("{d} {month}").into())
}

/// The name of the person signed in to this computer, shown only here.
pub(super) fn person_name() -> String {
    #[cfg(target_os = "macos")]
    let name = objc2_foundation::NSFullUserName().to_string();
    #[cfg(not(target_os = "macos"))]
    let name = std::env::var("USERNAME").unwrap_or_default();
    let name = name.trim();
    if name.is_empty() {
        "You".into()
    } else {
        name.chars().take(48).collect()
    }
}

/// Marks a band as the window's title bar. A press on a button in it is the
/// button's: the window must not go along with a hand that moves a little.
pub(super) fn drag_area(el: Stateful<Div>, chrome: Chrome) -> Stateful<Div> {
    match chrome {
        Chrome::Windows => el.window_control_area(WindowControlArea::Drag),
        Chrome::Mac => el.on_mouse_down(MouseButton::Left, |e, window, _| {
            if window.default_prevented() {
                return;
            }
            if e.click_count >= 2 {
                window.titlebar_double_click();
            } else {
                window.start_window_move();
            }
        }),
    }
}
