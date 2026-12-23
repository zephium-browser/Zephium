//! The pages a person has been on, by day, with those they closed lately
//! above them. What is removed can be brought back for a moment; only
//! clearing everything can't, so that asks first.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    div, AnyElement, Context, InteractiveElement as _, IntoElement, MouseButton, ParentElement,
    Pixels, SharedString, StatefulInteractiveElement as _, Styled, Window,
};
use zephium_core::ports::store::HistoryVisit;
use zephium_core::product::ClosedPage;
use zephium_core::tasks::Date;
use zephium_host::bookmarks::BookmarkAsk;
use zephium_host::contract::Ask as Wish;
use zephium_host::history::{Find, HistoryAsk, Visits};
use zephium_ui::parts::place::{column, Empty, GroupHead, PlaceRow};
use zephium_ui::parts::{
    Ask, Body, Button, ButtonKind, ButtonSize, Menu, MenuButton, MenuItem, Opens, Tone,
};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{size, ActiveLook as _};

use super::act;
use super::library::Looked;
use super::words::{say_past, LocalDays};
use crate::shell::menu::Subject;
use crate::shell::Shell;

/// So many closed pages are shown before the visits.
const CLOSED: usize = 3;

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Line {
    ClosedHead,
    Closed(ClosedPage),
    MoreClosed(usize),
    Day(Date),
    /// One page on one day, at its last time, and how often it was open.
    Visit {
        part: u32,
        at: u32,
        minute: u16,
        times: u32,
    },
    /// When else that day, asked for.
    Again(SharedString),
    NotRead,
    Elsewhere,
}

/// The lines of the visits read so far, made once for each reading.
#[derive(Default)]
pub(super) struct Lines {
    visits: Visits,
    today: Option<Date>,
    lines: Rc<Vec<Line>>,
    /// The visit whose other times are shown.
    unfolded: Option<i64>,
    stale: bool,
    /// While the pointer is over them, what is visited now waits for it to
    /// leave: a row never moves from under a hand.
    floor: Option<(i64, i64)>,
    above: Vec<Line>,
    below: Option<Line>,
}

impl Lines {
    #[cfg(test)]
    pub(super) fn again(&mut self) -> usize {
        self.read().len()
    }

    fn take(&mut self, visits: &Visits, today: Date) {
        let (old, new) = (self.visits.parts(), visits.parts());
        let same = old.len() == new.len() && old.iter().zip(new).all(|(a, b)| Arc::ptr_eq(a, b));
        if same && self.today == Some(today) && !self.stale {
            return;
        }
        self.visits = visits.clone();
        self.today = Some(today);
        self.stale = false;
        self.lines = Rc::new(self.read());
    }

    fn read(&self) -> Vec<Line> {
        let mut days = LocalDays::default();
        let mut lines = Vec::with_capacity(self.visits.len() + 16);
        // Where each page of the day stands in the lines.
        let mut pages: HashMap<&str, usize> = HashMap::new();
        let mut day = None;
        let mut again: Option<(usize, &str, Vec<u16>)> = None;
        let unfold = |lines: &mut Vec<Line>, times: Option<(usize, &str, Vec<u16>)>| {
            if let Some((at, _, times)) = times.filter(|(_, _, times)| !times.is_empty()) {
                lines.insert(at + 1, Line::Again(other_times(&times)));
            }
        };
        for (part, visits) in self.visits.parts().iter().enumerate() {
            for (at, visit) in visits.iter().enumerate() {
                let when = (visit.visited_at, visit.id);
                if self.floor.is_some_and(|floor| when > floor) {
                    continue;
                }
                let Some((date, minute)) = days.at(visit.visited_at) else {
                    continue;
                };
                if day != Some(date) {
                    unfold(&mut lines, again.take());
                    day = Some(date);
                    pages.clear();
                    lines.push(Line::Day(date));
                }
                if let Some(row) = pages.get(visit.url.as_str()) {
                    if let Line::Visit { times, .. } = &mut lines[*row] {
                        *times += 1;
                    }
                    if let Some((_, _, times)) = again.as_mut().filter(|(_, u, _)| *u == visit.url)
                    {
                        times.push(minute);
                    }
                    continue;
                }
                pages.insert(&visit.url, lines.len());
                if self.unfolded == Some(visit.id) {
                    again = Some((lines.len(), &visit.url, Vec::new()));
                }
                lines.push(Line::Visit {
                    part: part as u32,
                    at: at as u32,
                    minute,
                    times: 1,
                });
            }
        }
        unfold(&mut lines, again);
        lines
    }

    pub(super) fn len(&self) -> usize {
        self.above.len() + self.lines.len() + usize::from(self.below.is_some())
    }

    fn get(&self, row: usize) -> Option<&Line> {
        let above = self.above.len();
        let below = above + self.lines.len();
        match row {
            _ if row < above => self.above.get(row),
            _ if row < below => self.lines.get(row - above),
            _ if row == below => self.below.as_ref(),
            _ => None,
        }
    }

    fn visit(&self, row: usize) -> Option<&HistoryVisit> {
        let Some(Line::Visit { part, at, .. }) = self.get(row) else {
            return None;
        };
        self.visits.parts().get(*part as usize)?.get(*at as usize)
    }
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
fn other_times(times: &[u16]) -> SharedString {
    const SAID: usize = 8;
    let said: Vec<_> = times.iter().take(SAID).map(|m| clock(*m)).collect();
    let mut words = format!("Also at {}", said.join(", "));
    if times.len() > SAID {
        words.push_str(&format!(" and {} times before", times.len() - SAID));
    }
    words.into()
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
        let kept = self.everyday.lines.get_mut();
        kept.unfolded = (kept.unfolded != Some(visit)).then_some(visit);
        kept.stale = true;
        self.everyday.at = None;
        cx.notify();
    }

    pub(super) fn history_rows(&self) -> Vec<usize> {
        let lines = self.everyday.lines.borrow();
        let chosen = |line: &Line| {
            matches!(
                line,
                Line::Visit { .. } | Line::Closed(_) | Line::MoreClosed(_)
            )
        };
        (0..lines.len())
            .filter(|row| lines.get(*row).is_some_and(chosen))
            .collect()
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
                let page = Some((page.card, page.revision));
                self.reopen(page, window, cx);
            }
            Some(Line::MoreClosed(_)) => {
                self.everyday.library.all_closed = true;
                cx.notify();
            }
            Some(Line::Visit { .. }) => {
                if let Some(visit) = self.visit(row) {
                    self.visit_address(visit.url, visit.title, new, window, cx);
                }
            }
            _ => {}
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
        self.everyday.library.site = None;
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
        width: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let count = self.everyday.lines.borrow().len();
        let (line, words) = self.find_line(count, window, cx);
        let looked = self.looked_for(&words);
        let find = Find {
            words: looked.words.clone(),
            site: looked.site.as_ref().map(|s| s.to_string()),
            span: looked.span(),
        };
        let asked = format!("{find:?}");
        if self.everyday.asked.as_ref() != Some(&asked) {
            self.everyday.asked = Some(asked);
            self.everyday.at = None;
            self.places
                .hands
                .middle
                .list
                .scroll_to_item(0, gpui::ScrollStrategy::Top);
            self.find_visits(find.clone(), cx);
        }
        let page = self.everyday.view.as_ref().map(|v| v.history.value.clone());
        let page = page.unwrap_or_default();
        self.history_lines(&page, &looked);
        let count = self.everyday.lines.borrow().len();
        let read = page.loaded && page.find == find;
        let failed = self.everyday.library.failed;
        let nothing = page.visits.is_empty() && self.everyday.lines.borrow().above.is_empty();
        let none = if !nothing || !(read || failed) {
            None
        } else if failed {
            Some(
                Empty::new(
                    "Couldn’t read your history",
                    "Nothing is lost. It is still on this computer.",
                )
                .action(self.read_again(cx)),
            )
        } else if looked.is_empty() {
            Some(Empty::new(
                "No pages yet",
                "Every page you open shows up here, so you can find it again by a word, a day \
                 or its site.",
            ))
        } else {
            let how = if looked.days.is_some() {
                "Try another day, or fewer words."
            } else {
                "Try fewer letters, or a word from its address."
            };
            Some(Empty::new("No page like that", how).action(self.elsewhere(cx)))
        };
        let mut tools = Vec::new();
        if read && (!nothing || !looked.is_empty()) {
            tools.push(self.clear_menu(ButtonSize::Small, cx).into_any_element());
        }
        let mut chips = self.library_chips(&words, &looked, cx);
        if let Some(site) = looked.site.clone() {
            chips.push(
                Button::new("forget-site", "Forget this site")
                    .kind(ButtonKind::Bare)
                    .size(ButtonSize::Small)
                    .on_press(act(cx, move |s, _, cx| s.forget_site(site.to_string(), cx)))
                    .into_any_element(),
            );
        }
        let found = page.visits.iter().take(40).map(|v| v.url.as_str());
        chips.extend(self.site_offer(&looked, found, cx));
        let head = self.library_head(None, tools, line, chips, cx);
        let sure = self.render_sure(cx);
        let list = self.list_place(
            super::everyday::ListPlace {
                name: "history",
                wide: column(width),
                head,
                rows: count,
                none,
            },
            move |this, n, window, cx| {
                if n + 60 > count {
                    this.read_more(cx);
                }
                this.history_line(n, window, cx)
            },
            cx,
        );
        let list = div()
            .id("history-hover")
            .size_full()
            .on_hover(cx.listener(|s, over: &bool, _, cx| {
                let kept = s.everyday.lines.get_mut();
                kept.floor = over.then(|| newest(&kept.visits)).flatten();
                kept.stale = true;
                cx.notify();
            }))
            .child(list);
        div()
            .relative()
            .size_full()
            .child(list)
            .children(sure)
            .into_any_element()
    }

    fn find_visits(&mut self, find: Find, cx: &mut Context<Self>) {
        self.everyday.library.failed = false;
        self.browse_then(
            Wish::History(HistoryAsk::Find(find)),
            |s, done, _| s.everyday.library.failed = done.is_err(),
            cx,
        );
    }

    fn read_again(&self, cx: &Context<Self>) -> Button {
        Button::new("read-again", "Try again").on_press(act(cx, |s, _, cx| {
            s.everyday.asked = None;
            s.everyday.library.failed = false;
            cx.notify();
        }))
    }

    fn history_lines(&self, page: &zephium_host::history::HistoryPage, looked: &Looked) {
        let mut kept = self.everyday.lines.borrow_mut();
        kept.take(&page.visits, self.today());
        let span = looked.span();
        let found = |page: &&ClosedPage| {
            let site = crate::media::site(&page.url).unwrap_or_default();
            looked.in_words(&[&page.title, &page.url])
                && looked.of_site(&site)
                && span
                    .is_none_or(|(start, end)| page.at.is_some_and(|at| (start..end).contains(&at)))
        };
        let closed = self.store.state.canvas.closed.iter().filter(found);
        let mut closed: Vec<_> = closed.cloned().map(Line::Closed).collect();
        let more = closed.len().saturating_sub(CLOSED);
        if more > 1 && !self.everyday.library.all_closed {
            closed.truncate(CLOSED);
            closed.push(Line::MoreClosed(more));
        }
        if !closed.is_empty() {
            closed.insert(0, Line::ClosedHead);
        }
        kept.above = closed;
        kept.below = if self.everyday.library.failed {
            Some(Line::NotRead)
        } else {
            (!looked.is_empty() && !page.more && !page.visits.is_empty()).then_some(Line::Elsewhere)
        };
    }

    fn read_more(&mut self, cx: &mut Context<Self>) {
        let more = self
            .everyday
            .view
            .as_ref()
            .is_some_and(|v| v.history.value.more);
        if !more || self.everyday.library.failed || self.everyday.more {
            return;
        }
        self.everyday.more = true;
        self.browse_then(
            Wish::History(HistoryAsk::More),
            |s, done, _| {
                s.everyday.more = false;
                s.everyday.library.failed = done.is_err();
            },
            cx,
        );
    }

    fn history_line(
        &mut self,
        n: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let (line, visit) = {
            let lines = self.everyday.lines.borrow();
            (lines.get(n).cloned(), lines.visit(n).cloned())
        };
        let here = self.everyday.at == Some(n);
        let keys = here && window.last_input_was_keyboard();
        let head = |name: SharedString| {
            let head = GroupHead::new(("day", n), name, 0);
            div().child(head).into_any_element()
        };
        let (minute, times) = match line {
            Some(Line::ClosedHead) => return head("Recently closed".into()),
            Some(Line::Day(date)) => return head(say_past(date, date, self.today()).into()),
            Some(Line::Closed(page)) => return self.closed_line(n, page, window, cx),
            Some(Line::MoreClosed(more)) => {
                return PlaceRow::new("more-closed", format!("Show {more} more"))
                    .lead(div().size(size::icon_m()))
                    .quiet()
                    .cursor(here, keys)
                    .on_press(act(cx, move |s, w, cx| s.open_visit(n, false, w, cx)))
                    .into_any_element()
            }
            Some(Line::Again(words)) => {
                return PlaceRow::new(("again", n), words)
                    .lead(div().size(size::icon_m()))
                    .quiet()
                    .into_any_element()
            }
            Some(Line::NotRead) => {
                return self.not_read(
                    "Couldn’t read the earlier pages",
                    |s, cx| s.read_more(cx),
                    cx,
                )
            }
            Some(Line::Elsewhere) => return self.elsewhere(cx),
            Some(Line::Visit { minute, times, .. }) => (minute, times),
            None => return div().into_any_element(),
        };
        let Some(visit) = visit else {
            return div().into_any_element();
        };
        let time = clock(minute);
        let site = crate::media::site(&visit.url);
        let name = page_name(&visit.title, &visit.url);
        let id = visit.id;
        let subject = Subject::Visit(id);
        let about = self.menu_subject(cx) == Some(subject);
        let mut row = PlaceRow::new(("visit", id as usize), name.clone())
            .spoken(format!(
                "{name}, {}, {time}",
                site.as_deref().unwrap_or_default()
            ))
            .lead(
                self.site_lead(&visit.url, &name)
                    .draw(look.ink.secondary, &look),
            )
            .end(time, Tone::Plain)
            .cursor(here || about, keys)
            .on_press(act(cx, move |this, window, cx| {
                this.open_visit(n, false, window, cx)
            }));
        if times > 1 {
            row = row.before_end(
                Button::new(("times", id as usize), format!("{times} times"))
                    .kind(ButtonKind::Bare)
                    .size(ButtonSize::Small)
                    .on_press(act(cx, move |this, _, cx| this.unfold_times(id, cx))),
            );
        }
        if let Some(site) = site.filter(|site| *site != name) {
            row = row.detail(site);
        }
        row = row.action(
            Button::icon(("new-visit", n), Sign::Open, "Open as new page")
                .size(ButtonSize::Small)
                .on_press(act(cx, move |s, w, cx| s.open_visit(n, true, w, cx))),
        );
        let row = row
            .action(more_button(("visit-more", id as usize), subject, cx))
            .action(
                Button::icon(("remove-visit", id as usize), Sign::Close, "Remove")
                    .size(ButtonSize::Small)
                    .on_press(act(cx, move |this, _, cx| this.remove_visit(n, cx))),
            );
        with_menu(row, subject, cx)
    }

    fn closed_line(
        &self,
        n: usize,
        page: ClosedPage,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let here = self.everyday.at == Some(n);
        let name = page_name(&page.title, &page.url);
        let today = self.today();
        let when = page.at.and_then(crate::pages::workflows::Clock::local_at);
        let when = when.map(|(date, minute)| match date == today {
            true => clock(minute),
            false => say_past(date, date, today).into(),
        });
        let site = crate::media::site(&page.url).filter(|site| *site != name);
        let mut row = PlaceRow::new(("closed", n), name.clone())
            .lead(
                self.site_lead(&page.url, &name)
                    .draw(look.ink.secondary, &look),
            )
            .cursor(here, here && window.last_input_was_keyboard())
            .on_press(act(cx, move |s, w, cx| s.open_visit(n, false, w, cx)));
        if let Some(when) = when {
            row = row.end(when, Tone::Plain);
        }
        if let Some(site) = site {
            row = row.detail(site);
        }
        row.into_any_element()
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
        let mut last = vec![self
            .item("visit-remove", "Remove", cx, move |s, _, cx| {
                s.remove_visit(row, cx)
            })
            .sign(Sign::Delete)];
        if let Some(site) = crate::media::site(&visit.url) {
            let only = SharedString::from(site.clone());
            menu.push(
                self.item("visit-site", format!("Only {site}"), cx, move |s, _, cx| {
                    s.only_site(Some(only.clone()), cx)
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
            let ask = BookmarkAsk::Add {
                parent: None,
                title: title.clone(),
                url: url.clone(),
            };
            s.browse_then(
                Wish::Bookmarks(ask),
                |s, done, cx| match done {
                    Ok(()) => s.say(Sign::Bookmark, "In your bookmarks", None, cx),
                    Err(words) => s.notice(words, cx),
                },
                cx,
            );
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

fn newest(visits: &Visits) -> Option<(i64, i64)> {
    visits.iter().next().map(|v| (v.visited_at, v.id))
}

/// The button of a row that opens what a right press opens too.
pub(super) fn more_button(
    id: impl Into<gpui::ElementId>,
    subject: Subject,
    cx: &Context<Shell>,
) -> Button {
    Button::icon(id, Sign::More, "More")
        .size(ButtonSize::Small)
        .on_press(act(cx, move |s, w, cx| {
            s.open_menu(subject, w.mouse_position(), w, cx)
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
            (0..lines.len())
                .find(|n| matches!(lines.get(*n), Some(Line::Visit { times, .. }) if *times > 1))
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
