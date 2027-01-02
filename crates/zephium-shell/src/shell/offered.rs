//! A subject a person comes back to on one day after the other could be a
//! workspace, with everything it was on all of those days. One quiet line
//! under it says so on one day. What they say to it holds.

use std::sync::Arc;

use gpui::{
    div, px, App, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, Role, SharedString, StatefulInteractiveElement as _, Styled as _,
    WeakEntity, Window,
};
use zephium_canvas::model::rows::APART;
use zephium_canvas::model::{Camera, Id, Point, Rect};
use zephium_canvas::Canvas;
use zephium_core::product::{AskedRow, Date, PastDay};
use zephium_search::about;
use zephium_ui::movement::Opening;
use zephium_ui::parts::{Button, ButtonKind, ButtonSize, Typed as _};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{size, space, text, ActiveLook as _};

use super::work::midnight;
use super::Shell;
use crate::model::{Ask, CardKind, GroupId, Intent, WorkspaceId};

/// So many days make it more than a question asked twice.
const DAYS: usize = 3;
/// Who only looks something up every morning opens nothing from it.
const OPENED: usize = 2;
/// How far back it may have begun, in days.
const BACK: i32 = 30;
/// From further away there is no room for a line between two rows.
const NEAR: f32 = 0.6;
/// So many days are said by name.
const SAID: usize = 2;

/// A subject that came back, and the rows it was on each day, the oldest first.
#[derive(Clone, Debug, PartialEq)]
struct Returning {
    at: Id,
    name: String,
    days: Vec<Date>,
    rows: Vec<(WorkspaceId, GroupId)>,
}

/// A row of today: what it is called, and how much there is in it.
#[derive(Clone, Debug, PartialEq)]
struct Today {
    at: Id,
    groups: Vec<GroupId>,
    name: String,
    things: usize,
}

/// What of today came back, and whether that may be said.
#[derive(Default)]
pub(super) struct Offered {
    rows: Vec<Today>,
    /// What was asked before, with the days it is of.
    past: Option<(Arc<[PastDay]>, Vec<AskedRow>)>,
    found: Option<Returning>,
    /// What was asked about, and on which day.
    asked: Option<(String, Date)>,
    may: bool,
}

/// What of today was there on most days before.
fn returning(
    here: WorkspaceId,
    rows: &[Today],
    past: &[AskedRow],
    taken: impl Fn(&str) -> bool,
) -> Option<Returning> {
    let past: Vec<_> = past.iter().map(|row| (row, about(&row.name))).collect();
    let found = rows.iter().filter_map(|row| {
        let of = about(&row.name);
        if of.is_empty() || taken(&of) {
            return None;
        }
        let before = past.iter().filter(|(_, name)| *name == of);
        let before: Vec<_> = before.map(|(row, _)| *row).collect();
        let things: usize = before.iter().map(|row| row.things as usize).sum();
        // What each of them began with was not opened from anything.
        let opened = (things + row.things).saturating_sub(before.len() + 1);
        let mut days: Vec<_> = before.iter().map(|row| row.day).collect();
        days.dedup();
        let of_days = before.iter().map(|row| (row.workspace, row.row));
        let of_today = row.groups.iter().map(|group| (here, *group));
        (days.len() + 1 >= DAYS && opened >= OPENED).then(|| Returning {
            at: row.at,
            name: row.name.clone(),
            days,
            rows: of_days.chain(of_today).collect(),
        })
    });
    found.max_by_key(|subject| subject.days.len())
}

/// "You were at this on Monday and yesterday too".
fn says(days: &[Date], today: Date, called: impl Fn(Date) -> SharedString) -> String {
    let when = |day: &Date| match today.add_days(-1) == Some(*day) {
        true => "yesterday".to_owned(),
        false => format!("on {}", called(*day)),
    };
    match days.len() {
        ..=SAID => {
            let days: Vec<_> = days.iter().map(when).collect();
            format!("You were at this {} too", days.join(" and "))
        }
        many => format!("You were at this on {many} other days too"),
    }
}

struct Line {
    under: Rect,
    says: SharedString,
}

pub(super) struct OfferedLayer {
    shell: WeakEntity<Shell>,
    frame: Entity<(Camera, Rect)>,
    line: Option<Line>,
    way: Opening,
    /// Whether it may be said is asked once it would be seen.
    wants: bool,
    may: bool,
}

impl OfferedLayer {
    pub fn new(shell: WeakEntity<Shell>, canvas: &Entity<Canvas>, cx: &Context<Self>) -> Self {
        Self {
            shell,
            frame: canvas.read(cx).projection.frame.clone(),
            line: None,
            way: Opening::rise(),
            wants: false,
            may: false,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.line.is_none()
    }

    /// Where it would stand, as soon as all of that is in sight.
    fn place(&self, cx: &App) -> Option<Point> {
        let (camera, view) = *self.frame.read(cx);
        let under = camera.project(self.line.as_ref()?.under, view);
        let under = under.translated(Point::default() - view.origin);
        let (gap, high) = (APART * camera.zoom(), f32::from(size::control_s()));
        let at = Point::new(under.origin.x, under.end().y + (gap - high) / 2.);
        let seen = at.x >= 0. && at.x < view.size.x / 2. && at.y >= 0. && at.y + high < view.size.y;
        (camera.zoom() >= NEAR && seen).then_some(at)
    }
}

impl Render for OfferedLayer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let root = div().id("offered").absolute().inset_0();
        let Some(at) = self.place(cx) else {
            return root;
        };
        if std::mem::take(&mut self.wants) {
            let shell = self.shell.clone();
            cx.spawn(async move |_, cx| shell.update(cx, |shell, cx| shell.ask_to_offer(cx)))
                .detach();
        }
        if self.way.step(cx.background_executor().now()) {
            window.request_animation_frame();
        }
        let Some(line) = self.line.as_ref().filter(|_| self.may) else {
            return root;
        };
        let press = |act: fn(&mut Shell, &mut Window, &mut Context<Shell>)| {
            let shell = self.shell.clone();
            move |window: &mut Window, cx: &mut App| {
                let _ = shell.update(cx, |shell, cx| act(shell, window, cx));
            }
        };
        let look = cx.look();
        let says = div()
            .step(text::small())
            .text_color(look.ink.tertiary)
            .child(line.says.clone());
        let make = Button::new("offered-make", "Make it a workspace")
            .kind(ButtonKind::Bare)
            .size(ButtonSize::Small)
            .help("Everything you had on it on those days moves there")
            .on_press(press(Shell::make_offered));
        let refuse = Button::icon("offered-refuse", Sign::Close, "Don’t offer this again")
            .size(ButtonSize::Small)
            .help("Don’t offer this again")
            .on_press(press(Shell::refuse_offered));
        let row = div()
            .id("offered-line")
            .role(Role::Group)
            .aria_label(line.says.clone())
            .absolute()
            .left(px(at.x))
            .top(px(at.y))
            .h(size::control_s())
            .flex()
            .items_center()
            .gap(space::s8())
            .opacity(self.way.part())
            .child(says)
            .child(make)
            .child(refuse);
        root.child(row)
    }
}

impl Shell {
    /// Looks for what came back again today, whenever something stands here
    /// that didn't before.
    pub(super) fn show_offered(&mut self, cx: &mut Context<Self>) {
        let line = self.find_returning(cx).map(|found| {
            let date = self.day_here().unwrap_or_else(|| self.today());
            let says = says(&found.days, date, |day| self.day_called(day));
            (found.at, says)
        });
        let line = line.and_then(|(at, says)| {
            let under = self.rows.laid.row(at)?.rect;
            let says = says.into();
            Some(Line { under, says })
        });
        let (asked, may) = (self.offered.asked.is_some(), self.offered.may);
        let reduce = self.reduce();
        self.offering.update(cx, |layer, cx| {
            if line.is_none() && layer.line.is_none() {
                return;
            }
            layer.wants = line.is_some() && !asked;
            layer.may = may && line.is_some();
            layer.way.turn(layer.may, reduce);
            layer.line = line;
            cx.notify();
        });
    }

    fn find_returning(&mut self, cx: &Context<Self>) -> Option<Returning> {
        let here = self.workspace()?;
        let date = self.day_here().filter(|_| self.is_today())?;
        let rows = self.rows.order.iter().filter_map(|row| {
            let cards = self.cards_in(row);
            // A page that is opened every day is a place, and no subject.
            let asks =
                |kind: &CardKind| matches!(kind, CardKind::Search(_) | CardKind::AgentSession(_));
            cards.iter().find(|card| asks(&card.kind))?;
            let mut groups: Vec<_> = cards.iter().map(|card| card.group).collect();
            groups.sort_unstable();
            groups.dedup();
            Some(Today {
                at: row.id,
                groups,
                name: self.row_called(row, cx)?.to_string(),
                things: cards.len(),
            })
        });
        let rows: Vec<Today> = rows.collect();
        let places = &self.store.state.places;
        let days = places.days.clone();
        let read = self.offered.past.as_ref();
        let read = read.filter(|(of, _)| Arc::ptr_eq(of, &days));
        if self.offered.rows == rows && (read.is_some() || rows.is_empty()) {
            return self.offered.found.clone();
        }
        let is_new = self.offered.rows != rows;
        self.offered.rows = rows;
        let Some((_, past)) = read else {
            if is_new {
                self.read_asked(days, date, cx);
            }
            return self.offered.found.clone();
        };
        let named = places.active.iter().filter(|row| row.day.is_none());
        let named: Vec<String> = named.map(|row| about(&row.name)).collect();
        let taken = |of: &str| named.iter().any(|name| name == of);
        let found = returning(here, &self.offered.rows, past, taken);
        let of = found.as_ref().map(|found| (about(&found.name), date));
        if self.offered.asked != of {
            (self.offered.asked, self.offered.may) = (None, false);
        }
        self.offered.found.clone_from(&found);
        found
    }

    fn read_asked(&self, days: Arc<[PastDay]>, today: Date, cx: &Context<Self>) {
        let Some(since) = today.add_days(-BACK) else {
            return;
        };
        let read = self.store.link.asked_rows(since, today);
        cx.spawn(async move |this, cx| {
            let past = read.await;
            this.update(cx, |this, cx| {
                this.offered.past = Some((days, past));
                // Looked at again with them.
                this.offered.rows.clear();
                this.show_offered(cx);
            })
        })
        .detach();
    }

    /// It would be seen now, so this is the day it is offered on.
    fn ask_to_offer(&mut self, cx: &mut Context<Self>) {
        let (Some(found), Some(date)) = (&self.offered.found, self.day_here()) else {
            return;
        };
        let of = (about(&found.name), date);
        if self.offered.asked.as_ref() == Some(&of) {
            return;
        }
        let Some(began) = midnight(date) else {
            return;
        };
        self.offered.asked = Some(of.clone());
        let may = self.store.link.may_offer(of.0.clone(), began);
        cx.spawn(async move |this, cx| {
            let may = may.await;
            this.update(cx, |this, cx| {
                if this.offered.asked.as_ref() == Some(&of) {
                    this.offered.may = may;
                    this.show_offered(cx);
                }
            })
        })
        .detach();
    }

    /// Everything it was becomes a workspace, and they go on in there.
    pub(super) fn make_offered(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let Some(found) = self.offered.found.take() else {
            return;
        };
        let (rows, name) = (found.rows, found.name);
        let last = rows.last().map(|(_, row)| *row);
        let past = self.offered.past.as_ref().map(|(_, past)| &past[..]);
        let past = past.unwrap_or_default();
        let today = self.day_here().unwrap_or_else(|| self.today());
        let days = rows.iter().map(|(_, row)| {
            let of = past.iter().find(|of| of.row == *row);
            (*row, of.map_or(today, |of| of.day))
        });
        let days: super::whole::Days = days.collect();
        self.offered = Offered::default();
        self.then(
            Ask::Edit(Intent::Gather { rows, name }),
            move |s, done, window, cx| match done.and_then(|done| done.workspace) {
                Some(made) => {
                    s.enter_workspace(made, window, cx);
                    s.coming.wants(last);
                    s.coming.together = Some(days);
                }
                None => s.notice("It could not be made just now", cx),
            },
        );
        self.show_offered(cx);
    }

    fn refuse_offered(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(found) = &self.offered.found else {
            return;
        };
        let refused = self.store.link.refuse_offer(about(&found.name));
        cx.background_spawn(refused).detach();
        self.offered.may = false;
        self.focus_canvas(window, cx);
        self.show_offered(cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn past(ago: i32, name: &str, things: u32) -> AskedRow {
        AskedRow {
            workspace: WorkspaceId::generate(),
            day: today().add_days(-ago).unwrap(),
            row: GroupId::generate(),
            name: name.into(),
            things,
        }
    }

    fn today() -> Date {
        Date::new(2026, 12, 29).unwrap()
    }

    #[test]
    fn a_subject_of_three_days_is_offered_with_all_it_was() {
        let here = WorkspaceId::generate();
        let row = |name: &str, things| Today {
            at: 1,
            groups: vec![GroupId::generate()],
            name: name.to_owned(),
            things,
        };
        let days = [
            past(4, "Coffee grinders", 3),
            past(1, "coffee grinder", 1),
            past(1, "Coffee machines", 7),
        ];
        let rows = [row("weather warsaw", 1), row("coffee grinder", 2)];
        let free = |_: &str| false;
        let found = returning(here, &rows, &days, free).expect("it came back");
        let all = [&days[0], &days[1]].map(|row| (row.workspace, row.row));
        assert_eq!(found.rows[..2], all);
        assert_eq!(found.rows[2..], [(here, rows[1].groups[0])]);
        let said = says(&found.days, today(), |_| "Friday".into());
        assert_eq!(said, "You were at this on Friday and yesterday too");
        // It has a workspace already.
        assert_eq!(returning(here, &rows, &days, |_| true), None);
        // Twice is a question asked again.
        assert_eq!(returning(here, &rows, &days[..1], free), None);
        // Looked up every day, and nothing was opened from it.
        let days: Vec<_> = (1..9).map(|ago| past(ago, "weather warsaw", 1)).collect();
        assert_eq!(returning(here, &rows, &days, free), None);
    }
}
