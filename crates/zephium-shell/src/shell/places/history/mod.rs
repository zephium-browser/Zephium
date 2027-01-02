//! The pages a person has been on, by day and by what they were looking for,
//! with those they closed lately above them. What is removed can be brought back for a moment; only
//! clearing everything can't, so that asks first.

mod draw;
mod lines;

use std::rc::Rc;

use gpui::{
    div, AnyElement, Context, InteractiveElement as _, IntoElement, MouseButton, ParentElement,
    Pixels, SharedString, Styled, Window,
};
use zephium_core::ports::store::HistoryVisit;
use zephium_host::contract::Ask as Wish;
use zephium_host::history::{Find, HistoryAsk};
use zephium_ui::parts::{
    Ask, Body, Button, ButtonKind, ButtonSize, Menu, MenuButton, MenuItem, Opens, Tone,
};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{size, space, ActiveLook as _};

use super::listed::Of;
use super::{act, act_at, Panel};
use crate::shell::menu::Subject;
use crate::shell::Shell;
use lines::Line;
pub(super) use lines::Lines;

/// How much of it to clear.
#[derive(Clone, Copy)]
pub(super) enum Clear {
    Hour,
    Today,
    Day,
    Week,
    FourWeeks,
    All,
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

pub(super) fn clock(minute: u16) -> SharedString {
    super::words::clock(minute).into()
}

fn visits(n: u32) -> String {
    if n == 1 {
        "1 visit".into()
    } else {
        format!("{n} visits")
    }
}

/// What a page is called: its title, else its site.
pub(super) fn page_name(title: &str, url: &str) -> String {
    match title.trim() {
        "" => crate::media::site(url).unwrap_or_else(|| url.to_owned()),
        title => title.to_owned(),
    }
}

impl Shell {
    fn unfold_times(&mut self, visit: i64, cx: &mut Context<Self>) {
        self.everyday.lines.get_mut().unfold(visit);
        cx.notify();
    }

    pub(super) fn history_rows(&self) -> Vec<usize> {
        self.everyday.lines.borrow().chosen()
    }

    /// The same, as they stand beside each other.
    pub(super) fn history_across(&self) -> Vec<Vec<usize>> {
        let lines = self.everyday.lines.borrow();
        let list = self.listed(Of::History);
        lines.across(list.grid(), list.across.max(1))
    }

    fn visit(&self, row: usize) -> Option<HistoryVisit> {
        self.everyday.lines.borrow().visit(row).cloned()
    }

    fn row_of(&self, visit: i64) -> Option<usize> {
        let lines = self.everyday.lines.borrow();
        (0..lines.len()).find(|row| lines.visit(*row).is_some_and(|v| v.id == visit))
    }

    pub(super) fn open_visit(
        &mut self,
        row: usize,
        new: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let line = self.everyday.lines.borrow().get(row).cloned();
        match line {
            Some(Line::Closed(page)) => {
                self.reopen(Some((page.card, page.revision)), window, cx);
            }
            Some(Line::MoreClosed(_)) => {
                self.everyday.lines.get_mut().show_closed();
                cx.notify();
            }
            Some(Line::More { group, .. }) => {
                self.everyday.lines.get_mut().open_group(group);
                cx.notify();
            }
            Some(Line::Search { words, .. }) => self.search_again(words.to_string(), window, cx),
            Some(Line::KeptIn { name, .. }) => self.open_kept_in(&name, window, cx),
            Some(Line::Visit { .. }) => {
                if let Some(visit) = self.visit(row) {
                    self.visit_address(visit.url, visit.title, new, window, cx);
                }
            }
            _ => {}
        }
    }

    /// The collection a page was kept in.
    fn open_kept_in(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let view = self.everyday.view.as_ref();
        let list = view.map(|v| v.bookmarks.value.clone()).unwrap_or_default();
        match list.collections.iter().find(|n| *n.title == *name) {
            Some(node) => self.open_collection(node.id, window, cx),
            None => self.bring(Panel::Bookmarks, cx),
        }
    }

    /// The same search once more, as from the field.
    fn search_again(&mut self, query: String, window: &mut Window, cx: &mut Context<Self>) {
        self.show_panel(None, cx);
        if self.place != crate::shell::Place::Canvas {
            self.go_back(window, cx);
        }
        let mode = self.field_mode(cx);
        let search = crate::shell::search::Search {
            query: query.clone().into(),
            mode,
        };
        self.begin_search(search, cx);
        cx.emit(crate::shell::SearchAsked {
            query,
            mode,
            depth: zephium_search::Depth::Engine,
        });
        self.focus_canvas(window, cx);
        cx.notify();
    }

    pub(super) fn remove_visit(&mut self, row: usize, cx: &mut Context<Self>) {
        if let Some(visit) = self.visit(row) {
            // The row stands for the whole day of that page, up to its last
            // visit, also for those not read yet.
            let Some((_, minute)) = crate::pages::workflows::Clock::local_at(visit.visited_at)
            else {
                return;
            };
            let into = i64::from(minute) * 60 + visit.visited_at.rem_euclid(60);
            let ask = HistoryAsk::RemovePage {
                url: visit.url,
                start: (visit.visited_at - into).max(0),
                end: visit.visited_at + 1,
            };
            self.forget_visits(ask, "Removed".into(), cx);
        }
    }

    fn forget_site(&mut self, site: String, cx: &mut Context<Self>) {
        let words = format!("Forgot {site}");
        self.listed_mut(Of::History).site = None;
        self.forget_visits(HistoryAsk::ForgetSite(site), words, cx);
    }

    fn forget_visits(&mut self, ask: HistoryAsk, words: String, cx: &mut Context<Self>) {
        self.browse_then(
            Wish::History(ask),
            move |this, done, cx| {
                if let Err(words) = done {
                    return this.notice(words, cx);
                }
                let page = this.everyday.view.as_ref().map(|v| v.history.value.clone());
                let Some(page) = page else { return };
                let undo: Option<(&'static str, super::everyday::Run)> =
                    (page.kept > 0).then(|| {
                        let run: super::everyday::Run = Rc::new(|this: &mut Shell, _, cx| {
                            this.unsay(cx);
                            this.browse(Wish::History(HistoryAsk::Restore), cx);
                        });
                        ("Undo", run)
                    });
                let words = match page.removed {
                    0 => "There was nothing to remove".to_owned(),
                    n if words == "Removed" => format!("Removed {}", visits(n)),
                    n => format!("{words} · {}", visits(n)),
                };
                this.say(Sign::Delete, words, undo, cx);
            },
            cx,
        );
    }

    pub(super) fn clear_history(&mut self, how: Clear, cx: &mut Context<Self>) {
        let (start, words) = match how {
            Clear::Hour => (now() - 3600, "Cleared the last hour"),
            Clear::Today => (
                crate::pages::workflows::Clock::day_start().unwrap_or_else(|| now() - 86_400),
                "Cleared today",
            ),
            Clear::Day => (now() - 86_400, "Cleared the last 24 hours"),
            Clear::FourWeeks => (now() - 28 * 86_400, "Cleared the last 4 weeks"),
            Clear::Week => (now() - 7 * 86_400, "Cleared the last 7 days"),
            Clear::All => {
                self.everyday.sure = true;
                cx.notify();
                return;
            }
        };
        // Up to a moment from now, for a visit written while this is asked.
        let end = now() + 60;
        self.forget_visits(HistoryAsk::Range { start, end }, words.into(), cx);
    }

    /// How much of it to clear.
    fn clear_choices(&self, cx: &Context<Self>) -> Menu {
        let item = |id: &'static str, name: &'static str, how: Clear| {
            MenuItem::new(id, name)
                .on_press(act(cx, move |this, _, cx| this.clear_history(how, cx)))
        };
        Menu::new("clear-menu", size::kept() * 1.7)
            .group(vec![
                item("clear-hour", "Last hour", Clear::Hour),
                item("clear-today", "Today", Clear::Today),
                item("clear-day", "Last 24 hours", Clear::Day),
                item("clear-week", "Last 7 days", Clear::Week),
                item("clear-month", "Last 4 weeks", Clear::FourWeeks),
            ])
            .group(vec![item("clear-all", "All history…", Clear::All).danger()])
    }

    /// What can be cleared, behind one button.
    pub(super) fn clear_menu(&self, tall: ButtonSize, cx: &Context<Self>) -> impl IntoElement {
        let menu = self.clear_choices(cx);
        Opens::new(
            "clear-history",
            move |open, press| {
                MenuButton::new("clear-button", "Clear")
                    .kind(ButtonKind::Bare)
                    .size(tall)
                    .open(open)
                    .on_press(move |window, cx| press(window, cx))
            },
            Body::Menu(menu),
        )
        .anchor(gpui::Anchor::TopRight)
    }

    /// Whether all of it should go, over the place that asks.
    pub(super) fn render_sure(&self, wide: Pixels, cx: &Context<Self>) -> Option<AnyElement> {
        if !self.everyday.sure {
            return None;
        }
        let look = cx.look();
        Some(
            div()
                .id("clear-sure")
                .absolute()
                .inset_0()
                .occlude()
                .flex()
                .items_center()
                .justify_center()
                .bg(look.tone.well.opacity(0.75))
                .child(
                    Ask::new("clear-ask", Sign::Delete, "Clear all of your history?")
                        .tone(Tone::Bad)
                        .means(
                            "Every page you have been on is removed from this computer, and \
                             can’t be brought back. You stay signed in where you are.",
                        )
                        .width(size::ask().min(wide - space::s16() * 2.))
                        .answer(Button::new("clear-no", "Keep it").on_press(act(
                            cx,
                            |this, window, cx| {
                                this.everyday.sure = false;
                                this.focus_place(window, cx);
                                cx.notify();
                            },
                        )))
                        .answer(
                            Button::new("clear-yes", "Clear all")
                                .kind(ButtonKind::Danger)
                                .on_press(act(cx, |this, window, cx| {
                                    this.everyday.sure = false;
                                    this.focus_place(window, cx);
                                    this.forget_visits(
                                        HistoryAsk::Clear,
                                        "Cleared all history".into(),
                                        cx,
                                    );
                                })),
                        ),
                )
                .into_any_element(),
        )
    }

    /// What can be done with one page of the list.
    pub(in crate::shell) fn render_visit_menu(
        &self,
        visit: i64,
        cx: &Context<Self>,
    ) -> Option<Menu> {
        let row = self.row_of(visit)?;
        let visit = self.visit(row)?;
        let mut menu = vec![
            self.item("visit-new", "Open as new page", cx, move |s, w, cx| {
                s.open_visit(row, true, w, cx)
            })
            .sign(Sign::Open),
            self.keep_item(visit.url.clone(), visit.title.clone(), cx),
            self.copy_item(visit.url.clone(), cx),
        ];
        let plain = self.listed(Of::History).grid().is_empty();
        if plain && self.everyday.lines.borrow().times(row) > 1 {
            let id = visit.id;
            let run =
                move |s: &mut Self, _: &mut Window, cx: &mut Context<Self>| s.unfold_times(id, cx);
            menu.push(
                self.item("visit-times", "Other times that day", cx, run)
                    .sign(Sign::Clock),
            );
        }
        let mut last = vec![self
            .item("visit-remove", "Remove", cx, move |s, _, cx| {
                s.remove_visit(row, cx)
            })
            .sign(Sign::Delete)];
        if let Some(site) = crate::media::site(&visit.url) {
            let only = SharedString::from(site.clone());
            menu.push(
                self.item("visit-site", format!("Only {site}"), cx, move |s, _, cx| {
                    s.only_site(Of::History, Some(only.clone()), cx)
                })
                .sign(Sign::Search),
            );
            last.push(
                self.item(
                    "visit-forget",
                    format!("Forget {site}"),
                    cx,
                    move |s, _, cx| s.forget_site(site.clone(), cx),
                )
                .sign(Sign::Shield),
            );
        }
        Some(
            Menu::new("visit-menu", size::menu_wide())
                .group(menu)
                .group(last),
        )
    }

    fn keep_item(&self, url: String, title: String, cx: &Context<Self>) -> MenuItem {
        self.item("visit-keep", "Bookmark", cx, move |s, _, cx| {
            s.bookmark_found(&[(title.clone().into(), url.clone())], cx)
        })
        .sign(Sign::Bookmark)
    }

    pub(super) fn copy_item(&self, url: String, cx: &Context<Self>) -> MenuItem {
        self.item("copy-address", "Copy address", cx, move |_, _, cx| {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(url.clone()));
        })
        .sign(Sign::Copy)
    }
}

/// The button of a row that opens what a right press opens too.
pub(super) fn more_button(
    id: impl Into<gpui::ElementId>,
    subject: Subject,
    cx: &Context<Shell>,
) -> Button {
    Button::icon(id, Sign::More, "More")
        .size(ButtonSize::Small)
        .on_open(act_at(cx, move |s, at, w, cx| {
            s.open_menu(subject, at, w, cx)
        }))
}

pub(super) fn with_menu(
    row: impl IntoElement,
    subject: Subject,
    cx: &Context<Shell>,
) -> AnyElement {
    div()
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |s, e: &gpui::MouseDownEvent, w, cx| {
                s.open_menu(subject, e.position, w, cx);
                cx.stop_propagation();
            }),
        )
        .child(row)
        .into_any_element()
}

#[cfg(debug_assertions)]
impl Shell {
    /// Shows the other times of the first page that has some.
    pub fn unfold_in_history(&mut self, cx: &mut Context<Self>) {
        let row = {
            let lines = self.everyday.lines.borrow();
            (0..lines.len()).find(|n| lines.times(*n) > 1)
        };
        if let Some(visit) = row.and_then(|row| self.visit(row)) {
            self.unfold_times(visit.id, cx);
        }
    }
    /// Forgets the site of the first page, or asks to clear everything.
    pub fn forget_in_history(&mut self, all: bool, cx: &mut Context<Self>) {
        if all {
            return self.clear_history(Clear::All, cx);
        }
        let first = self
            .history_rows()
            .into_iter()
            .find_map(|row| self.visit(row));
        if let Some(site) = first.and_then(|visit| crate::media::site(&visit.url)) {
            self.forget_site(site, cx);
        }
    }
}
