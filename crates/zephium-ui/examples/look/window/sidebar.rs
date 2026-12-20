//! What the sidebar says about the sample workspaces.

use std::rc::Rc;

use gpui::{Context, SharedString};

use super::desks::{Card, Desk, Desks, Kind, REVIEWS};
use super::{press, Workspace};
use zephium_ui::parts::sidebar::{
    Band, Foot, FootPlace, OutlineKey, RowKey, Sidebar, SidebarActions, SidebarApp, SidebarModel,
    SidebarRow,
};
use zephium_ui::parts::{Lead, Menu, MenuItem, RunState};
use zephium_ui::sign::Sign;

/// The apps and what they are called.
const APPS: [&str; 5] = ["Gmail", "Calendar", "YouTube", "GitHub", "Slack"];
const FOOT: [FootPlace; 3] = [FootPlace::NeedsYou, FootPlace::Tasks, FootPlace::System];

/// Keys of folders start here, and of what is in a card's group here.
const FOLDERS: u128 = 1_000;
const INSIDE: u128 = 1_000_000;

fn card_key(id: usize) -> RowKey {
    RowKey::Item(OutlineKey::Record(id as u128))
}

impl Workspace {
    fn card_row(&self, card: &Card, run: RunState, time: &SharedString) -> SidebarRow {
        let lead = match (&card.kind, card.page(), card.sign()) {
            (Kind::Agent, ..) => Lead::Run(run),
            (_, Some(page), _) => Lead::Picture(self.pictures.icon(page)),
            (_, _, sign) => Lead::Sign(sign.unwrap_or(Sign::Canvas)),
        };
        let mut row = SidebarRow::new(card_key(card.id), card.name(), lead);
        row.chosen = self.chosen == Some(card.id);
        match card.kind {
            Kind::Agent => row.end = Some(time.clone()),
            Kind::Answer => row.strong = true,
            Kind::Reviews => {
                row.arrow = Some(!self.folded.contains("Reviews"));
                row.end = Some(REVIEWS.len().to_string().into());
                let pages = REVIEWS.iter().enumerate().map(|(i, page)| {
                    let key = OutlineKey::Record(INSIDE + (card.id * REVIEWS.len() + i) as u128);
                    let lead = Lead::Picture(self.pictures.icon(*page));
                    SidebarRow::new(RowKey::Item(key), page.title(), lead)
                });
                row.inside = pages.collect();
            }
            _ => {}
        }
        row
    }

    fn outline(&self, desk: &Desk, run: RunState, time: &SharedString) -> Vec<SidebarRow> {
        let mut rows: Vec<SidebarRow> = Vec::new();
        for card in desk.cards.iter().filter(|card| card.leaving.is_none()) {
            let row = self.card_row(card, run, time);
            let Some(folder) = card.folder else {
                rows.push(row);
                continue;
            };
            let key = RowKey::Item(OutlineKey::Record(FOLDERS + folder.len() as u128));
            let at = rows.iter().position(|row| row.key == key);
            let at = at.unwrap_or_else(|| {
                let mut holds = SidebarRow::new(key, folder, Lead::Sign(Sign::Folder));
                holds.arrow = Some(!self.folded.contains(folder));
                rows.push(holds);
                rows.len() - 1
            });
            rows[at].inside.push(row);
        }
        rows
    }

    fn desk_row(&self, at: usize, run: RunState, time: &SharedString) -> SidebarRow {
        let desk = &self.desks.all[at];
        let here = at == self.here;
        let key = RowKey::Workspace(at as u128);
        let mut row = SidebarRow::new(key, desk.name.clone(), Lead::Sign(desk.sign));
        // Today is too small to need an outline.
        if at != Desks::TODAY {
            row.inside = self.outline(desk, run, time);
            row.moves = true;
        }
        row.strong = here;
        let count = desk.count();
        let counted = || (here && count > 0).then(|| count.to_string().into());
        row.end = desk.end.clone().or_else(counted);
        row
    }

    pub(super) fn sidebar(&self, run: RunState, time: SharedString, cx: &Context<Self>) -> Sidebar {
        let workspaces = self.desks.workspaces();
        let names = APPS.iter().zip(&self.pictures.apps).enumerate();
        let apps = names.map(|(i, (name, icon))| SidebarApp {
            key: i as u128,
            sound: false,
            shortcut: None,
            name: (*name).into(),
            icon: icon.clone(),
            selected: false,
            open: false,
            news: i == 0,
        });
        let mut model = SidebarModel {
            apps: apps.collect(),
            space: "Personal".into(),
            rows: (0..workspaces)
                .map(|at| self.desk_row(at, run, &time))
                .collect(),
            current: Some(self.here as u128),
            foot: Foot {
                needs_you: 1,
                tasks: Some("3".into()),
                open: self.here.checked_sub(workspaces).map(|at| FOOT[at]),
                person: "Crynta".into(),
                face: Default::default(),
                alone: false,
            },
            hide_keys: "⌘B".into(),
            new_keys: Some("⌘N".into()),
            ..SidebarModel::default()
        };
        // While one of its cards is chosen, the slip lies there.
        if model.chosen().is_none()
            && let Some(row) = model.rows.get_mut(self.here)
        {
            row.chosen = true;
        }
        let view = cx.entity();
        let (foot, fold) = (view.clone(), view.clone());
        let press_row = move |(key, _): (RowKey, usize), window: &mut _, cx: &mut gpui::App| {
            view.update(cx, |this, cx| {
                match key {
                    RowKey::Workspace(desk) => this.go_to(desk as usize, cx),
                    RowKey::Item(OutlineKey::Record(id)) if id < FOLDERS => {
                        this.show(id as usize, window, cx)
                    }
                    RowKey::Item(OutlineKey::Record(id)) if id >= INSIDE => {
                        let card = (id - INSIDE) as usize / REVIEWS.len();
                        this.show(card, window, cx);
                    }
                    RowKey::Item(_) => this.fold("Shops"),
                }
                cx.notify();
            })
        };
        let actions = SidebarActions {
            on_row: Some(Rc::new(press_row)),
            on_fold: Some(Rc::new(move |key, _, cx| {
                fold.update(cx, |this, cx| {
                    let shops =
                        matches!(key, RowKey::Item(OutlineKey::Record(id)) if id >= FOLDERS);
                    this.fold(if shops { "Shops" } else { "Reviews" });
                    cx.notify();
                })
            })),
            on_foot: Some(Rc::new(move |place, _, cx| {
                foot.update(cx, |this, cx| {
                    let at = FOOT.iter().position(|foot| *foot == place);
                    this.go_to(workspaces + at.unwrap_or_default(), cx);
                })
            })),
            on_hide: Some(super::act(&cx.entity(), |this, _, cx| {
                this.turn_sidebar(cx)
            })),
            on_new_workspace: Some(super::act(&cx.entity(), |this, _, cx| {
                this.new_workspace(cx)
            })),
            ..SidebarActions::default()
        };
        let menu = |id: &'static str, lines: [&'static str; 3]| {
            let lines = lines.iter().enumerate().map(|(i, name)| {
                let line = MenuItem::new(*name, *name).on_press(press(Rc::new(|_, _| ())));
                if i == 0 {
                    line.ticked()
                } else {
                    line
                }
            });
            Menu::new(id, gpui::px(220.)).group(lines.collect())
        };
        Sidebar::new(model, actions)
            .list(&self.places)
            .space_menu(Some(menu("space-menu", ["Personal", "Work", "New space"])))
            .person_menu(menu("person-menu", ["Crynta", "Work", "Guest"]))
            .band(if self.live { Band::Mac } else { Band::Still })
    }

    fn fold(&mut self, folder: &'static str) {
        if !self.folded.remove(folder) {
            self.folded.insert(folder);
        }
    }
}
