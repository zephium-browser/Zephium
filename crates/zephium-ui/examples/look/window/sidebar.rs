//! The sidebar: your apps, a space with its workspaces, what the open one
//! holds, and what is always there.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, img, px, Anchor, AnyElement, App, Entity, InteractiveElement, IntoElement, ParentElement,
    RenderOnce, SharedString, Styled, Window, WindowControlArea,
};

use super::desks::{Desk, Kind, REVIEWS};
use super::pages::Page;
use super::pictures::Pictures;
use super::{act, press, Workspace};
use crate::controls::{
    AppTile, Avatar, Badge, Body, Button, ButtonSize, Fold, Ground, Menu, MenuItem, Opens, Place,
    RunState, Slip, TabRow, Tone, Typed as _,
};
use crate::glyph::Sign;
use crate::tokens::{radius, size, space, text, ActiveLook as _};

/// Where a row leads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Leads {
    Desk(usize),
    Card(usize),
    /// Opens or closes a folder; the rows in it follow.
    Folder(&'static str),
}

/// A row as the window knows it.
pub struct Row {
    /// Stays the same while the row is there, whatever comes before it.
    number: usize,
    leads: Leads,
    name: SharedString,
    sign: Option<Sign>,
    page: Option<Page>,
    run: Option<RunState>,
    end: Option<SharedString>,
    chosen: bool,
    strong: bool,
    open: Option<bool>,
    depth: usize,
    /// What folds away under it.
    inside: Option<(bool, Vec<Row>)>,
}

/// Numbers of rows that lead to a card start here, and of folders here.
const CARDS: usize = 1_000;
const FOLDERS: usize = 1_000_000;

impl Row {
    fn new(number: usize, leads: Leads, name: impl Into<SharedString>) -> Self {
        Self {
            number,
            leads,
            name: name.into(),
            sign: None,
            page: None,
            run: None,
            end: None,
            chosen: false,
            strong: false,
            open: None,
            depth: 0,
            inside: None,
        }
    }

    /// How many rows it shows, with those in it.
    fn count(&self) -> usize {
        1 + match &self.inside {
            Some((true, rows)) => rows.iter().map(Self::count).sum(),
            _ => 0,
        }
    }
}

impl Workspace {
    fn outline(&self, desk: &Desk, run: RunState, time: &SharedString) -> Vec<Row> {
        let mut rows: Vec<Row> = Vec::new();
        for card in desk.cards.iter().filter(|card| card.leaving.is_none()) {
            let chosen = self.chosen == Some(card.id);
            let mut row = Row::new(CARDS + card.id, Leads::Card(card.id), card.name());
            row.sign = card.sign();
            row.page = card.page();
            row.depth = 1;
            row.chosen = chosen;
            match card.kind {
                Kind::Agent => {
                    row.run = Some(run);
                    row.end = Some(time.clone());
                }
                Kind::Answer => row.strong = true,
                Kind::Reviews => {
                    let open = !self.folded.contains("Reviews");
                    row.leads = Leads::Folder("Reviews");
                    row.open = Some(open);
                    row.end = Some(REVIEWS.len().to_string().into());
                    let pages = REVIEWS.iter().enumerate().map(|(i, page)| {
                        let number = FOLDERS + card.id * CARDS + i;
                        let mut row = Row::new(number, Leads::Card(card.id), page.title());
                        row.page = Some(*page);
                        row.depth = 2;
                        row
                    });
                    row.inside = Some((open, pages.collect()));
                    row.chosen = chosen;
                }
                _ => {}
            }
            let Some(folder) = card.folder else {
                rows.push(row);
                continue;
            };
            row.depth = 2;
            let leads = Leads::Folder(folder);
            let at = rows.iter().position(|row| row.leads == leads);
            let at = at.unwrap_or_else(|| {
                let open = !self.folded.contains(folder);
                let mut holds = Row::new(FOLDERS + folder.len(), leads, folder);
                holds.sign = Some(Sign::Folder);
                holds.open = Some(open);
                holds.depth = 1;
                holds.inside = Some((open, Vec::new()));
                rows.push(holds);
                rows.len() - 1
            });
            if let Some((_, inside)) = &mut rows[at].inside {
                inside.push(row);
            }
        }
        rows
    }

    /// The rows of the sidebar, one for each place.
    pub(super) fn rows(&self, run: RunState, time: SharedString) -> Vec<Row> {
        let rows = self.desks.all.iter().enumerate().map(|(i, desk)| {
            let here = i == self.here;
            let rows = self.outline(desk, run, &time);
            // While one of its cards is chosen, the slip lies there.
            let inside = here && self.chosen.is_some_and(|id| shows(&rows, id));
            let mut row = Row::new(i, Leads::Desk(i), desk.name.clone());
            row.sign = Some(desk.sign);
            row.chosen = here && !inside;
            row.strong = here || desk.sign == Sign::NeedsYou;
            let count = desk.count();
            row.end = desk
                .end
                .clone()
                .or_else(|| (here && count > 0).then(|| count.to_string().into()));
            // Today is too small to need an outline.
            if i != super::Desks::TODAY && !rows.is_empty() {
                row.inside = Some((here, rows));
            }
            row
        });
        rows.collect()
    }
}

/// The row of card `id` can be seen.
fn shows(rows: &[Row], id: usize) -> bool {
    rows.iter().any(|row| {
        row.leads == Leads::Card(id)
            || row.chosen
            || matches!(&row.inside, Some((true, inside)) if shows(inside, id))
    })
}

#[derive(IntoElement)]
pub struct Sidebar {
    pub view: Entity<Workspace>,
    pub rows: Vec<Row>,
    /// How many rows stand at the foot.
    pub fixed: usize,
    pub pictures: Pictures,
    /// The system draws its own buttons.
    pub live: bool,
}

impl Sidebar {
    fn row(&self, row: Row, place: &Place) -> Vec<AnyElement> {
        let site = |page: Page| {
            div()
                .flex()
                .flex_none()
                .justify_center()
                .w(size::icon_m())
                .child(
                    img(self.pictures.icon(page))
                        .size(size::mark())
                        .rounded(radius::mark() * 0.7),
                )
        };
        let (number, leads, depth) = (row.number, row.leads, row.depth);
        let height = size::row() * (row.count() - 1) as f32;
        let mut el = TabRow::new(("row", number), row.name)
            .chosen(row.chosen)
            .place(place, number)
            .inside(depth)
            .on_press(press(act(
                &self.view,
                move |this, window, cx| match leads {
                    Leads::Desk(desk) => this.go_to(desk, cx),
                    Leads::Card(card) => this.show(card, window, cx),
                    Leads::Folder(folder) => {
                        if !this.folded.remove(folder) {
                            this.folded.insert(folder);
                        }
                    }
                },
            )));
        if let Some(sign) = row.sign {
            el = el.sign(sign);
        }
        if let Some(page) = row.page {
            el = el.picture(site(page));
        }
        if let Some(run) = row.run {
            el = el.run(run);
        }
        if let Some(end) = row.end {
            el = el.end(end);
        }
        if let Some(open) = row.open {
            el = el.group(open);
        }
        if row.strong {
            el = el.strong();
        }
        let mut out = vec![el.into_any_element()];
        if let Some((open, rows)) = row.inside {
            let rows = rows.into_iter().flat_map(|row| self.row(row, place));
            let fold = Fold::new(("fold", number), open, height, rows.collect());
            out.push(fold.into_any_element());
        }
        out
    }
}

impl RenderOnce for Sidebar {
    fn render(mut self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let view = self.view.clone();
        let place = Place::default();
        let lights = div().flex().items_center().gap(space::s8()).children(
            look.window_buttons
                .map(|color| div().size(size::window_button()).rounded_full().bg(color)),
        );
        let top = div()
            .flex()
            .flex_none()
            .items_center()
            .h(size::sidebar_top())
            .pl(space::s6() + space::s2())
            .when(!self.live, |el| el.child(lights))
            .child(
                div()
                    .flex_1()
                    .h_full()
                    .window_control_area(WindowControlArea::Drag),
            )
            .child(
                Button::icon("hide-sidebar", Sign::Sidebar, "Hide the sidebar")
                    .help_keys("⌘B")
                    .on_press(press(act(&view, |this, _, cx| this.turn_sidebar(cx)))),
            );
        let wide = (size::sidebar() - space::s8() * 2. - space::s6() * 4.) / 5.;
        let tiles = div().flex().flex_none().gap(space::s6()).children(
            self.pictures
                .apps
                .iter()
                .take(5)
                .enumerate()
                .map(|(i, app)| {
                    AppTile::new(("app", i), app.clone())
                        .width(wide)
                        .news(i == 0)
                }),
        );
        let space_row = div()
            .flex()
            .flex_none()
            .items_center()
            .h(size::row())
            .pl(space::s8())
            .pr((size::control_m() - size::control_s()) / 2.)
            .step(text::small())
            .text_color(look.ink.tertiary)
            .child("Personal")
            .child(div().flex_1())
            .child(
                Button::icon("new-workspace", Sign::Add, "New workspace")
                    .help_keys("⌘N")
                    .size(ButtonSize::Small)
                    .on_press(press(act(&view, |this, _, cx| this.new_workspace(cx)))),
            );
        let rows = std::mem::take(&mut self.rows);
        let fixed = rows.len() - self.fixed;
        let (mut list, mut foot) = (Vec::new(), Vec::new());
        for (i, row) in rows.into_iter().enumerate() {
            let needs_you = row.sign == Some(Sign::NeedsYou);
            let rows = self.row(row, &place);
            if i < fixed {
                list.extend(rows);
            } else if needs_you {
                let badge = div()
                    .absolute()
                    .right(space::s8())
                    .top((size::row() - size::badge()) / 2.)
                    .child(Badge::new("1", Tone::Wait));
                foot.push(
                    div()
                        .relative()
                        .children(rows)
                        .child(badge)
                        .into_any_element(),
                );
            } else {
                foot.extend(rows);
            }
        }
        let profile = Menu::new("profile-menu", px(220.)).group(vec![
            MenuItem::new("me", "Crynta").ticked(),
            MenuItem::new("work", "Work"),
            MenuItem::new("guest", "Guest"),
        ]);
        let person = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(space::s8())
            .mt(space::s8())
            .h(size::control_l())
            .pl(space::s6())
            .child(Avatar::new("Crynta"))
            .child(
                div()
                    .flex_1()
                    .step(text::body())
                    .text_color(look.ink.primary)
                    .child("Crynta"),
            )
            .child(
                Opens::new(
                    "profile-opens",
                    |open, key| {
                        Button::icon("profile", Sign::Unfold, "Profile")
                            .on(open)
                            .on_press(press(key))
                    },
                    Body::Menu(profile),
                )
                .anchor(Anchor::BottomRight),
            );
        div()
            .flex()
            .flex_col()
            .flex_none()
            .w(size::sidebar())
            .h_full()
            .px(space::s8())
            .pb(space::s8())
            .relative()
            .child(Slip::new("places", &place, radius::groove()).ground(Ground::Sidebar))
            .child(top)
            .child(tiles)
            .child(div().flex_none().h(space::s12()))
            .child(space_row)
            .child(
                div()
                    .id("places-list")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .children(list),
            )
            .children(foot)
            .child(person)
    }
}
