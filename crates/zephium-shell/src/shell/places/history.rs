//! The pages a person has been on, by day. What is removed can be brought
//! back for a moment; only clearing everything can't, so that asks first.

use std::rc::Rc;

use gpui::{
    div, AnyElement, Context, InteractiveElement as _, IntoElement, ParentElement, Pixels,
    SharedString, Styled, Window,
};
use zephium_core::tasks::Date;
use zephium_host::contract::Ask as Wish;
use zephium_host::history::HistoryAsk;
use zephium_ui::parts::place::{Empty, GroupHead, PlaceHead, PlaceRow};
use zephium_ui::parts::{
    Ask, Body, Button, ButtonKind, ButtonSize, Menu, MenuButton, MenuItem, Opens, Tone,
};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{size, ActiveLook as _};

use super::act;
use super::words::say_day;
use crate::shell::Shell;

#[derive(Clone)]
pub(super) enum Line {
    Day(SharedString, usize),
    /// One page on one day, at its last time, and how often it was open.
    Visit {
        at: usize,
        time: SharedString,
        times: usize,
    },
    /// When else that day, asked for.
    Again(SharedString),
}

/// The lines of the visits read so far, made once for each reading.
#[derive(Default)]
pub(super) struct Lines {
    of: Option<(usize, usize, Date, Option<i64>)>,
    lines: Rc<[Line]>,
    /// The visit whose other times are shown.
    unfolded: Option<i64>,
}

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

/// Every time but the last one, as a sentence.
fn again(times: &[u16]) -> SharedString {
    const SAID: usize = 8;
    let said: Vec<_> = times.iter().take(SAID).map(|m| clock(*m)).collect();
    let mut words = format!("Also at {}", said.join(", "));
    if times.len() > SAID {
        words.push_str(&format!(" and {} times before", times.len() - SAID));
    }
    words.into()
}

impl Shell {
    fn history_lines(&self) -> Rc<[Line]> {
        self.everyday.lines.borrow().lines.clone()
    }

    fn read_lines(&self) -> Rc<[Line]> {
        let Some(view) = &self.everyday.view else {
            return Rc::default();
        };
        let visits = &view.history.value.visits;
        let today = self.today();
        let mut kept = self.everyday.lines.borrow_mut();
        let of = Some((visits.as_ptr() as usize, visits.len(), today, kept.unfolded));
        if kept.of == of {
            return kept.lines.clone();
        }
        // By day, and in it by page: the visit it was last open at, and the
        // minutes of all of them, latest first.
        type Page = (usize, Vec<u16>);
        let mut days: Vec<(Date, indexmap::IndexMap<&str, Page>)> = Vec::new();
        for (at, visit) in visits.iter().enumerate() {
            let Some((date, minute)) = crate::pages::workflows::Clock::local_at(visit.visited_at)
            else {
                continue;
            };
            if days.last().is_none_or(|(day, _)| *day != date) {
                days.push((date, indexmap::IndexMap::new()));
            }
            if let Some((_, pages)) = days.last_mut() {
                let page = pages.entry(&visit.url).or_insert((at, Vec::new()));
                page.1.push(minute);
            }
        }
        let mut lines: Vec<Line> = Vec::with_capacity(visits.len() + 16);
        for (date, pages) in days {
            lines.push(Line::Day(say_day(date, today).into(), pages.len()));
            for (at, times) in pages.into_values() {
                lines.push(Line::Visit {
                    at,
                    time: clock(times[0]),
                    times: times.len(),
                });
                if times.len() > 1 && kept.unfolded == Some(visits[at].id) {
                    lines.push(Line::Again(again(&times[1..])));
                }
            }
        }
        kept.of = of;
        kept.lines = lines.into();
        kept.lines.clone()
    }

    fn unfold_times(&mut self, visit: i64, cx: &mut Context<Self>) {
        let mut kept = self.everyday.lines.borrow_mut();
        kept.unfolded = (kept.unfolded != Some(visit)).then_some(visit);
        drop(kept);
        self.everyday.at = None;
        cx.notify();
    }

    pub(super) fn history_rows(&self) -> Vec<usize> {
        let lines = self.history_lines();
        let visits = lines.iter().enumerate();
        visits
            .filter(|(_, l)| matches!(l, Line::Visit { .. }))
            .map(|(n, _)| n)
            .collect()
    }

    fn visit(&self, row: usize) -> Option<zephium_core::ports::store::HistoryVisit> {
        let Some(Line::Visit { at, .. }) = self.history_lines().get(row).cloned() else {
            return None;
        };
        let view = self.everyday.view.as_ref()?;
        view.history.value.visits.get(at).cloned()
    }

    pub(super) fn open_visit(
        &mut self,
        row: usize,
        new: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(visit) = self.visit(row) {
            self.visit_address(visit.url, visit.title, new, window, cx);
        }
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

    /// What can be cleared, behind one button.
    pub(super) fn clear_menu(&self, tall: ButtonSize, cx: &Context<Self>) -> impl IntoElement {
        let item = |id: &'static str, name: &'static str, how: Clear| {
            MenuItem::new(id, name)
                .on_press(act(cx, move |this, _, cx| this.clear_history(how, cx)))
        };
        let menu = Menu::new("clear-menu", size::kept() * 1.7)
            .group(vec![
                item("clear-hour", "The last hour", Clear::Hour),
                item("clear-today", "Today", Clear::Today),
                item("clear-day", "The last 24 hours", Clear::Day),
                item("clear-week", "The last 7 days", Clear::Week),
                item("clear-month", "The last 4 weeks", Clear::FourWeeks),
            ])
            .group(vec![item("clear-all", "All history…", Clear::All).danger()]);
        Opens::new(
            "clear-history",
            move |open, press| {
                MenuButton::new("clear-button", "Clear")
                    .size(tall)
                    .open(open)
                    .on_press(move |window, cx| press(window, cx))
            },
            Body::Menu(menu),
        )
        .anchor(gpui::Anchor::TopRight)
    }

    /// Whether all of it should go, over the place that asks.
    pub(super) fn render_sure(&self, cx: &Context<Self>) -> Option<AnyElement> {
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
                        .width(size::ask())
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

    pub(super) fn render_history(
        &mut self,
        wide: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let lines = self.read_lines();
        let (line, words) = self.find_line("Find a page you were on", lines.len(), window, cx);
        if self.everyday.asked.as_deref() != Some(&words) {
            self.everyday.asked = Some(words.clone());
            self.everyday.at = None;
            self.browse(Wish::History(HistoryAsk::Search(words.clone())), cx);
        }
        let page = self.everyday.view.as_ref().map(|v| v.history.clone());
        let loaded = page.as_ref().is_some_and(|p| p.value.loaded);
        let none = if !lines.is_empty() || !loaded {
            None
        } else if words.is_empty() {
            Some(Empty::new(
                "No pages yet",
                "Every page you open shows up here, so you can find it again by a word you \
                 remember.",
            ))
        } else {
            Some(Empty::new(
                "No page like that",
                "Try fewer letters, or the name of the site.",
            ))
        };
        let mut title = PlaceHead::new(self.tr("History"));
        if none.is_none() && loaded {
            title = title.end(self.clear_menu(ButtonSize::Small, cx));
        }
        let head = div()
            .flex()
            .flex_col()
            .gap(zephium_ui::tokens::space::s16())
            .child(title)
            .child(line)
            .into_any_element();
        let sure = self.render_sure(cx);
        let count = lines.len();
        let list = self.list_place(
            super::everyday::ListPlace {
                name: "history",
                wide,
                head,
                rows: count,
                none,
            },
            move |this, n, window, cx| {
                if n + 20 > count {
                    this.read_more(cx);
                }
                this.history_line(&lines, n, window, cx)
            },
            cx,
        );
        div()
            .relative()
            .size_full()
            .child(list)
            .children(sure)
            .into_any_element()
    }

    fn read_more(&mut self, cx: &mut Context<Self>) {
        let more = self
            .everyday
            .view
            .as_ref()
            .is_some_and(|v| v.history.value.more);
        if more && !std::mem::replace(&mut self.everyday.more, true) {
            self.browse(Wish::History(HistoryAsk::More), cx);
        }
    }

    fn history_line(
        &mut self,
        lines: &[Line],
        n: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let (at, time, times) = match lines.get(n) {
            Some(Line::Day(name, count)) => {
                return GroupHead::new(("day", n), name.clone(), *count).into_any_element()
            }
            Some(Line::Visit { at, time, times }) => (*at, time.clone(), *times),
            Some(Line::Again(words)) => {
                return PlaceRow::new(("again", n), words.clone())
                    .lead(div().size(size::icon_m()))
                    .quiet()
                    .into_any_element()
            }
            None => return div().into_any_element(),
        };
        let visit = self
            .everyday
            .view
            .as_ref()
            .and_then(|v| v.history.value.visits.get(at).cloned());
        let Some(visit) = visit else {
            return div().into_any_element();
        };
        let site = crate::media::site(&visit.url);
        let name = if visit.title.trim().is_empty() {
            site.clone().unwrap_or_else(|| visit.url.clone())
        } else {
            visit.title.clone()
        };
        let here = self.everyday.at == Some(n);
        let mut row = PlaceRow::new(("visit", visit.id as usize), name.clone())
            .spoken(format!(
                "{name}, {}, {time}",
                site.as_deref().unwrap_or_default()
            ))
            .lead(
                self.site_lead(&visit.url, &name)
                    .draw(look.ink.secondary, &look),
            )
            .end(time, Tone::Plain)
            .cursor(here, here && window.last_input_was_keyboard())
            .on_press(act(cx, move |this, window, cx| {
                this.open_visit(n, false, window, cx)
            }))
            .action(
                Button::icon(("new-visit", n), Sign::Open, "Open as new page")
                    .size(ButtonSize::Small)
                    .on_press(act(cx, move |s, w, cx| s.open_visit(n, true, w, cx))),
            );
        if times > 1 {
            let id = visit.id;
            row = row.before_end(
                Button::new(("times", id as usize), format!("{times} times"))
                    .kind(ButtonKind::Bare)
                    .size(ButtonSize::Small)
                    .on_press(act(cx, move |this, _, cx| this.unfold_times(id, cx))),
            );
        }
        if let Some(site) = site {
            row = row.detail(site.clone()).action(
                Button::icon(
                    ("forget-site", visit.id as usize),
                    Sign::Shield,
                    format!("Forget every page of {site}"),
                )
                .size(ButtonSize::Small)
                .on_press(act(cx, move |this, _, cx| {
                    this.forget_site(site.clone(), cx)
                })),
            );
        }
        row.action(
            Button::icon(("remove-visit", visit.id as usize), Sign::Delete, "Remove")
                .size(ButtonSize::Small)
                .on_press(act(cx, move |this, _, cx| this.remove_visit(n, cx))),
        )
        .into_any_element()
    }
}

#[cfg(debug_assertions)]
impl Shell {
    /// Shows the other times of the first page that has some.
    pub fn unfold_in_history(&mut self, cx: &mut Context<Self>) {
        let lines = self.history_lines();
        let row = lines
            .iter()
            .position(|l| matches!(l, Line::Visit { times, .. } if *times > 1));
        if let Some(visit) = row.and_then(|row| self.visit(row)) {
            self.unfold_times(visit.id, cx);
        }
    }
    /// Forgets the site of the first page, or asks to clear everything.
    pub fn forget_in_history(&mut self, all: bool, cx: &mut Context<Self>) {
        if all {
            return self.clear_history(Clear::All, cx);
        }
        let first = self.history_rows().first().and_then(|row| self.visit(*row));
        if let Some(site) = first.and_then(|visit| crate::media::site(&visit.url)) {
            self.forget_site(site, cx);
        }
    }
}
