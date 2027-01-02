//! Everything that was downloaded, as the files themselves: what comes in now
//! above, then the days. A file is opened, shown in its folder and dragged
//! out from here.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use gpui::{
    div, img, AnyElement, AppContext as _, Context, ExternalDragPayload, FileDragPaths,
    InteractiveElement as _, IntoElement, ParentElement, Pixels, Render, SharedString,
    StatefulInteractiveElement as _, Styled, StyledImage as _, Window,
};
use zephium_core::downloads::DownloadCall;
use zephium_core::tasks::Date;
use zephium_host::contract::Ask;
use zephium_ui::material::{edge_layer, Lit as _, Reach, Relief};
use zephium_ui::parts::beside::{self, Row, Said};
use zephium_ui::parts::place::{self, Empty};
use zephium_ui::parts::tile::{self, Shown, Tile};
use zephium_ui::parts::{Button, ButtonKind, ButtonSize, Menu, Progress, Typed as _};
use zephium_ui::sign::{Glyph, Sign};
use zephium_ui::tokens::{radius, size, space, text, ActiveLook as _, Depth, Look};

use super::act;
use super::everyday::Run;
use super::history::{more_button, with_menu};
use super::library::Seen;
use super::listed::{key, Drawn, Looked, Of};
use super::words::{say_date, say_month, say_past};
use super::Panel;
use crate::pages::workflows::Clock;
use crate::shell::downloads::{part, size as amount, sort, DownloadIntent, Downloading, Got};
use crate::shell::menu::Subject;
use crate::shell::Shell;

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Line {
    /// It comes in now, or waits to.
    Coming(SharedString),
    /// One day, or in pictures what is not much older.
    Day(SharedString),
    File(SharedString),
    NotRead,
    Elsewhere,
}

/// Nothing of it comes any more, and it can go off the list.
fn over(d: &Downloading) -> bool {
    matches!(
        d.got,
        Got::Done | Got::Failed(_) | Got::Stopped | Got::PausedRestart | Got::NeedsLink
    )
}

/// It is among what came, and no longer among what one waits for.
fn ended(d: &Downloading) -> bool {
    matches!(d.got, Got::Done | Got::Failed(_) | Got::Stopped)
}

/// A file that is being carried out of the window.
struct Carried {
    name: SharedString,
    place: Rc<RefCell<Option<PathBuf>>>,
}

struct Ghost(SharedString);

impl Render for Ghost {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = cx.look();
        div()
            .flex()
            .items_center()
            .gap(space::s6())
            .max_w(size::kept() * 2.)
            .px(space::s12())
            .py(space::s6())
            .step(text::body())
            .text_color(look.ink.primary)
            .bg(look.tone.overlay)
            .shadow(look.shadow(Depth::Overlay))
            .lit(radius::groove(), look.edge(Relief::Raised, Reach::Control))
            .child(
                Glyph::new(sort(&self.0))
                    .size(size::icon_s())
                    .color(look.ink.secondary),
            )
            .child(div().min_w_0().one_line().child(self.0.clone()))
    }
}

/// The head a file stands under among pictures: a day of its own would leave
/// most lines with one of them.
fn span_of(date: Date, today: Date) -> SharedString {
    let days = today.epoch_days() - date.epoch_days();
    match days {
        ..2 => say_past(date, date, today).into(),
        2..7 => "The past week".into(),
        _ => say_month(date).into(),
    }
}

/// A file nobody can look into: a sheet that says what it is.
fn sheet(name: &str, look: &Look) -> impl IntoElement {
    let kind = std::path::Path::new(name).extension();
    let kind = kind
        .and_then(|kind| kind.to_str())
        .filter(|kind| kind.len() < 6);
    let high = size::control_l() * 2.4;
    div()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(space::s6())
        .h(high)
        .w(high * 0.78)
        .bg(look.tone.raised)
        .shadow(look.shadow(Depth::Control))
        .lit(radius::row(), look.edge(Relief::Raised, Reach::Control))
        .child(
            Glyph::new(sort(name))
                .size(size::icon_l())
                .color(look.ink.secondary),
        )
        .children(kind.map(|kind| {
            div()
                .step(text::caption())
                .text_color(look.ink.tertiary)
                .child(kind.to_uppercase())
        }))
}

impl Shell {
    fn got_of(&self, looked: &Looked) -> Vec<usize> {
        let span = looked.span();
        let found = |d: &Downloading| {
            !self.everyday.cleared.contains(&d.id)
                && looked.in_words(&[&d.name, &d.site])
                && looked.of_site(&d.site)
                && span.is_none_or(|(start, end)| (start..end).contains(&d.at))
        };
        self.downloads
            .iter()
            .enumerate()
            .filter_map(|(i, d)| found(d).then_some(i))
            .collect()
    }

    fn got_at(&self, row: usize) -> Option<&Downloading> {
        match self.everyday.got.get(row)? {
            Line::Coming(id) | Line::File(id) => self.downloads.iter().find(|d| d.id == *id),
            _ => None,
        }
    }

    pub(super) fn download_rows(&self) -> Vec<usize> {
        let some = |row: &usize| matches!(self.everyday.got[*row], Line::Coming(_) | Line::File(_));
        (0..self.everyday.got.len()).filter(some).collect()
    }

    /// Its link can't be used again: the list takes another one.
    pub(in crate::shell) fn ask_new_link(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.bring(Panel::Downloads, cx);
        self.prompt_address(Of::Downloads, w, cx);
    }

    pub(super) fn open_download(&mut self, row: usize, cx: &mut Context<Self>) {
        let Some(d) = self.got_at(row) else { return };
        let intent = match d.got {
            Got::Done => DownloadIntent::Open(d.id.clone()),
            Got::Paused => DownloadIntent::Resume(d.id.clone()),
            Got::Failed(_) | Got::PausedRestart => DownloadIntent::Restart(d.id.clone()),
            _ => return,
        };
        self.download_intent(intent, cx);
    }

    /// Off the list at once; the record goes when it can't be taken back.
    pub(super) fn clear_download(&mut self, row: usize, cx: &mut Context<Self>) {
        if let Some(d) = self.got_at(row).filter(|d| over(d)).cloned() {
            self.clear_downloads(vec![d], cx);
        }
    }

    fn clear_downloads(&mut self, mut gone: Vec<Downloading>, cx: &mut Context<Self>) {
        // A released pause may own a request address. Don't retain it for Undo.
        gone.retain(|d| {
            if d.got.paused() {
                self.download_intent(DownloadIntent::Dismiss(d.id.clone()), cx);
                false
            } else {
                true
            }
        });
        let words = match gone.as_slice() {
            [] => return,
            [one] => format!("“{}” is off the list. The file stays.", one.name),
            many => format!("{} are off the list. The files stay.", many.len()),
        };
        let undo: Run = Rc::new(|this: &mut Shell, _, cx| {
            this.everyday.cleared.clear();
            this.unsay(cx);
        });
        // What was cleared before this is settled first.
        self.say(Sign::Download, words, Some(("Undo", undo)), cx);
        self.everyday.cleared = gone.into_iter().map(|d| d.id).collect();
    }

    pub(super) fn settle_cleared(&mut self, cx: &mut Context<Self>) {
        let cleared = std::mem::take(&mut self.everyday.cleared);
        let many = cleared.len() > 1;
        for id in cleared {
            self.download_intent(DownloadIntent::Dismiss(id), cx);
        }
        if many {
            self.forget_copies(cx);
        }
    }

    pub(super) fn render_downloaded(
        &mut self,
        width: Pixels,
        side: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let words = self.words_of(Of::Downloads, cx);
        let looked = self.looked_for(Of::Downloads, &words);
        let rows = self.got_of(&looked);
        let ask = format!("{:?} {:?} {:?}", looked.words, looked.days, looked.site);
        let failed = self.listed(Of::Downloads).failed;
        self.listed_mut(Of::Downloads).asks(&ask);
        self.listed_mut(Of::Downloads).failed = failed;
        let more = self.store.state.downloads.value.next.is_some();
        // What is looked for may be among those that were not read yet.
        if more && rows.len() < 30 {
            self.older_downloads(cx);
        }
        let wall = !side && !self.listed(Of::Downloads).plain;
        self.lay_downloads(&rows, &looked, more, wall);
        let room = place::content_width(width);
        let (across, tile) = tile::across(room);
        self.lay_wall(Of::Downloads, if wall { across } else { 1 });
        let none = if !rows.is_empty() || more && !failed {
            None
        } else if failed {
            let how = "Your files are where you saved them.";
            Some(Empty::new("Couldn’t read your downloads", how).action(
                Button::new("read-again", "Try again").on_press(act(cx, |s, _, cx| {
                    s.listed_mut(Of::Downloads).failed = false;
                    cx.notify();
                })),
            ))
        } else if looked.is_empty() {
            Some(Empty::new("Files you download are here", ""))
        } else {
            let how = "Try fewer letters, or the site it came from.";
            let none = Empty::new("No download like that", how);
            Some(if self.store.link.private {
                none
            } else {
                none.action(
                    div()
                        .ml(-space::s8())
                        .child(self.elsewhere(Of::Downloads, cx)),
                )
            })
        };
        let alone = none.is_some() && looked.is_empty() && !failed;
        let menu = self.downloads_menu(&rows, cx);
        let top = self.list_top(Of::Downloads, side, menu, cx);
        let mut above = vec![top.into_any_element()];
        if !alone {
            let mut chips = self.narrowed_by(Of::Downloads, &words, &looked, cx);
            let sites = rows.iter().take(40);
            let sites = sites.map(|&i| format!("https://{}/", self.downloads[i].site));
            let sites: Vec<_> = sites.collect();
            let sites = sites.iter().map(String::as_str);
            chips.extend(self.site_offer(Of::Downloads, &looked, sites, cx));
            let (find, _) = self.find_line(Of::Downloads, Vec::new(), window, cx);
            above.push(div().pt(space::s4()).child(find).into_any_element());
            above.push(self.pick_past(Of::Downloads, cx));
            above.extend(Self::chips(chips));
        }
        above.extend(self.downloads_trouble(cx));
        self.draw_list(
            Drawn {
                of: Of::Downloads,
                side,
                width,
                broad: wall,
                above,
                none,
            },
            move |this, n, window, cx| {
                if n + 12 >= this.everyday.got.len() {
                    this.older_downloads(cx)
                }
                if wall && let Some(row) = this.files_row(n, (room, tile), window, cx) {
                    return row;
                }
                this.download_line(n, window, cx)
            },
            cx,
        )
    }

    fn lay_downloads(&mut self, rows: &[usize], looked: &Looked, more: bool, wall: bool) {
        let today = self.today();
        let mut lines = Vec::with_capacity(rows.len() + 8);
        let of = rows.iter().map(|&i| &self.downloads[i]);
        let coming = of.clone().filter(|d| !ended(d));
        lines.extend(coming.map(|d| Line::Coming(d.id.clone())));
        let mut day = None;
        for d in of.filter(|d| ended(d)) {
            let date = Clock::local_at(d.at).map_or(today, |(date, _)| date);
            let said: SharedString = match wall {
                true => span_of(date, today),
                false => say_past(date, date, today).into(),
            };
            if day.as_ref() != Some(&said) {
                lines.push(Line::Day(said.clone()));
                day = Some(said);
            }
            lines.push(Line::File(d.id.clone()));
        }
        if self.listed(Of::Downloads).failed && more {
            lines.push(Line::NotRead);
        } else if !more && !looked.is_empty() && !rows.is_empty() && !self.store.link.private {
            lines.push(Line::Elsewhere);
        }
        let keys = lines.iter().map(|line| match line {
            Line::Coming(id) => key((1, id)),
            Line::Day(day) => key((2, day)),
            Line::File(id) => key((3, id)),
            Line::NotRead => key(4),
            Line::Elsewhere => key(5),
        });
        let keys = keys.collect();
        self.everyday.got = lines;
        self.listed_mut(Of::Downloads).lay(keys);
    }

    /// Which of them stand beside each other, by the first of each row: what
    /// comes in is as wide as two files are.
    pub(super) fn downloads_grid(&self, across: usize) -> Vec<usize> {
        let got = &self.everyday.got;
        let mut grid: Vec<usize> = (0..got.len()).collect();
        let (mut first, mut used) = (0, 0);
        for (n, line) in got.iter().enumerate() {
            let most = match line {
                Line::Coming(_) => (across / 2).max(1),
                Line::File(_) => across,
                _ => {
                    used = 0;
                    continue;
                }
            };
            if used == 0 || used == most {
                (first, used) = (n, 0);
            }
            used += 1;
            grid[n] = first;
        }
        grid
    }

    /// The same for the keyboard.
    pub(super) fn downloads_across(&self) -> Vec<Vec<usize>> {
        let mut rows: Vec<Vec<usize>> = Vec::new();
        for n in self.download_rows() {
            let row = self.listed(Of::Downloads).beside(n);
            match rows.last_mut() {
                Some(last) if row.len() == 1 && self.listed(Of::Downloads).grid()[n] == last[0] => {
                    last.push(n)
                }
                _ => rows.push(vec![n]),
            }
        }
        rows
    }

    fn files_row(
        &mut self,
        n: usize,
        (room, wide): (Pixels, Pixels),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let at = self.listed(Of::Downloads).beside(n);
        let coming = match self.everyday.got.get(n)? {
            Line::Day(day) => {
                return Some(tile::head(day.clone(), &cx.look()).into_any_element());
            }
            Line::Coming(_) => true,
            Line::File(_) => false,
            _ => return None,
        };
        let most = (self.listed(Of::Downloads).across / 2).max(1) as f32;
        let gap = space::s16();
        let files = at.filter_map(|n| {
            let d = self.got_at(n)?.clone();
            Some(match coming {
                true => {
                    let card = self.file_row(n, &d, window, cx);
                    let wide = (room - gap * (most - 1.)) / most;
                    div().flex_none().w(wide).child(card).into_any_element()
                }
                false => self.file_tile(n, &d, wide, window, cx),
            })
        });
        let files: Vec<_> = files.collect();
        Some(if coming {
            let row = div().flex().items_start().gap_x(gap).pb(space::s8());
            row.children(files).into_any_element()
        } else {
            tile::line(wide, 1).children(files).into_any_element()
        })
    }

    /// A file as it looks inside, or as a sheet with its kind on it.
    fn file_tile(
        &mut self,
        n: usize,
        d: &Downloading,
        wide: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let seen = match d.got {
            Got::Done => self.file_face(&d.id, true, cx),
            _ => Seen::None,
        };
        let gone = matches!(seen, Seen::Gone);
        let (picture, face) = match seen {
            Seen::Picture(picture) => (Some(picture), None),
            Seen::Icon(icon) => {
                let icon = img(icon).size(size::control_l() * 2.);
                (None, Some(icon.into_any_element()))
            }
            _ => (None, Some(sheet(&d.name, &look).into_any_element())),
        };
        let face = div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .children(face);
        let here = self.listed(Of::Downloads).at == Some(n);
        let subject = Subject::Got(key(&d.id));
        let about = self.menu_subject(cx) == Some(subject);
        let of = key(&d.id) as usize;
        let id = d.id.clone();
        let button = |sign, name: &'static str, intent: DownloadIntent| {
            Button::icon(("file-does", of), sign, name)
                .size(ButtonSize::Small)
                .on_press(act(cx, move |s, _, cx| {
                    s.download_intent(intent.clone(), cx)
                }))
        };
        let does = match d.got {
            Got::Done if gone => None,
            Got::Done => Some(button(
                Sign::Folder,
                "Show in its folder",
                DownloadIntent::Show(id),
            )),
            Got::Failed(_) => Some(button(
                Sign::Reload,
                "Try again",
                DownloadIntent::Restart(id),
            )),
            _ => Some(button(
                Sign::Reload,
                "Download again",
                DownloadIntent::Restart(id),
            )),
        };
        let shown = Shown {
            picture,
            icon: None,
            name: d.name.clone(),
        };
        let mut said = self.said_of(d, gone, cx);
        // Its head names no day.
        let today = self.today();
        let day = Clock::local_at(d.at).map(|(date, _)| date);
        if let Some(day) = day.filter(|day| today.epoch_days() - day.epoch_days() > 1) {
            said = said.and(say_date(day));
        }
        let mut tile = Tile::new(("file", of), wide, shown, d.name.clone(), said)
            .face(face)
            .cursor(here || about, here && window.last_input_was_keyboard())
            .on_press(act(cx, move |s, _, cx| {
                s.listed_mut(Of::Downloads).at = Some(n);
                s.open_download(n, cx);
                cx.notify();
            }));
        if let Some(does) = does {
            tile = tile.action(does);
        }
        let tile = tile.action(more_button(("file-more", of), subject, cx));
        match d.got == Got::Done && !gone {
            true => with_menu(self.can_leave(d, tile, cx), subject, cx),
            false => with_menu(tile, subject, cx),
        }
    }

    fn said_of(&self, d: &Downloading, gone: bool, cx: &Context<Self>) -> Said {
        let look = cx.look();
        let from = |size: Option<String>| match size {
            Some(size) => format!("{size} from {}", d.site),
            None => format!("From {}", d.site),
        };
        match &d.got {
            Got::Done if gone => Said::new("No longer in its folder"),
            Got::Done if d.insecure => {
                let words = format!("{}, not encrypted", from(d.total.map(amount)));
                Said::new(words)
            }
            Got::Done => Said::new(from(d.total.map(amount))),
            Got::Held => Said::new("This file can harm your computer")
                .ink(look.status.wait.text)
                .lines(2),
            Got::NeedsLink => Said::new("Paused, needs a new link"),
            Got::Stopped => Said::new(from(Some("Stopped,".into()))),
            Got::Failed(why) => Said::new(why.clone()).ink(look.status.bad.text).lines(2),
            _ => Said::new(self.download_said(d)),
        }
    }

    fn downloads_menu(&self, rows: &[usize], cx: &Context<Self>) -> Option<Menu> {
        if self.downloads.is_empty() {
            return None;
        }
        let day = self
            .item("another-day", "Go to a day", cx, |s, _, cx| {
                s.turn_month(Of::Downloads, cx)
            })
            .sign(Sign::Calendar);
        let menu = Menu::new("downloads-menu", size::menu_wide()).group(vec![day]);
        let ended = rows
            .iter()
            .map(|&i| &self.downloads[i])
            .filter(|d| ended(d));
        let ended: Vec<_> = ended.map(|d| d.id.clone()).collect();
        if ended.is_empty() {
            return Some(menu);
        }
        let clear = move |s: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
            let gone = s.downloads.iter().filter(|d| ended.contains(&d.id));
            let gone = gone.cloned().collect();
            s.clear_downloads(gone, cx)
        };
        let clear = self.item("clear-downloads", "Clear the list", cx, clear);
        Some(menu.group(vec![clear.sign(Sign::Delete)]))
    }

    /// What stands in the way of the downloads, and what can be done.
    fn downloads_trouble(&self, cx: &Context<Self>) -> Option<AnyElement> {
        use zephium_core::downloads::DownloadError::{Destination, Permission};
        let look = cx.look();
        let owner = &self.store.state.downloads.value;
        let refused = |r: &std::sync::Arc<zephium_core::downloads::DownloadView>| {
            matches!(r.error, Some(Permission | Destination))
        };
        let cleanup = owner.cleanup.as_ref();
        let cleanup = cleanup.and_then(|v| v.error.map(|err| (v.running, err)));
        let (words, button) = if let Some((running, error)) = cleanup {
            let why = zephium_host::downloads::message(error);
            let name = if running {
                "Cleaning up…"
            } else {
                "Clean up again"
            };
            let again = Button::new("retry-cleanup", name).on_press(act(cx, move |s, _, cx| {
                if !running {
                    s.browse(Ask::Download(DownloadCall::RetryCleanup), cx)
                }
            }));
            (format!("A part of a file is left. {why}"), again)
        } else if owner.rows.iter().take(1).any(refused) {
            let other = Button::new("folder", "Choose another folder")
                .on_press(act(cx, |s, _, cx| {
                    s.browse(Ask::Download(DownloadCall::ChooseDirectory), cx)
                }));
            ("Zephium can’t save to your download folder.".into(), other)
        } else {
            return None;
        };
        Some(
            div()
                .flex()
                .flex_col()
                .items_start()
                .gap(space::s8())
                .mt(space::s8())
                .p(space::s12())
                .rounded(radius::groove())
                .bg(look.fill.quiet)
                .step(text::small())
                .text_color(look.ink.secondary)
                .child(words)
                .child(button.size(ButtonSize::Small))
                .into_any_element(),
        )
    }

    fn older_downloads(&mut self, cx: &mut Context<Self>) {
        let Some(cursor) = self.store.state.downloads.value.next.clone() else {
            return;
        };
        let list = self.listed_mut(Of::Downloads);
        if list.failed || list.more {
            return;
        }
        list.more = true;
        self.browse_then(
            Ask::Download(DownloadCall::List {
                before: Some(cursor),
                limit: 100,
            }),
            |s, done, _| {
                let list = s.listed_mut(Of::Downloads);
                (list.more, list.failed) = (false, done.is_err());
            },
            cx,
        )
    }

    /// The file as the system shows it, or what became of it.
    fn download_face(&mut self, d: &Downloading, cx: &mut Context<Self>) -> (AnyElement, bool) {
        let look = cx.look();
        let seen = if d.got == Got::Done {
            self.file_face(&d.id, false, cx)
        } else {
            Seen::None
        };
        let side = size::control_l();
        let slot = div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(side);
        let gone = matches!(seen, Seen::Gone);
        let face = match seen {
            Seen::Picture(picture) => slot
                .child(
                    img(picture)
                        .size_full()
                        .object_fit(gpui::ObjectFit::Cover)
                        .rounded(radius::row()),
                )
                .child(edge_layer(
                    radius::row(),
                    look.edge(Relief::Level, Reach::Control),
                )),
            Seen::Icon(icon) => slot.child(img(icon).size_full()),
            _ => {
                let (sign, ink) = match d.got {
                    Got::Done if gone => (sort(&d.name), look.ink.faint),
                    Got::Held => (Sign::Warning, look.status.wait.text),
                    _ => (sort(&d.name), look.ink.secondary),
                };
                slot.rounded(radius::row())
                    .bg(look.fill.quiet)
                    .child(Glyph::new(sign).size(size::icon_m()).color(ink))
            }
        };
        (face.into_any_element(), gone)
    }

    fn download_line(
        &mut self,
        n: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let Some(line) = self.everyday.got.get(n).cloned() else {
            return div().into_any_element();
        };
        let id = match line {
            Line::Coming(id) | Line::File(id) => id,
            Line::Day(day) => {
                return beside::part(day, 0, None, &look).into_any_element();
            }
            Line::NotRead => {
                return self.not_read(
                    Of::Downloads,
                    "Couldn’t read the earlier ones",
                    |s, cx| s.older_downloads(cx),
                    cx,
                )
            }
            Line::Elsewhere => return self.elsewhere(Of::Downloads, cx),
        };
        match self.downloads.iter().find(|d| d.id == id).cloned() {
            Some(d) => self.file_row(n, &d, window, cx),
            None => div().into_any_element(),
        }
    }

    fn file_row(
        &mut self,
        n: usize,
        d: &Downloading,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let (face, gone) = self.download_face(d, cx);
        let here = self.listed(Of::Downloads).at == Some(n);
        let subject = Subject::Got(key(&d.id));
        let about = self.menu_subject(cx) == Some(subject);
        let id = d.id.clone();
        let press = |intent: DownloadIntent| {
            act(cx, move |this, _, cx| {
                this.download_intent(intent.clone(), cx)
            })
        };
        let of = key(&d.id) as usize;
        let tool = |id: &'static str, sign, name: &'static str, intent| {
            Button::icon((id, of), sign, name)
                .kind(ButtonKind::Bare)
                .size(ButtonSize::Small)
                .on_press(press(intent))
        };
        let said = self.said_of(d, gone, cx);
        let asks = d.got == Got::NeedsLink;
        let mut row = Row::new(("got", of), d.name.clone())
            .face(face)
            .under(said)
            .cursor(here || about, here && window.last_input_was_keyboard())
            .on_press(act(cx, move |this, window, cx| {
                this.listed_mut(Of::Downloads).at = Some(n);
                if asks {
                    return this.ask_new_link(window, cx);
                }
                this.open_download(n, cx);
                cx.notify();
            }));
        row = match &d.got {
            Got::Stopping | Got::Finishing => row,
            Got::Starting => row.answer(tool(
                "got-stop",
                Sign::Close,
                "Stop downloading",
                DownloadIntent::Cancel(id),
            )),
            Got::Coming => row.answer(tool(
                "got-pause",
                Sign::Pause,
                "Pause",
                DownloadIntent::Pause(id),
            )),
            Got::Paused => row.answer(tool(
                "got-on",
                Sign::Play,
                "Resume",
                DownloadIntent::Resume(id),
            )),
            Got::PausedRestart => row.below(
                div().flex().justify_end().child(
                    Button::new(("got-restart", of), "Start again")
                        .size(ButtonSize::Small)
                        .on_press(press(DownloadIntent::Restart(id))),
                ),
            ),
            Got::NeedsLink => row.below(
                div().flex().justify_end().child(
                    Button::new(("got-link", of), "New link")
                        .size(ButtonSize::Small)
                        .on_press(act(cx, |s, w, cx| s.ask_new_link(w, cx))),
                ),
            ),
            Got::Held => row.below(
                div()
                    .flex()
                    .justify_end()
                    .gap(space::s6())
                    .child(
                        Button::new(("got-keep", of), "Keep")
                            .kind(ButtonKind::Bare)
                            .size(ButtonSize::Small)
                            .on_press(press(DownloadIntent::Keep(id.clone()))),
                    )
                    .child(
                        Button::new(("got-delete", of), "Delete")
                            .size(ButtonSize::Small)
                            .on_press(press(DownloadIntent::Delete(id))),
                    ),
            ),
            Got::Done if gone => row.quiet().does(more_button(("got-more", of), subject, cx)),
            Got::Done => row.does(tool(
                "got-show",
                Sign::Folder,
                "Show in its folder",
                DownloadIntent::Show(id),
            )),
            Got::Failed(_) => row.answer(tool(
                "got-again",
                Sign::Reload,
                "Try again",
                DownloadIntent::Restart(id),
            )),
            Got::Stopped => row.quiet().does(tool(
                "got-again",
                Sign::Reload,
                "Download again",
                DownloadIntent::Restart(id),
            )),
        };
        if !ended(d) {
            if let Some(part) = part(d) {
                row = row.below(Progress::new(part));
            }
            // It is what one waits for, so it stands apart from the days.
            let card = div()
                .mt(space::s4())
                .py(space::s4())
                .bg(look.tone.raised)
                .lit(radius::card(), look.edge(Relief::Level, Reach::Control))
                .child(row);
            return with_menu(card, subject, cx);
        }
        if d.got != Got::Done || gone {
            return with_menu(row, subject, cx);
        }
        with_menu(self.can_leave(d, row, cx), subject, cx)
    }

    /// Lets a file be carried out of the window. Where it lies is read as
    /// soon as it is taken.
    fn can_leave(
        &self,
        d: &Downloading,
        el: impl IntoElement,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let (shell, file) = (cx.weak_entity(), d.id.to_string());
        let place: Rc<RefCell<Option<PathBuf>>> = Rc::default();
        let carried = Carried {
            name: d.name.clone(),
            place,
        };
        div()
            .id(("got-place", key(&d.id) as usize))
            .on_drag(carried, move |carried, _, _, cx| {
                let place = carried.place.clone();
                let read = shell.read_with(cx, |s, _| s.store.link.file_of(file.clone()));
                if let Ok(read) = read {
                    cx.spawn(async move |_| *place.borrow_mut() = read.await)
                        .detach();
                }
                cx.new(|_| Ghost(carried.name.clone()))
            })
            .external_drag_payload(|carried: &Carried, _, _| {
                let place = carried.place.borrow().clone()?;
                let files = FileDragPaths::new([(place, false)]);
                Some(ExternalDragPayload::Files(files))
            })
            .child(el)
    }

    pub(in crate::shell) fn render_got_menu(&self, id: u64, cx: &Context<Self>) -> Option<Menu> {
        let d = self.downloads.iter().find(|d| key(&d.id) == id)?;
        let ask = |id: &'static str, name: &'static str, sign, intent: DownloadIntent| {
            self.item(id, name, cx, move |s, _, cx| {
                s.download_intent(intent.clone(), cx)
            })
            .sign(sign)
        };
        let at = &d.id;
        let first = match d.got {
            Got::Done => vec![
                ask(
                    "file-open",
                    "Open",
                    Sign::Open,
                    DownloadIntent::Open(at.clone()),
                ),
                ask(
                    "file-show",
                    "Show in its folder",
                    Sign::Folder,
                    DownloadIntent::Show(at.clone()),
                ),
            ],
            Got::Coming => vec![ask(
                "file-pause",
                "Pause",
                Sign::Pause,
                DownloadIntent::Pause(at.clone()),
            )],
            Got::Paused => vec![ask(
                "file-on",
                "Resume",
                Sign::Play,
                DownloadIntent::Resume(at.clone()),
            )],
            Got::PausedRestart => vec![ask(
                "file-on",
                "Start again",
                Sign::Reload,
                DownloadIntent::Restart(at.clone()),
            )],
            Got::NeedsLink => {
                let link = self.item("file-link", "New link", cx, |s, w, cx| {
                    s.ask_new_link(w, cx)
                });
                vec![link.sign(Sign::Link)]
            }
            Got::Failed(_) | Got::Stopped => vec![ask(
                "file-again",
                "Download again",
                Sign::Reload,
                DownloadIntent::Restart(at.clone()),
            )],
            _ => Vec::new(),
        };
        let (site, gone) = (d.site.clone(), d.clone());
        let from = {
            let site = site.clone();
            let name = format!("Only from {site}");
            self.item("file-site", name, cx, move |s, _, cx| {
                s.only_site(Of::Downloads, Some(site.clone()), cx);
                s.bring(Panel::Downloads, cx);
            })
            .sign(Sign::Search)
        };
        let last = if over(d) {
            self.item("file-clear", "Remove from the list", cx, move |s, _, cx| {
                s.clear_downloads(vec![gone.clone()], cx)
            })
            .sign(Sign::Close)
        } else {
            ask(
                "file-stop",
                "Stop downloading",
                Sign::Close,
                DownloadIntent::Cancel(at.clone()),
            )
        };
        let menu = Menu::new("file-menu", size::menu_wide());
        let menu = if first.is_empty() {
            menu
        } else {
            menu.group(first)
        };
        let menu = if site.is_empty() {
            menu
        } else {
            menu.group(vec![from])
        };
        Some(menu.group(vec![last]))
    }
}
