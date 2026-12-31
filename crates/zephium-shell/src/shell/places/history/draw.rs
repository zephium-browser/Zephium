//! How the history stands in the card and in the middle.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, AnyElement, Context, InteractiveElement as _, IntoElement, ParentElement, Pixels,
    SharedString, StatefulInteractiveElement as _, Styled, Window,
};
use zephium_core::product::ClosedPage;
use zephium_core::tasks::Date;
use zephium_ui::parts::beside::{self, Day, Days, Row, Said};
use zephium_ui::parts::place::Empty;
use zephium_ui::parts::{Button, Fold, Lead, Tone, Typed as _};
use zephium_ui::sign::{Glyph, Sign};
use zephium_ui::tokens::{size, space, text, ActiveLook as _};

use super::super::listed::{Drawn, Looked, Of};
use super::super::words::{say_past, say_whole_day, span, weekday_letter};
use super::super::{act, Panel};
use super::{clock, lines::Line, more_button, page_name, with_menu, Find, HistoryAsk, Wish};
use crate::shell::menu::Subject;
use crate::shell::Shell;

/// "14:20" today, else the day as short as it can be said.
pub(in crate::shell::places) fn say_when(date: Date, minute: u16, today: Date) -> SharedString {
    use super::super::words::say_date;
    if date == today {
        clock(minute)
    } else if today.add_days(-1) == Some(date) {
        "Yesterday".into()
    } else if date.year() == today.year() {
        say_date(date).into()
    } else {
        format!("{} {}", say_date(date), date.year()).into()
    }
}

impl Shell {
    pub(in crate::shell::places) fn render_history(
        &mut self,
        width: Pixels,
        side: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if self.store.link.private {
            return self.no_history_here(width, side, cx);
        }
        let words = self.words_of(Of::History, cx);
        let looked = self.looked_for(Of::History, &words);
        let find = Find {
            words: looked.words.clone(),
            site: looked.site.as_ref().map(|s| s.to_string()),
            span: looked.span(),
        };
        if self.listed_mut(Of::History).asks(&format!("{find:?}")) {
            self.find_visits(find.clone(), cx);
        }
        self.count_week(cx);
        let page = self.everyday.view.as_ref().map(|v| v.history.value.clone());
        let page = page.unwrap_or_default();
        self.lay_history(&page, &looked);
        let read = page.loaded && page.find == find;
        let failed = self.listed(Of::History).failed;
        let nothing = self.everyday.lines.borrow().is_bare();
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
            let how = "Every page you open is here from then on, to find again by a word, a day \
                 or its site.";
            Some(Empty::new("No pages yet", how).offers(vec![self.bring_offer(cx)]))
        } else {
            let how = if looked.days.is_some() {
                "Try another day, or fewer words."
            } else {
                "Try fewer letters, or another word from the page."
            };
            let none = Empty::new("No page like that", how);
            Some(
                none.action(
                    div()
                        .ml(-space::s8())
                        .child(self.elsewhere(Of::History, cx)),
                ),
            )
        };
        let alone = none.is_some() && looked.is_empty() && !failed;
        let menu = self.history_menu(looked.site.clone(), cx);
        let top = self.list_top(Of::History, side, Some(menu), cx);
        let mut above = vec![top.into_any_element()];
        if !alone {
            let mut chips = self.narrowed_by(Of::History, &words, &looked, cx);
            let found = page.visits.iter().take(40).map(|v| v.url.as_str());
            chips.extend(self.site_offer(Of::History, &looked, found, cx));
            let (find, _) = self.find_line(Of::History, Vec::new(), window, cx);
            above.push(div().pt(space::s4()).child(find).into_any_element());
            // The month has the days of the week in it.
            let week = self.listed(Of::History).month.is_none();
            let strip = vec![self.week_back(&looked, side, cx)];
            let height = Days::height() + space::s8();
            above.push(Fold::new("history-week-fold", week, height, strip).into_any_element());
            above.push(self.pick_past(Of::History, cx));
            above.extend(Self::chips(chips));
        }
        let sure = (self.places.open != Some(Panel::Settings))
            .then(|| self.render_sure(width, cx))
            .flatten();
        let marks = looked.words.clone();
        let list = self.draw_list(
            Drawn {
                of: Of::History,
                side,
                width,
                broad: false,
                above,
                none,
            },
            move |this, n, window, cx| {
                let count = this.everyday.lines.borrow().len();
                if n + 60 > count {
                    this.read_more(cx);
                }
                this.history_line(n, &marks, side, window, cx)
            },
            cx,
        );
        let list = div()
            .id("history-hover")
            .size_full()
            .on_hover(cx.listener(|s, over: &bool, _, cx| {
                s.everyday.lines.get_mut().hold(*over);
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

    /// A private window remembers no page, which is as it should be.
    fn no_history_here(&mut self, width: Pixels, side: bool, cx: &mut Context<Self>) -> AnyElement {
        let above = vec![self
            .list_top(Of::History, side, None, cx)
            .into_any_element()];
        let none = Some(Empty::new(
            "No history here",
            "Private pages don’t keep history.",
        ));
        let drawn = Drawn {
            of: Of::History,
            side,
            width,
            broad: false,
            above,
            none,
        };
        self.draw_list(drawn, |_, _, _, _| div().into_any_element(), cx)
    }

    fn history_menu(
        &self,
        site: Option<SharedString>,
        cx: &Context<Self>,
    ) -> zephium_ui::parts::Menu {
        let day = self
            .item("another-day", "Go to a day", cx, |s, _, cx| {
                s.turn_month(Of::History, cx)
            })
            .sign(Sign::Calendar);
        let mut first = vec![day];
        if let Some(site) = site {
            let name = format!("Forget {site}");
            let run = move |s: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
                s.forget_site(site.to_string(), cx)
            };
            first.push(self.item("forget-site", name, cx, run).sign(Sign::Shield));
        }
        let clear = self
            .item("clear-some", "Clear", cx, |_, _, _| {})
            .sign(Sign::Delete)
            .opens(self.clear_choices(cx));
        zephium_ui::parts::Menu::new("history-menu", size::menu_wide())
            .group(first)
            .group(vec![clear])
    }

    // A week of it -------------------------------------------------------------

    /// The last of the seven days that are shown: today, until an earlier day
    /// is picked, which then stands among them.
    fn week_end(&self) -> Date {
        let today = self.today();
        let picked = self.listed(Of::History).days;
        let Some((_, last)) = picked.filter(|(first, last)| first == last) else {
            return today;
        };
        if today.add_days(-6).is_some_and(|from| last >= from) {
            return today;
        }
        last.add_days(3).map_or(today, |end| end.min(today))
    }

    fn week_days(&self) -> Vec<Date> {
        let end = self.week_end();
        (-6..=0).filter_map(|n| end.add_days(n)).collect()
    }

    pub(in crate::shell::places) fn week_shows(&self, day: Date) -> bool {
        self.week_days().contains(&day)
    }

    /// Asks how full the days of the strip were, once for each week.
    fn count_week(&mut self, cx: &mut Context<Self>) {
        let days = self.week_days();
        let ends = |day: &Date| span(*day, *day);
        let mut moments: Vec<_> = days.iter().filter_map(|d| Some(ends(d)?.0)).collect();
        moments.extend(days.last().and_then(ends).map(|(_, end)| end));
        let known = self.everyday.view.as_ref();
        let known = known.is_some_and(|v| v.history.value.days.0 == moments);
        if known || self.everyday.lines.borrow().counted == moments {
            return;
        }
        self.everyday.lines.get_mut().counted.clone_from(&moments);
        self.browse(Wish::History(HistoryAsk::Days(moments)), cx);
    }

    fn week_back(&self, looked: &Looked, side: bool, cx: &Context<Self>) -> AnyElement {
        let today = self.today();
        let days = self.week_days();
        let counts = self.everyday.view.as_ref();
        let counts = counts.map(|v| v.history.value.days.1.clone());
        let counts = counts.filter(|c| c.len() == days.len()).unwrap_or_default();
        let picked = looked.days.filter(|(first, last)| first == last);
        let days = days.into_iter().enumerate().map(|(i, date)| {
            let count = counts.get(i).copied().unwrap_or(0);
            let said = match count {
                0 => "nothing".to_owned(),
                1 => "1 page".into(),
                n => format!("{n} pages"),
            };
            Day {
                key: date.epoch_days(),
                letter: weekday_letter(date.weekday()).into(),
                number: date.day(),
                spoken: format!("{}, {said}", say_whole_day(date)).into(),
                full: match count {
                    0 => 0,
                    1..12 => 1,
                    12..60 => 2,
                    _ => 3,
                },
                today: date == today,
            }
        });
        let owner = cx.weak_entity();
        let strip = Days::new(
            "history-week",
            days.collect(),
            picked.map(|(day, _)| day.epoch_days()),
            move |key, _, cx| {
                let _ = owner.update(cx, |s, cx| s.pick_day(Of::History, key, cx));
            },
        );
        div()
            .pt(space::s8())
            .when(!side, |el| el.max_w(size::card_most()))
            .child(strip)
            .into_any_element()
    }

    // Reading ------------------------------------------------------------------

    fn find_visits(&mut self, find: Find, cx: &mut Context<Self>) {
        self.browse_then(
            Wish::History(HistoryAsk::Find(find)),
            |s, done, _| s.listed_mut(Of::History).failed = done.is_err(),
            cx,
        );
    }

    fn read_again(&self, cx: &Context<Self>) -> Button {
        Button::new("read-again", "Try again").on_press(act(cx, |s, _, cx| {
            let list = s.listed_mut(Of::History);
            (list.asked, list.failed) = (None, false);
            cx.notify();
        }))
    }

    fn lay_history(&mut self, page: &zephium_host::history::HistoryPage, looked: &Looked) {
        let today = self.today();
        let span = looked.span();
        let found = |page: &&ClosedPage| {
            let site = crate::media::site(&page.url).unwrap_or_default();
            looked.in_words(&[&page.title, &page.url])
                && looked.of_site(&site)
                && span
                    .is_none_or(|(start, end)| page.at.is_some_and(|at| (start..end).contains(&at)))
        };
        let closed = self.store.state.canvas.closed.iter().filter(found);
        let closed: Vec<_> = closed.cloned().collect();
        let below = if self.listed(Of::History).failed {
            Some(Line::NotRead)
        } else {
            let some = !looked.is_empty() && !page.more && !page.visits.is_empty();
            some.then_some(Line::Elsewhere)
        };
        let lines = self.everyday.lines.get_mut();
        lines.take(&page.visits, today, !page.find.words.trim().is_empty());
        lines.frame(closed, below);
        let keys = lines.keys();
        self.listed_mut(Of::History).lay(keys);
    }

    fn read_more(&mut self, cx: &mut Context<Self>) {
        let view = self.everyday.view.as_ref();
        let more = view.is_some_and(|v| v.history.value.more);
        let list = self.listed_mut(Of::History);
        if !more || list.failed || list.more {
            return;
        }
        list.more = true;
        self.browse_then(
            Wish::History(HistoryAsk::More),
            |s, done, _| {
                let list = s.listed_mut(Of::History);
                (list.more, list.failed) = (false, done.is_err());
            },
            cx,
        );
    }

    // Rows ----------------------------------------------------------------------

    fn history_line(
        &mut self,
        n: usize,
        marks: &str,
        side: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let line = self.everyday.lines.borrow().get(n).cloned();
        let Some(line) = line else {
            return div().into_any_element();
        };
        let here = self.listed(Of::History).at == Some(n);
        let keys = here && window.last_input_was_keyboard();
        let sign = |sign, ink| Glyph::new(sign).size(size::icon_s()).color(ink);
        let press = act(cx, move |s: &mut Self, w, cx| s.open_visit(n, false, w, cx));
        let today = self.today();
        let row = match line {
            Line::ClosedHead => {
                return beside::part("Recently closed", 0, None, &look).into_any_element()
            }
            Line::Day(date) => {
                return beside::part(say_past(date, date, today), 0, None, &look).into_any_element()
            }
            Line::Part { said, count } => {
                let name = if said {
                    "In what you read"
                } else {
                    "In names and addresses"
                };
                return beside::part(name, count, None, &look).into_any_element();
            }
            Line::NotRead => {
                return self.not_read(
                    Of::History,
                    "Couldn’t read the earlier pages",
                    |s, cx| s.read_more(cx),
                    cx,
                )
            }
            Line::Elsewhere => return self.elsewhere(Of::History, cx),
            Line::Again(words) => {
                return div()
                    .px(space::s8())
                    .pb(space::s6())
                    .pl(space::s8() * 2. + size::icon_m())
                    .step(text::small())
                    .figures()
                    .text_color(look.ink.tertiary)
                    .child(words)
                    .into_any_element()
            }
            Line::Closed(page) => {
                let name = page_name(&page.title, &page.url);
                let lead = self.lead_of(&page.url, &name, cx);
                Row::new(("closed", n), name)
                    .lead(lead)
                    .end("Reopen", Tone::Plain)
            }
            Line::MoreClosed(more) => Row::new("more-closed", format!("{more} more"))
                .lead(sign(Sign::More, look.ink.tertiary))
                .quiet(),
            Line::More {
                count, hangs, last, ..
            } => {
                let row = Row::new(("more", n), format!("{count} more"))
                    .lead(sign(Sign::More, look.ink.tertiary))
                    .quiet();
                if hangs {
                    row.hangs(last)
                } else {
                    row
                }
            }
            Line::Search { words, minute } => Row::new(("searched", n), words.clone())
                .spoken(format!("Searched for {words}, {}", clock(minute)))
                .lead(sign(Sign::Search, look.ink.secondary))
                .end(clock(minute), Tone::Plain),
            Line::KeptIn { name, last } => Row::new(("kept-in", n), format!("Kept in {name}"))
                .lead(sign(Sign::Bookmark, look.ink.tertiary))
                .hangs(last)
                .quiet(),
            Line::Visit {
                date,
                minute,
                hangs,
                ..
            } => return self.visit_row(n, (date, minute), hangs, marks, side, window, cx),
        };
        row.cursor(here, keys).on_press(press).into_any_element()
    }

    fn lead_of(&self, url: &str, name: &str, cx: &Context<Self>) -> AnyElement {
        let look = cx.look();
        let lead: Lead = self.site_lead(url, name);
        lead.draw(look.ink.secondary, &look).into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn visit_row(
        &self,
        n: usize,
        (date, minute): (Date, u16),
        hangs: Option<bool>,
        marks: &str,
        side: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(visit) = self.visit(n) else {
            return div().into_any_element();
        };
        let here = self.listed(Of::History).at == Some(n);
        let name = page_name(&visit.title, &visit.url);
        let site = crate::media::site(&visit.url).unwrap_or_default();
        let subject = Subject::Visit(visit.id);
        let about = self.menu_subject(cx) == Some(subject);
        let looks = !marks.is_empty();
        let when = if looks {
            say_when(date, minute, self.today())
        } else {
            clock(minute)
        };
        let id = visit.id as usize;
        let mut row = Row::new(("visit", id), name.clone())
            .spoken(format!("{name}, {site}, {when}"))
            .lead(self.lead_of(&visit.url, &name, cx))
            .does(more_button(("visit-more", id), subject, cx))
            .cursor(here || about, here && window.last_input_was_keyboard())
            .on_press(act(cx, move |s, w, cx| s.open_visit(n, false, w, cx)));
        // Under a search the search says when.
        if hangs.is_none() || !side {
            row = row.end(when, Tone::Plain);
        }
        if let Some(last) = hangs {
            row = row.hangs(last);
        }
        if looks {
            row = row.marks(zephium_core::words::marks(&name, marks));
            row = row.under(match &visit.found {
                Some(found) => Said::new(found.clone())
                    .marks(zephium_core::words::marks(found, marks))
                    .lines(if side { 3 } else { 1 }),
                None => Said::new(site),
            });
        }
        with_menu(row, subject, cx)
    }
}
