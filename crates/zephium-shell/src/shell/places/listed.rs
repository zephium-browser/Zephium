//! What history, bookmarks, downloads and passwords have in common: one line
//! to look in, a day and a site that narrow it, rows a key can go through,
//! and the same words looked for in the others. Each keeps its own, so one
//! can stand in the card while another is in the middle.

use std::hash::{Hash, Hasher};

use gpui::{
    div, px, AnyElement, Context, Entity, InteractiveElement as _, IntoElement, KeyDownEvent,
    ListAlignment, ListState, ParentElement, Pixels, SharedString, StatefulInteractiveElement as _,
    Styled, Window,
};
use gpui_component::input::InputState;
use zephium_core::tasks::Date;
use zephium_host::bookmarks::BookmarkAsk;
use zephium_host::contract::Ask;
use zephium_ui::parts::beside::{self, Find, Top};
use zephium_ui::parts::place::{self, column, content_width, Empty};
use zephium_ui::parts::{Body, Menu};
use zephium_ui::parts::{
    Button, ButtonKind, ButtonSize, Chip, Fold, Lead, Month, MonthDay, Opens, Segment, Segmented,
    Typed as _,
};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{size, space, text, ActiveLook as _};

use super::hands::At;
use super::planner::{planner_month, week_letters};
use super::words::{past, say_month, say_past, span};
use super::{act, week_start, Panel};
use crate::shell::typing::From;
use crate::shell::Shell;

/// Which of the lists it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::shell) enum Of {
    History,
    Bookmarks,
    Downloads,
    Passwords,
}

impl Of {
    pub(super) const ALL: [Self; 4] = [
        Self::History,
        Self::Bookmarks,
        Self::Downloads,
        Self::Passwords,
    ];

    pub(super) fn panel(self) -> Panel {
        match self {
            Self::History => Panel::History,
            Self::Bookmarks => Panel::Bookmarks,
            Self::Downloads => Panel::Downloads,
            Self::Passwords => Panel::Passwords,
        }
    }

    pub(super) fn shown_in(panel: Panel) -> Option<Self> {
        Self::ALL.into_iter().find(|of| of.panel() == panel)
    }

    fn placeholder(self) -> &'static str {
        match self {
            Self::History => "Find a page by its words",
            Self::Bookmarks => "Find a page you kept",
            Self::Downloads => "Find a file",
            Self::Passwords => "Find a site or a name",
        }
    }

    /// What Return on the line does.
    fn enter(self) -> fn(&mut Shell, bool, &mut Window, &mut Context<Shell>) {
        match self {
            Self::History => |s, new, w, cx| s.open_first(Self::History, new, w, cx),
            Self::Bookmarks => |s, new, w, cx| s.open_first(Self::Bookmarks, new, w, cx),
            Self::Downloads => |s, new, w, cx| s.open_first(Self::Downloads, new, w, cx),
            Self::Passwords => |s, new, w, cx| s.open_first(Self::Passwords, new, w, cx),
        }
    }
}

/// How one of the lists stands.
pub(super) struct Listed {
    /// What its owner was last asked for.
    pub asked: Option<String>,
    /// The next part of a long list is on its way.
    pub more: bool,
    /// An address is written on the line instead.
    pub address: bool,
    /// The row the keyboard is on.
    pub at: Option<usize>,
    pub site: Option<SharedString>,
    /// Picked in the month or in the week.
    pub days: Option<(Date, Date)>,
    pub month: Option<Date>,
    /// The words in which a day was found and is not to be.
    pub literal: Option<String>,
    /// The last read failed. It is asked again only by the person.
    pub failed: bool,
    pub list: ListState,
    /// What stands in each row, to know which of them are new.
    keys: Vec<u64>,
    /// As rows, also where there is room for pictures.
    pub plain: bool,
    /// Where several rows stand beside each other, the first of them, which
    /// draws them all. Empty while each has a line of its own.
    grid: Vec<usize>,
    /// How many pictures have room beside each other.
    pub across: usize,
}

impl Default for Listed {
    fn default() -> Self {
        Self {
            asked: None,
            more: false,
            address: false,
            at: None,
            site: None,
            days: None,
            month: None,
            literal: None,
            failed: false,
            list: ListState::new(0, ListAlignment::Top, size::card()),
            keys: Vec::new(),
            plain: false,
            grid: Vec::new(),
            across: 1,
        }
    }
}

pub(super) fn key(of: impl Hash) -> u64 {
    let mut hasher = std::hash::DefaultHasher::new();
    of.hash(&mut hasher);
    hasher.finish()
}

impl Listed {
    /// Takes the rows as they are now. What was there before stays where it
    /// is, also under the eye.
    pub fn lay(&mut self, keys: Vec<u64>) {
        if self.keys == keys {
            return;
        }
        let same = |a: &u64, b: &u64| a == b;
        let first = self.keys.iter().zip(&keys);
        let first = first.take_while(|(a, b)| same(a, b)).count();
        let (old, new) = (&self.keys[first..], &keys[first..]);
        let last = old.iter().rev().zip(new.iter().rev());
        let last = last.take_while(|(a, b)| same(a, b)).count();
        // At its beginning it stays there, whatever comes in front.
        let top = self.list.logical_scroll_top();
        let begins = top.item_ix == 0 && top.offset_in_item <= px(0.);
        self.list
            .splice(first..self.keys.len() - last, keys.len() - last - first);
        if begins {
            self.to_top();
        }
        if let Some(at) = self.at {
            let was = self.keys.get(at);
            self.at = was.and_then(|was| keys.iter().position(|key| key == was));
        }
        self.keys = keys;
    }

    /// Which rows stand beside each other.
    pub fn arrange(&mut self, grid: Vec<usize>) {
        if self.grid != grid {
            self.grid = grid;
            self.list.remeasure();
        }
    }

    pub fn grid(&self) -> &[usize] {
        &self.grid
    }

    /// The row that draws this one.
    pub fn drawn_by(&self, row: usize) -> usize {
        self.grid.get(row).copied().unwrap_or(row)
    }

    /// The rows that this one draws, itself first.
    pub fn beside(&self, row: usize) -> std::ops::Range<usize> {
        let rest = self.grid.iter().skip(row);
        row..row + rest.take_while(|first| **first == row).count().max(1)
    }

    pub fn to_top(&self) {
        self.list.scroll_to(gpui::ListOffset {
            item_ix: 0,
            offset_in_item: px(0.),
        });
    }
}

#[test]
fn a_row_the_keyboard_is_on_stays_the_same_when_others_come() {
    let mut list = Listed::default();
    list.lay(vec![1, 2, 3, 4]);
    list.at = Some(2);
    list.lay(vec![1, 7, 8, 2, 3, 4]);
    assert_eq!((list.at, list.list.item_count()), (Some(4), 6));
    list.lay(vec![1, 7, 8, 2, 4]);
    assert_eq!((list.at, list.list.item_count()), (None, 5));
}

/// What is looked for, as it was understood.
#[derive(Clone, Default)]
pub(super) struct Looked {
    pub words: String,
    pub days: Option<(Date, Date)>,
    pub site: Option<SharedString>,
}

impl Looked {
    pub fn is_empty(&self) -> bool {
        self.words.is_empty() && self.days.is_none() && self.site.is_none()
    }
    pub fn span(&self) -> Option<(i64, i64)> {
        self.days.and_then(|(first, last)| span(first, last))
    }
    pub fn of_site(&self, site: &str) -> bool {
        self.site
            .as_ref()
            .is_none_or(|of| zephium_core::time::site_covers(of, site))
    }
    /// Every one of the words is in one of these.
    pub fn in_words(&self, of: &[&str]) -> bool {
        let of: Vec<_> = of.iter().map(|text| text.to_lowercase()).collect();
        let words = self.words.to_lowercase();
        words
            .split_whitespace()
            .all(|word| of.iter().any(|text| text.contains(word)))
    }
}

/// How one of them is drawn: above the rows, the rows, or what is said in
/// their place.
pub(super) struct Drawn {
    pub of: Of,
    /// In the card, which is so wide.
    pub side: bool,
    pub width: Pixels,
    /// Tiles take all the room there is, rows only what can be read.
    pub broad: bool,
    pub above: Vec<AnyElement>,
    pub none: Option<Empty>,
}

impl Shell {
    pub(super) fn listed(&self, of: Of) -> &Listed {
        &self.everyday.lists[of as usize]
    }

    pub(super) fn listed_mut(&mut self, of: Of) -> &mut Listed {
        &mut self.everyday.lists[of as usize]
    }

    /// Whether it stands in the card and nowhere else.
    fn only_in_card(&self, of: Of) -> bool {
        self.places.open != Some(of.panel())
    }

    /// What is written on its line.
    pub(super) fn words_of(&self, of: Of, cx: &Context<Self>) -> String {
        if self.listed(of).address {
            return String::new();
        }
        let line = self.places.hands.at(At::List(of)).line.as_ref();
        let words = line.map(|(line, _)| line.read(cx).value().trim().to_owned());
        words.unwrap_or_default()
    }

    /// What the line and the choices under it say together.
    pub(super) fn looked_for(&self, of: Of, line: &str) -> Looked {
        let list = self.listed(of);
        let mut looked = Looked {
            words: line.to_owned(),
            days: list.days,
            site: list.site.clone(),
        };
        if matches!(of, Of::History | Of::Downloads)
            && looked.days.is_none()
            && list.literal.as_deref() != Some(line)
            && let Some((rest, first, last)) = past(line, self.today(), week_start())
        {
            looked.words = rest;
            looked.days = Some((first, last));
        }
        looked
    }

    /// Out of what narrows or covers the list, one thing at a time. Whether
    /// there was something.
    pub(super) fn list_escape(
        &mut self,
        of: Of,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.listed(of).address {
            self.dismiss_address(of, window, cx);
            return true;
        }
        if of == Of::History && std::mem::take(&mut self.everyday.sure)
            || of == Of::Bookmarks && self.fold_kept(cx)
            || of == Of::Passwords && self.fold_password(cx)
        {
            self.focus_at(At::List(of), window, cx);
            return true;
        }
        if self.narrows_no_more(of, cx) {
            return true;
        }
        if !self.words_of(of, cx).is_empty() {
            self.clear_line(At::List(of), window, cx);
            return true;
        }
        of == Of::Bookmarks && self.leave_collection(window, cx)
    }

    /// Out of a choice that narrows the list.
    fn narrows_no_more(&mut self, of: Of, cx: &mut Context<Self>) -> bool {
        let empty = self.words_of(of, cx).is_empty();
        let list = self.listed_mut(of);
        let some = list.month.take().is_some()
            || empty && (list.days.take().is_some() | list.site.take().is_some());
        if some {
            cx.notify();
        }
        some
    }

    pub(super) fn only_site(&mut self, of: Of, site: Option<SharedString>, cx: &mut Context<Self>) {
        let list = self.listed_mut(of);
        list.site = site;
        list.at = None;
        cx.notify();
    }

    /// Looks for the same in another of the three.
    fn look_in(&mut self, from: Of, to: Of, w: &mut Window, cx: &mut Context<Self>) {
        let words = self.words_of(from, cx);
        let side = self.only_in_card(from);
        let list = self.listed_mut(from);
        let (site, days) = (list.site.take(), list.days.take());
        self.clear_line(At::List(from), w, cx);
        let list = self.listed_mut(to);
        (list.site, list.days) = (site, days);
        self.line(At::List(to), to.placeholder(), to.enter(), w, cx);
        self.write_at(At::List(to), &words, w, cx);
        if side {
            self.bring(to.panel(), cx);
        } else {
            self.show_panel(Some(to.panel()), cx);
        }
    }

    /// The end of what was found: the same words, elsewhere.
    pub(super) fn elsewhere(&self, of: Of, cx: &Context<Self>) -> AnyElement {
        let others = [Of::History, Of::Bookmarks, Of::Downloads];
        let others = others.into_iter().filter(|to| *to != of);
        div()
            .flex()
            .items_center()
            .h(place::row())
            .pl(space::s8())
            .gap(space::s2())
            .step(text::small())
            .text_color(cx.look().ink.tertiary)
            .child(div().pr(space::s2()).child("Look in"))
            .children(others.map(|to| {
                Button::new(
                    ("look-in", to as usize),
                    super::everyday::called(to.panel()),
                )
                .kind(ButtonKind::Bare)
                .size(ButtonSize::Small)
                .on_press(act(cx, move |s, w, cx| s.look_in(of, to, w, cx)))
            }))
            .into_any_element()
    }

    /// Said where the rest would be, until it is asked for again.
    pub(super) fn not_read(
        &self,
        of: Of,
        words: &'static str,
        again: impl Fn(&mut Self, &mut Context<Self>) + 'static,
        cx: &Context<Self>,
    ) -> AnyElement {
        div()
            .flex()
            .items_center()
            .justify_between()
            .h(place::row())
            .pl(space::s8())
            .step(text::body())
            .text_color(cx.look().ink.secondary)
            .child(div().min_w_0().one_line().child(words))
            .child(
                Button::new("read-again", "Try again")
                    .size(ButtonSize::Small)
                    .on_press(act(cx, move |s, _, cx| {
                        s.listed_mut(of).failed = false;
                        again(s, cx);
                        cx.notify();
                    })),
            )
            .into_any_element()
    }

    /// The day and the site that are looked for, each with a way out of it.
    pub(super) fn narrowed_by(
        &self,
        of: Of,
        line: &str,
        looked: &Looked,
        cx: &Context<Self>,
    ) -> Vec<AnyElement> {
        let mut chips = Vec::new();
        // The week shows its own day.
        let shown = |day: Date| of == Of::History && self.week_shows(day);
        if let Some((first, last)) = looked.days.filter(|(a, b)| a != b || !shown(*a)) {
            let line = line.to_owned();
            chips.push(
                Chip::new("past-day", say_past(first, last, self.today()))
                    .sign(Sign::Calendar)
                    .on(true)
                    .removable()
                    .on_press(act(cx, move |s, _, cx| {
                        let list = s.listed_mut(of);
                        // A day that was written becomes a word again.
                        if list.days.take().is_none() {
                            list.literal = Some(line.clone());
                        }
                        list.at = None;
                        cx.notify();
                    }))
                    .into_any_element(),
            );
        }
        // A day in the words may have been meant as a word.
        let written = self.listed(of).days.is_none();
        if looked
            .days
            .is_some_and(|(a, b)| written && a == b && shown(a))
        {
            let line = line.to_owned();
            let name = format!("Look for “{line}” on the pages");
            let word = Chip::new("day-as-word", name).sign(Sign::Search).flat();
            chips.push(
                word.on_press(act(cx, move |s, _, cx| {
                    s.listed_mut(of).literal = Some(line.clone());
                    cx.notify();
                }))
                .into_any_element(),
            );
        }
        if let Some(site) = &looked.site {
            chips.push(
                self.site_chip("only-site", site, site.clone(), cx)
                    .on(true)
                    .removable()
                    .on_press(act(cx, move |s, _, cx| s.only_site(of, None, cx)))
                    .into_any_element(),
            );
        }
        chips
    }

    pub(super) fn site_chip(
        &self,
        id: impl Into<gpui::ElementId>,
        site: &SharedString,
        name: impl Into<SharedString>,
        cx: &Context<Self>,
    ) -> Chip {
        let look = cx.look();
        let lead = self.site_lead(&format!("https://{site}/"), site);
        let chip = Chip::new(id, name);
        match lead {
            Lead::Picture(_) => chip.picture(lead.draw(look.ink.secondary, &look)),
            _ => chip,
        }
    }

    /// A site whose name was begun, to have only what is of it.
    pub(super) fn site_offer<'a>(
        &self,
        of: Of,
        looked: &Looked,
        found: impl Iterator<Item = &'a str>,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let word = looked.words.to_lowercase();
        if looked.site.is_some() || word.len() < 2 || word.contains(' ') {
            return None;
        }
        let begins = |site: &String| {
            site.split('.')
                .any(|part| part.len() > 2 && part.starts_with(&word))
                || site.starts_with(&word)
        };
        let site = found.filter_map(crate::media::site).find(begins)?;
        let site = SharedString::from(site);
        let name = format!("Only {site}");
        let chip = self.site_chip("offer-site", &site, name, cx).flat();
        Some(
            chip.on_press(act(cx, move |s, w, cx| {
                s.clear_line(At::List(of), w, cx);
                s.only_site(of, Some(site.clone()), cx);
            }))
            .into_any_element(),
        )
    }

    /// The month to pick a day that was in, folded out of the way.
    pub(super) fn pick_past(&self, of: Of, cx: &Context<Self>) -> AnyElement {
        let list = self.listed(of);
        let today = self.today();
        let shown = list.month.unwrap_or(today);
        let first = shown.add_days(1 - i32::from(shown.day())).unwrap_or(shown);
        let chosen = list.days;
        let day = |day: Date| MonthDay {
            key: day.epoch_days(),
            number: day.day(),
            inside: day.month() == shown.month() && day <= today,
            past: false,
            today: day == today,
            chosen: chosen.is_some_and(|(first, last)| (first..=last).contains(&day)),
            taken: false,
        };
        let (turn, pick) = (cx.weak_entity(), cx.weak_entity());
        let month = Month::new(
            "past-days",
            say_month(first),
            week_letters(),
            planner_month(shown).into_iter().map(day).collect(),
            move |by, _, cx| {
                let _ = turn.update(cx, |s, cx| {
                    let to = first.add_months(by, 1).filter(|to| *to <= today);
                    s.listed_mut(of).month = to.or(Some(first));
                    cx.notify();
                });
            },
            move |key, _, cx| {
                let _ = pick.update(cx, |s, cx| s.pick_day(of, key, cx));
            },
        );
        let month = month.wide().into_any_element();
        let month = div().max_w(size::card_most()).child(month);
        let month = month.into_any_element();
        let open = list.month.is_some();
        let id = ("past-month", of as usize);
        Fold::new(id, open, Month::height(), vec![month]).into_any_element()
    }

    /// Only what was on one day, or again everything.
    pub(super) fn pick_day(&mut self, of: Of, key: i32, cx: &mut Context<Self>) {
        let today = self.today();
        let day = today.add_days(key - today.epoch_days());
        let Some(day) = day.filter(|day| *day <= today) else {
            return;
        };
        let list = self.listed_mut(of);
        let again = list.days == Some((day, day));
        list.days = (!again).then_some((day, day));
        list.month = None;
        list.at = None;
        cx.notify();
    }

    pub(super) fn turn_month(&mut self, of: Of, cx: &mut Context<Self>) {
        let today = self.today();
        let list = self.listed_mut(of);
        list.month = match list.month {
            Some(_) => None,
            None => Some(list.days.map_or(today, |(first, _)| first)),
        };
        cx.notify();
    }

    /// The first line of one of them, the same for every tool: its name, what
    /// can be done with all of it, and the way to the whole.
    pub(super) fn list_top(
        &self,
        of: Of,
        side: bool,
        menu: Option<Menu>,
        cx: &Context<Self>,
    ) -> Top {
        let inset = match side {
            true => self.side_inset(),
            // Its name begins where those of the pictures do.
            false if of != Of::Passwords && !self.listed(of).plain => -space::s4(),
            false => px(0.),
        };
        let name = self.tr(super::everyday::called(of.panel()));
        let mut top = Top::new(name, inset).large(!side);
        let private = self.store.link.private;
        if !side && (of == Of::Downloads || of == Of::History && !private) {
            top = top.end(self.views(of, cx));
        }
        self.top_end(top, of.panel(), side, menu, cx)
    }

    pub(super) fn top_end(
        &self,
        mut top: Top,
        panel: Panel,
        side: bool,
        menu: Option<Menu>,
        cx: &Context<Self>,
    ) -> Top {
        if let Some(menu) = menu {
            let id = ("beside-more", panel as usize);
            top = top.end(
                Opens::new(
                    id,
                    move |open, press| {
                        Button::icon("beside-more-button", Sign::More, "More")
                            .kind(ButtonKind::Bare)
                            .on(open)
                            .on_press(move |window, cx| press(window, cx))
                    },
                    Body::Menu(menu),
                )
                .anchor(gpui::Anchor::TopRight),
            );
        }
        if side && self.places.open == Some(panel) {
            return top;
        }
        top.end(
            place::split_button("beside-whole", side).on_press(act(
                cx,
                move |s, _, cx| match panel {
                    Panel::Passwords => s.show_settings(super::settings::Group::Passwords, cx),
                    _ => s.split_panel(panel, cx),
                },
            )),
        )
    }

    /// The line it is searched on.
    pub(super) fn find_line(
        &mut self,
        of: Of,
        end: Vec<AnyElement>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (AnyElement, String) {
        if self.listed(of).address {
            return (self.address_line(of, window, cx), String::new());
        }
        let line = self.line(At::List(of), of.placeholder(), of.enter(), window, cx);
        let words = line.read(cx).value().trim().to_owned();
        let empty = line.read(cx).value().is_empty();
        let mut find = Find::new(&line, of.placeholder());
        for end in end {
            find = find.end(end);
        }
        if !empty {
            find = find.end(
                Button::icon("find-clear", Sign::Close, "Clear")
                    .kind(ButtonKind::Bare)
                    .size(ButtonSize::Small)
                    .on_press(act(cx, move |s, w, cx| {
                        s.clear_line(At::List(of), w, cx);
                        s.focus_line(At::List(of), w, cx);
                    })),
            );
        }
        let el = div()
            .capture_key_down(cx.listener(move |this, e: &KeyDownEvent, window, cx| {
                if e.keystroke.key == "down" && !e.keystroke.modifiers.modified() {
                    this.focus_at(At::List(of), window, cx);
                    this.step(of, 1, cx);
                    cx.stop_propagation();
                }
                // What narrows the list stands before the words.
                if e.keystroke.key == "backspace" && empty && this.narrows_no_more(of, cx) {
                    cx.stop_propagation();
                }
            }))
            .child(find)
            .into_any_element();
        (el, words)
    }

    fn address_line(&mut self, of: Of, w: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let download = of == Of::Downloads;
        let save = match of {
            Of::Downloads => |s: &mut Self, _, w: &mut Window, cx: &mut Context<Self>| {
                s.save_address(Of::Downloads, w, cx)
            },
            _ => |s: &mut Self, _, w: &mut Window, cx: &mut Context<Self>| {
                s.save_address(Of::Bookmarks, w, cx)
            },
        };
        let line = self.line(At::List(of), "Address", save, w, cx);
        let help = if download {
            "Paste a fresh download link"
        } else {
            "Address of the page"
        };
        let name = if download { "Try again" } else { "Keep" };
        Find::new(&line, help)
            .sign(Sign::Link)
            .end(
                Button::new("save-address", name)
                    .kind(ButtonKind::Soft)
                    .size(ButtonSize::Small)
                    .on_press(act(cx, move |s, w, cx| s.save_address(of, w, cx))),
            )
            .end(
                Button::icon("close-address", Sign::Close, "Cancel")
                    .kind(ButtonKind::Bare)
                    .size(ButtonSize::Small)
                    .on_press(act(cx, move |s, w, cx| s.dismiss_address(of, w, cx))),
            )
            .into_any_element()
    }

    pub(in crate::shell) fn prompt_address(
        &mut self,
        of: Of,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let list = self.listed_mut(of);
        (list.address, list.at) = (true, None);
        self.places.hands.at_mut(At::List(of)).line = None;
        self.address_line(of, w, cx);
        self.focus_line(At::List(of), w, cx);
        cx.notify()
    }

    fn dismiss_address(&mut self, of: Of, w: &mut Window, cx: &mut Context<Self>) {
        self.listed_mut(of).address = false;
        self.places.hands.at_mut(At::List(of)).line = None;
        self.focus_at(At::List(of), w, cx);
        cx.notify()
    }

    fn save_address(&mut self, of: Of, w: &mut Window, cx: &mut Context<Self>) {
        let line = self.places.hands.at(At::List(of)).line.as_ref();
        let written = line.map(|(input, _)| input.read(cx).value().trim().to_owned());
        let address = written.and_then(|w| zephium_core::navigation::web_address(&w));
        let Some(address) = address.filter(|_| self.listed(of).address) else {
            return self.notice("Enter a web address", cx);
        };
        let title = address.host_str().unwrap_or_default().to_owned();
        let url = address.to_string();
        self.dismiss_address(of, w, cx);
        if of == Of::Downloads {
            return self.open_from_place(url, title, w, cx);
        }
        let parent = self.everyday.view.as_ref();
        let parent = parent.and_then(|v| v.bookmarks.value.parent);
        self.browse(Ask::Bookmarks(BookmarkAsk::Add { parent, title, url }), cx);
    }

    // The rows and the keyboard ------------------------------------------------

    fn rows_to_choose(&self, of: Of) -> Vec<usize> {
        match of {
            Of::History => self.history_rows(),
            Of::Bookmarks => self.bookmark_rows(),
            Of::Downloads => self.download_rows(),
            Of::Passwords => self.password_rows_shown(),
        }
    }

    /// Moves the list's cursor over its rows. Heads are stepped over.
    pub(super) fn step(&mut self, of: Of, by: isize, cx: &mut Context<Self>) {
        let rows = self.rows_to_choose(of);
        let Some(last) = rows.len().checked_sub(1) else {
            return;
        };
        let list = self.listed_mut(of);
        let now = list.at.and_then(|at| rows.iter().position(|r| *r == at));
        let next = match now {
            Some(now) => now.saturating_add_signed(by).min(last),
            None => 0,
        };
        list.at = Some(rows[next]);
        // The head above the first rows comes into sight with them.
        let line = match (next, of) {
            (0, _) => 0,
            (_, Of::Bookmarks) => self.bookmark_line(rows[next]),
            _ => self.listed(of).drawn_by(rows[next]),
        };
        self.listed(of).list.scroll_to_reveal_item(line);
        cx.notify();
    }

    /// To the one above or below, where several stand beside each other. False
    /// where there is nothing above.
    fn step_over(&mut self, of: Of, down: bool, cx: &mut Context<Self>) -> bool {
        let rows = match of {
            Of::History => self.history_across(),
            _ => self.downloads_across(),
        };
        let at = self.listed(of).at;
        let now = at.and_then(|at| {
            let rows = rows.iter().enumerate();
            let mut found =
                rows.filter_map(|(n, row)| Some((n, row.iter().position(|r| *r == at)?)));
            found.next()
        });
        let next = match now {
            None => Some((0, 0)),
            Some((row, column)) if down => Some((row + 1, column)),
            Some((row, column)) => row.checked_sub(1).map(|row| (row, column)),
        };
        let Some((row, column)) = next else {
            return false;
        };
        if let Some(row) = rows.get(row)
            && let Some(to) = row.get(column).or(row.last())
        {
            self.listed_mut(of).at = Some(*to);
            let line = self.listed(of).drawn_by(*to);
            self.listed(of).list.scroll_to_reveal_item(line);
            cx.notify();
        }
        true
    }

    /// No key acts on a row that cannot be seen. It is brought back into
    /// sight instead, and the next press acts on it.
    fn brings_back(&mut self, of: Of, cx: &mut Context<Self>) -> bool {
        let Some(at) = self.listed(of).at else {
            return false;
        };
        let line = match of {
            Of::Bookmarks => self.bookmark_line(at),
            _ => self.listed(of).drawn_by(at),
        };
        let list = &self.listed(of).list;
        let view = list.viewport_bounds();
        let seen = list.bounds_for_item(line);
        if seen.is_some_and(|row| view.contains(&row.center())) {
            return false;
        }
        list.scroll_to_reveal_item(line);
        cx.notify();
        true
    }

    /// Return on the search line opens the first thing found.
    fn open_first(&mut self, of: Of, new: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.listed(of).at.is_none() {
            self.listed_mut(of).at = self.rows_to_choose(of).first().copied();
        } else if self.brings_back(of, cx) {
            return;
        }
        self.open_chosen(of, new, window, cx);
    }

    fn open_chosen(&mut self, of: Of, new: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(at) = self.listed(of).at else { return };
        match of {
            Of::History => self.open_visit(at, new, window, cx),
            Of::Bookmarks => self.open_bookmark(at, new, window, cx),
            Of::Downloads => self.open_download(at, cx),
            Of::Passwords => self.unfold_password(at, cx),
        }
    }

    /// The start screen's trial or a list, whichever stands, takes what is
    /// typed while no line of its own has the keyboard.
    pub(in crate::shell) fn places_take_typing(&self) -> Vec<(gpui::FocusHandle, From)> {
        if self.starting() {
            let focus = self.places.hands.at(At::Middle).focus.clone();
            let focus = focus.filter(|_| self.at_the_field());
            return focus.map(|f| (f, From::Trial)).into_iter().collect();
        }
        let mut all = Vec::new();
        for of in Of::ALL {
            let focus = self.places.hands.at(At::List(of)).focus.as_ref();
            if self.in_sight(of.panel())
                && !(of == Of::History && self.everyday.sure)
                && let Some(focus) = focus
            {
                all.push((focus.clone(), From::List(of)));
            }
        }
        all
    }

    /// The search line, as the first letter typed at a list reaches it.
    pub(in crate::shell) fn list_writing(
        &mut self,
        of: Of,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Entity<InputState>> {
        if of == Of::Bookmarks {
            self.look_everywhere();
        }
        // The open collection has no line of its own.
        let line = self.line(At::List(of), of.placeholder(), of.enter(), window, cx);
        self.focus_line(At::List(of), window, cx);
        self.listed_mut(of).at = None;
        Some(line)
    }

    /// The list's keys, when nothing is being written.
    fn list_key(&mut self, of: Of, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let focus = self.places.hands.at(At::List(of)).focus.as_ref();
        let typing = !focus.is_some_and(|focus| focus.is_focused(window));
        if typing || of == Of::History && self.everyday.sure {
            return;
        }
        let k = &e.keystroke;
        let several = !self.listed(of).grid.is_empty();
        let across = if of == Of::Bookmarks {
            self.kept_across()
        } else {
            1
        };
        let shifts = k.modifiers.alt && of == Of::Bookmarks;
        let acts = match k.key.as_str() {
            "enter" | "backspace" | "delete" => true,
            "up" | "down" => shifts,
            _ => false,
        };
        if acts && self.brings_back(of, cx) {
            cx.stop_propagation();
            return;
        }
        match k.key.as_str() {
            "up" | "down" if shifts => {
                self.shift_bookmark(if k.key == "up" { -1 } else { 1 }, cx);
            }
            "left" if several || across > 1 => self.step(of, -1, cx),
            "right" if several || across > 1 => self.step(of, 1, cx),
            "up" | "down" if several => {
                if !self.step_over(of, k.key == "down", cx) {
                    self.focus_line(At::List(of), window, cx);
                    self.listed_mut(of).at = None;
                }
            }
            "down" => self.step(of, across as isize, cx),
            "up" => {
                let rows = self.rows_to_choose(of);
                let at = self.listed(of).at;
                if at.is_none_or(|at| rows.iter().take(across).any(|r| *r == at)) {
                    self.focus_line(At::List(of), window, cx);
                    self.listed_mut(of).at = None;
                } else {
                    self.step(of, -(across as isize), cx);
                }
            }
            "enter" => self.open_chosen(of, k.modifiers.secondary(cx), window, cx),
            "backspace" | "delete" => {
                let Some(at) = self.listed(of).at else { return };
                match of {
                    Of::History => self.remove_visit(at, cx),
                    Of::Bookmarks => self.remove_bookmark(at, cx),
                    Of::Downloads => self.clear_download(at, cx),
                    Of::Passwords => return,
                }
            }
            // Letters belong to the search line, wherever the cursor is: the
            // system's text input brings them there.
            _ if !(k.modifiers.platform || k.modifiers.control) => {
                self.typing.taken = false;
                return;
            }
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    /// One of the lists: what stands above it, and its rows or why there are
    /// none.
    pub(super) fn draw_list(
        &mut self,
        drawn: Drawn,
        row: impl Fn(&mut Self, usize, &mut Window, &mut Context<Self>) -> AnyElement + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Drawn {
            of,
            side,
            width,
            broad,
            above,
            none,
        } = drawn;
        let name = super::everyday::called(of.panel());
        let (pad, wide) = if side {
            (beside::pad(), width - beside::pad() * 2.)
        } else {
            let wide = if broad {
                content_width(width)
            } else {
                column(width)
            };
            (px(0.), wide)
        };
        let state = self.listed(of).list.clone();
        let body = match none {
            Some(none) => div()
                .w(wide)
                .h_full()
                .mx_auto()
                .child(none)
                .into_any_element(),
            None => gpui::list(
                state,
                cx.processor(move |this, n, window, cx| {
                    if this.listed(of).drawn_by(n) != n {
                        return div().into_any_element();
                    }
                    div()
                        .w_full()
                        .flex()
                        .justify_center()
                        .child(div().w(wide).flex_none().child(row(this, n, window, cx)))
                        .into_any_element()
                }),
            )
            .size_full()
            .into_any_element(),
        };
        let said = (!side).then(|| self.render_said(px(0.), cx)).flatten();
        let at = match of {
            Of::Bookmarks => self.bookmarks_at(),
            _ => (0, 0),
        };
        let mut above = above.into_iter();
        let top = above.next();
        let lines = move |bottom, lines: Vec<AnyElement>| {
            div()
                .flex()
                .flex_none()
                .flex_col()
                .w_full()
                .max_w(wide + pad * 2.)
                .mx_auto()
                .px(pad)
                .pb(bottom)
                .children(lines)
        };
        let under = div()
            .flex()
            .flex_col()
            .size_full()
            .child(lines(space::s4(), above.collect()))
            .child(
                div()
                    .id("list-rows")
                    .role(gpui::Role::List)
                    .aria_label(name)
                    .flex_1()
                    .min_h_0()
                    .child(body),
            );
        self.place_frame(At::List(of), name, cx)
            .on_key_down(cx.listener(move |s, e: &KeyDownEvent, w, cx| s.list_key(of, e, w, cx)))
            .gap(px(0.))
            .child(lines(px(0.), top.into_iter().collect()))
            .child(beside::Turned::new(("under", of as usize), at, under))
            .children(said)
            .into_any_element()
    }

    /// Puts what belongs beside each other there, where so many have room.
    pub(super) fn lay_wall(&mut self, of: Of, across: usize) {
        self.listed_mut(of).across = across;
        let grid = match of {
            _ if across < 2 => Vec::new(),
            Of::History => self.everyday.lines.borrow().grid(across),
            _ => self.downloads_grid(across),
        };
        self.listed_mut(of).arrange(grid);
    }

    /// Pictures or rows, where there is room for both.
    pub(super) fn views(&self, of: Of, cx: &Context<Self>) -> AnyElement {
        let owner = cx.weak_entity();
        let names = vec![
            Segment::icon("Pictures", Sign::Canvas),
            Segment::icon("List", Sign::Task),
        ];
        let now = usize::from(self.listed(of).plain);
        let views = Segmented::new(("list-views", of as usize), "View", names, now);
        let views = views.on_change(move |to, _, cx| {
            let _ = owner.update(cx, |s, cx| {
                s.listed_mut(of).plain = to == 1;
                cx.notify();
            });
        });
        views.into_any_element()
    }

    /// Choices under the line, in as many lines as they need.
    pub(super) fn chips(chips: Vec<AnyElement>) -> Option<AnyElement> {
        (!chips.is_empty()).then(|| {
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(space::s6())
                .pt(space::s6())
                .children(chips)
                .into_any_element()
        })
    }

    pub(super) fn tool_gone(&mut self, of: Of, cx: &mut Context<Self>) {
        let hand = self.places.hands.at_mut(At::List(of));
        hand.gone = Some(cx.background_executor().now());
        let list = self.listed_mut(of);
        // What was read need not stay in memory, nor be shown when it is old.
        (list.asked, list.more, list.failed, list.month) = (None, false, false, None);
        list.lay(Vec::new());
        match of {
            Of::History => {
                self.everyday.lines.get_mut().forget();
                self.browse(Ask::History(zephium_host::history::HistoryAsk::Close), cx);
            }
            Of::Bookmarks => self.forget_bookmarks(),
            Of::Downloads => self.everyday.got.clear(),
            Of::Passwords => self.everyday.passwords.leave(),
        }
        self.leave_pictures(cx);
    }

    /// Back after a while it begins anew; back at once it is as it was left.
    pub(super) fn tool_here(&mut self, of: Of, cx: &mut Context<Self>) {
        const WHILE: std::time::Duration = std::time::Duration::from_secs(180);
        let hand = self.places.hands.at_mut(At::List(of));
        let now = cx.background_executor().now();
        let old = hand.gone.take().is_some_and(|at| now - at > WHILE);
        if old {
            hand.line = None;
            *self.listed_mut(of) = Listed::default();
        }
    }
}

impl Listed {
    /// True once for each new thing that is looked for.
    pub fn asks(&mut self, what: &str) -> bool {
        if self.asked.as_deref() == Some(what) {
            return false;
        }
        let first = self.asked.is_none();
        self.asked = Some(what.to_owned());
        self.failed = false;
        if !first {
            self.at = None;
            self.to_top();
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::bench::Bench;
    use zephium_core::ports::store::ImportedVisit;

    fn draw(b: &mut Bench) -> anyhow::Result<()> {
        for _ in 0..3 {
            b.cx.run_until_parked();
            b.cx.update_window(b.window, |_, w, cx| w.draw(cx).clear(cx))?;
        }
        Ok(())
    }

    #[test]
    fn a_key_brings_a_row_out_of_sight_back_before_it_acts_on_it() -> anyhow::Result<()> {
        crate::shell::bench::run(|b| {
            let now = jiff::Timestamp::now().as_second();
            let visits = (0..80_i64).map(|n| {
                let visit = ImportedVisit {
                    url: format!("https://site{n}.example/"),
                    title: format!("Page {n}"),
                    visited_at: now - n,
                };
                (visit, None, String::new())
            });
            let visits = visits.collect();
            b.update(|s, _, _| s.store.link.seed_visits(visits))?;
            b.update(|s, _, cx| s.show_panel(Some(Panel::History), cx))?;
            b.settle(|_| true, |s| s.rows_to_choose(Of::History).len() >= 40)?;
            draw(b)?;
            let press = |b: &mut Bench| -> anyhow::Result<()> {
                let key = gpui::Keystroke::parse("delete")?;
                b.update(|s, w, cx| {
                    let focus = &s.places.hands.at(At::List(Of::History)).focus;
                    focus.clone().expect("the list takes keys").focus(w, cx);
                })?;
                draw(b)?;
                b.cx.update_window(b.window, |_, w, cx| w.dispatch_keystroke(key, cx))?;
                draw(b)
            };
            let rows = b.read(|s| s.rows_to_choose(Of::History).len());
            b.update(|s, _, cx| {
                s.step(Of::History, 1, cx);
                let last = *s.rows_to_choose(Of::History).last().expect("rows");
                s.listed(Of::History).list.scroll_to_reveal_item(last);
                cx.notify();
            })?;
            draw(b)?;
            press(b)?;
            assert_eq!(b.read(|s| s.rows_to_choose(Of::History).len()), rows);
            // It is there to be seen now, and the key takes it.
            press(b)?;
            b.settle(|_| true, |s| s.rows_to_choose(Of::History).len() < rows)
        })
    }
}
