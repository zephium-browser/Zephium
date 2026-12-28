//! What was copied, as it is drawn: its rows, the one that is chosen whole
//! above them, and the few words before it is turned on.

use std::time::Duration;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, img, AnyElement, Context, InteractiveElement, IntoElement, ParentElement, Pixels, Rgba,
    SharedString, StatefulInteractiveElement as _, Styled, StyledImage as _,
};
use zephium_find::{Found, Thing, What};
use zephium_host::clipboard::{colour, Entry, Kind, Stand, DAYS};
use zephium_system::clipboard::May;
use zephium_ui::material::edge_layer;
use zephium_ui::parts::launcher::{act, Piece, PieceLook};
use zephium_ui::parts::{Button, ButtonKind, ButtonSize, Segment, Segmented, Typed as _};
use zephium_ui::sign::{Glyph, Sign};
use zephium_ui::tokens::{radius, size, space, text, ActiveLook as _};

use super::copied::when;
use super::high::Holds;
use super::{At, Deed, Launcher};
use crate::clips::Clips;

/// Files that are named above the rows.
const FILES: usize = 3;
/// A press that comes right after the question was meant for what lay there.
const NEW: Duration = Duration::from_millis(500);
/// Words this long are one thing to look for or to do.
const SHORT: usize = 120;

fn sign(kind: Kind) -> Sign {
    match kind {
        Kind::Text => Sign::Answer,
        Kind::Link => Sign::Link,
        Kind::Colour => Sign::Palette,
        Kind::Code => Sign::Code,
        Kind::Table => Sign::Table,
        Kind::Picture => Sign::Picture,
        Kind::Files => Sign::File,
        Kind::Secret => Sign::Key,
    }
}

fn paint(entry: &Entry) -> Option<Rgba> {
    let [r, g, b, a] = colour(entry.head.trim())?;
    Some(Rgba { r, g, b, a })
}

/// The same as it is said in a sentence.
fn ago(at: i64) -> String {
    match when(at) {
        ago if ago.ends_with("min") => format!("{ago} ago"),
        when if when == "Now" || when == "Yesterday" => when.to_lowercase(),
        when => when,
    }
}

/// How much longer something is held.
fn left(until: i64) -> String {
    let left = (until - jiff::Timestamp::now().as_millisecond()).max(0);
    match (left as u64).div_ceil(60_000) {
        0 | 1 => "less than a minute".into(),
        minutes => format!("{minutes} minutes"),
    }
}

impl Launcher {
    /// What it is, at the beginning of its row.
    pub(super) fn piece_mark(
        &mut self,
        id: u64,
        side: Pixels,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let Some(entry) = self.entry(id).cloned() else {
            return div().size(side).into_any_element();
        };
        let corner = side * 0.22;
        let framed = |inner: gpui::Div| {
            inner
                .relative()
                .flex_none()
                .size(side)
                .rounded(corner)
                .overflow_hidden()
                .child(edge_layer(
                    corner,
                    zephium_ui::parts::card::pane_edge(&look),
                ))
                .into_any_element()
        };
        match entry.kind {
            Kind::Colour => {
                if let Some(colour) = paint(&entry) {
                    return framed(div().bg(colour));
                }
            }
            Kind::Picture => {
                let picture = self.picture_of(id, false, cx);
                return framed(div().bg(look.fill.quiet).children(picture.map(|picture| {
                    img(picture)
                        .size_full()
                        .object_fit(gpui::ObjectFit::Cover)
                        .rounded(corner)
                })));
            }
            Kind::Link => {
                let mut page = Found::from(&Thing::new(What::Page(String::new()), "", 0.));
                page.url = Some(entry.head.trim().to_owned());
                return self.mark(&page, side, cx);
            }
            Kind::Files => {
                if let Some(path) = entry.head.lines().next() {
                    let file = Found::from(&Thing::new(What::File(path.to_owned()), "", 0.));
                    return self.mark(&file, side, cx);
                }
            }
            _ => {}
        }
        Glyph::new(sign(entry.kind))
            .size(size::icon_m())
            .color(look.ink.secondary)
            .into_any_element()
    }

    /// When it was copied, or what Return does with it.
    pub(super) fn piece_end(
        &mut self,
        i: usize,
        id: u64,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let look = cx.look();
        let entry = self.entry(id)?.clone();
        let taken = self.taken().iter().position(|taken| *taken == id);
        let many = self.taken().len();
        let quiet = |words: String| {
            div()
                .step(text::small())
                .figures()
                .text_color(look.ink.tertiary)
                .child(words)
                .into_any_element()
        };
        let last = if self.at == At::Row(i) {
            let words = match many {
                0 | 1 => "Paste".into(),
                many => format!("Paste {many}").into(),
            };
            act(words, cx).into_any_element()
        } else if self.copied.level.is_none() {
            quiet(format!("Copied {}", ago(entry.at)))
        } else {
            quiet(match entry.until {
                Some(until) => format!("{} left", left(until)),
                None => when(entry.at),
            })
        };
        let number = taken.map(|n| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(size::badge())
                .rounded_full()
                .bg(look.ink.primary)
                .text_color(look.tone.material)
                .step(text::small())
                .figures()
                .child((n + 1).to_string())
        });
        let pin = entry.pinned.then(|| {
            Glyph::new(Sign::Pushpin)
                .size(size::icon_s())
                .color(look.ink.tertiary)
        });
        Some(
            div()
                .flex()
                .items_center()
                .gap(space::s8())
                .children(pin)
                .child(last)
                .children(number)
                .into_any_element(),
        )
    }

    /// The chosen one, whole.
    fn card(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let Some(What::Copied(id)) = self.chosen().map(|found| found.what.clone()) else {
            return None;
        };
        let entry = self.entry(id)?.clone();
        let words = || SharedString::from(entry.head.trim_end().to_owned());
        let seen = self.copied.level.as_ref().and_then(|l| l.seen.clone());
        let look = match entry.kind {
            Kind::Text => PieceLook::Words(words()),
            Kind::Code => PieceLook::Code(words()),
            Kind::Table => {
                let rows = entry.head.lines().filter(|line| !line.trim().is_empty());
                let cells = |row: &str| {
                    let cells = row.split('\t').map(|cell| cell.trim().to_owned().into());
                    cells.collect()
                };
                PieceLook::Table(rows.take(8).map(cells).collect())
            }
            Kind::Colour => {
                let other = self.ways(id).pop().unwrap_or_default();
                PieceLook::Colour(paint(&entry)?.into(), words(), other.into())
            }
            Kind::Picture => PieceLook::Picture(self.picture_of(id, true, cx)),
            Kind::Link => {
                let url = entry.head.trim().to_owned();
                let known = self.sources(|s| s.place(&url));
                let picture = known.and_then(|page| self.seen(&page, cx));
                let title = self.title_of(&entry);
                let address = zephium_find::pages::address(&url).unwrap_or(url);
                PieceLook::Link {
                    picture,
                    mark: self.piece_mark(id, size::launcher_app(), cx),
                    address: match title {
                        Some(_) => address.clone().into(),
                        None => SharedString::default(),
                    },
                    name: title.unwrap_or(address).into(),
                }
            }
            Kind::Files => {
                let paths: Vec<String> = entry.head.lines().map(Into::into).collect();
                let files = paths.iter().take(FILES).map(|path| {
                    let file = Thing::new(What::File(path.clone()), "", 0.);
                    let name = path.rsplit(['/', '\\']).next().unwrap_or(path).to_owned();
                    let mark = self.mark(&Found::from(&file), size::control_s(), cx);
                    (mark, name.into())
                });
                let files: Vec<_> = files.collect();
                let more = (entry.many as usize).saturating_sub(files.len());
                PieceLook::Files(files, more)
            }
            Kind::Secret => match seen.filter(|(of, _)| *of == id) {
                Some((_, words)) => PieceLook::Code(words),
                None => {
                    let left = left(entry.until.unwrap_or_default());
                    let what = match entry.head.as_str() {
                        "" => "It looks like a secret".to_owned(),
                        site => format!("A link to {site} with a secret in it"),
                    };
                    PieceLook::Secret(
                        format!("{what}, so it is written nowhere and gone in {left}.").into(),
                        vec![
                            self.piece_button("piece-show", "Show", id, cx),
                            self.piece_button("piece-keep", "Keep", id, cx),
                        ],
                    )
                }
            },
        };
        let from = match (&entry.page, &entry.app) {
            (Some((url, title)), _) => {
                let page = if title.is_empty() {
                    zephium_find::pages::address(url).unwrap_or_default()
                } else {
                    title.clone()
                };
                format!("From {page}")
            }
            (None, Some((_, app))) => format!("From {app}"),
            (None, None) => "Copied".to_owned(),
        };
        let mark = entry
            .app
            .as_ref()
            .filter(|_| entry.page.is_none())
            .and_then(|(app, _)| self.icon(&What::App(app.clone()), cx));
        let much = match entry.kind {
            Kind::Picture => entry.sides.map(|[wide, high]| format!("{wide} × {high}")),
            Kind::Text | Kind::Code if entry.many > 1 => Some(format!("{} lines", entry.many)),
            Kind::Table => Some(format!("{} rows", entry.many)),
            _ => None,
        };
        let when = ago(entry.at);
        let much = much.map_or(when.clone(), |much| format!("{when}  ·  {much}"));
        Some(
            Piece {
                look,
                mark: mark.map(|mark| {
                    img(mark)
                        .flex_none()
                        .size(size::icon_m())
                        .into_any_element()
                }),
                from: from.into(),
                much: much.into(),
                press: self.press(cx, move |this, window, cx| {
                    this.paste(id, false, window, cx);
                }),
            }
            .into_any_element(),
        )
    }

    fn piece_button(
        &self,
        name: &'static str,
        words: &'static str,
        id: u64,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        use zephium_find::doing::Doing;
        let press = self.press(cx, move |this, window, cx| {
            let doing = if words == "Show" {
                Doing::Show
            } else {
                Doing::Keep
            };
            this.with_piece(id, doing, window, cx);
        });
        Button::new(name, words)
            .size(ButtonSize::Small)
            .kind(ButtonKind::Bare)
            .on_press(move |window, cx| {
                cx.stop_propagation();
                press(window, cx);
            })
            .into_any_element()
    }

    /// The whole list of what was copied, or why there is none.
    pub(super) fn copied_list(&mut self, cx: &mut Context<Self>) -> AnyElement {
        if !self.keeps_copies(cx) {
            return self.begins(cx);
        }
        if self.rows.is_empty() {
            let words = if self.typed.trim().is_empty() {
                "Nothing yet. What you copy from now on is here."
            } else {
                "Nothing you copied fits these words."
            };
            return self.only(
                div()
                    .step(text::body())
                    .text_color(cx.look().ink.secondary)
                    .px(space::s8())
                    .pb(space::s8())
                    .child(words)
                    .into_any_element(),
                cx,
            );
        }
        let card = self.card(cx).map(|card| {
            div()
                .flex_none()
                .px(space::s8())
                .pb(space::s8())
                .child(card)
        });
        let above = if card.is_some() {
            Piece::height() + space::s8()
        } else {
            Pixels::ZERO
        };
        let list = self.rows_below(above, cx);
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .children(card)
            .child(list)
            .into_any_element()
    }

    /// Something alone, as high as it is.
    fn only(&self, content: AnyElement, cx: &mut Context<Self>) -> AnyElement {
        let (drawn, foot) = (cx.weak_entity(), self.foot_high());
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .px(space::s8())
            .on_children_prepainted(move |parts, _, cx| {
                let all = parts.first().map_or(Pixels::ZERO, |part| part.size.height);
                let holds = Holds {
                    above: all,
                    all: all + space::s8(),
                    foot,
                };
                let _ = drawn.update(cx, |this, cx| this.holds(holds, cx));
            })
            .child(div().flex_none().child(content))
            .into_any_element()
    }

    /// One plain sentence and the days, before anything is kept.
    fn begins(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let look = cx.look();
        let Some(clips) = Clips::of(cx) else {
            return self.only(
                div()
                    .step(text::body())
                    .text_color(look.ink.secondary)
                    .px(space::s8())
                    .pb(space::s8())
                    .child("This copy of Zephium doesn’t keep what you copy.")
                    .into_any_element(),
                cx,
            );
        };
        let days = DAYS[self.copied.days];
        let mac = cfg!(target_os = "macos");
        let (stand, may) = (clips.stand(), clips.may());
        let (title, about, does): (&str, String, &str) = match stand {
            Stand::Shut(why) => ("Nothing is kept now", why.to_owned(), "Try again"),
            Stand::On => (
                "macOS doesn’t let Zephium read what you copy",
                "Allow it there under Paste from Other Apps, and what you copy is kept from then on."
                    .to_owned(),
                "Open System Settings",
            ),
            Stand::Off if clips.is_passing() => (
                "Find again what you copied",
                "Zephium keeps what you copy until you quit it, in memory only, but never what an app marks as secret or what you copy in a private window.".to_owned(),
                "Turn on",
            ),
            Stand::Off => (
                "Find again what you copied",
                format!(
                    "Zephium keeps what you copy on this computer for {}, encrypted, but never what an app marks as secret or what you copy in a private window.",
                    said_days(days)
                ),
                "Turn on",
            ),
        };
        let choice = (stand == Stand::Off && !clips.is_passing()).then(|| {
            let segments = DAYS.map(|days| Segment::new(said_days(days))).to_vec();
            let choose = cx.weak_entity();
            Segmented::new("copied-days", "Keep it for", segments, self.copied.days).on_change(
                move |i, _, cx| {
                    let _ = choose.update(cx, |this, cx| {
                        this.copied.days = i;
                        cx.notify();
                    });
                },
            )
        });
        let asks = mac && stand == Stand::Off && may == May::AskFirst;
        let press = self.press(cx, |this, window, cx| this.turn_on_copied(window, cx));
        let content = div()
            .flex()
            .flex_col()
            .gap(space::s12())
            .p(space::s16())
            .rounded(radius::groove())
            .bg(look.fill.quiet)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(space::s4())
                    .child(
                        div()
                            .step(text::title())
                            .text_color(look.ink.primary)
                            .child(title),
                    )
                    .child(
                        div()
                            .step(text::body())
                            .text_color(look.ink.secondary)
                            .child(about),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(space::s12())
                    .child(div().flex_none().children(choice))
                    .child(
                        Button::new("copied-on", does)
                            .kind(ButtonKind::Main)
                            .on_press(move |w, cx| press(w, cx)),
                    ),
            )
            .when(asks, |el| {
                el.child(
                    div()
                        .step(text::small())
                        .text_color(look.ink.tertiary)
                        .child("macOS may ask you then whether Zephium may read what you copy."),
                )
            })
            .into_any_element();
        self.only(content, cx)
    }

    /// Whether Zephium may press the keys, in our words before the system's.
    pub(super) fn asks_paste(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let yes = self.pastes.as_ref()?.yes;
        let look = cx.look();
        let answer = |this: &Self,
                      name: &'static str,
                      words: &'static str,
                      says: bool,
                      cx: &mut Context<Self>| {
            let press = this.press(cx, move |this, window, cx| {
                this.answer_paste(says, window, cx);
            });
            div()
                .relative()
                .when(yes == says, |el| {
                    el.child(zephium_ui::material::focus_ring(
                        size::control_m() / 2.,
                        &cx.look(),
                    ))
                })
                .child(
                    Button::new(name, words)
                        .kind(if says {
                            ButtonKind::Main
                        } else {
                            ButtonKind::Bare
                        })
                        .on_press(move |w, cx| press(w, cx)),
                )
        };
        let content = div()
            .flex()
            .flex_col()
            .gap(space::s12())
            .p(space::s16())
            .rounded(radius::groove())
            .bg(look.fill.quiet)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(space::s4())
                    .child(
                        div()
                            .step(text::title())
                            .text_color(look.ink.primary)
                            .child("Should Zephium paste for you?"),
                    )
                    .child(
                        div()
                            .step(text::body())
                            .text_color(look.ink.secondary)
                            .child("It would press ⌘V in the app you came from, only when you choose something here. macOS lets it do that once you allow it under Accessibility. Without it, what you choose is copied and you paste it yourself."),
                    ),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(space::s8())
                    .child(answer(self, "paste-no", "I’ll paste it myself", false, cx))
                    .child(answer(self, "paste-yes", "Let it paste", true, cx)),
            )
            .into_any_element();
        Some(self.only(content, cx))
    }

    pub(super) fn answer_paste(
        &mut self,
        yes: bool,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        let now = cx.background_executor().now();
        if self
            .pastes
            .as_ref()
            .is_some_and(|asked| now - asked.since >= NEW)
        {
            self.may_paste(yes, window, cx);
        }
    }

    /// What is likely done with what was just copied, by its number.
    pub(super) fn just_does(&self) -> &'static [&'static str] {
        let Some(entry) = self.just_entry() else {
            return &[];
        };
        match entry.kind {
            Kind::Link => &["Open", "Keep for later"],
            Kind::Text if entry.many == 1 && entry.head.chars().count() <= SHORT => {
                &["Search", "Task"]
            }
            Kind::Text | Kind::Code | Kind::Table => &["Ask", "Note"],
            _ => &[],
        }
    }

    fn just_entry(&self) -> Option<&Entry> {
        self.entry(self.copied.just??)
    }

    /// How many places the keys can go to there.
    pub(super) fn justs(&self) -> usize {
        self.just_entry().map_or(0, |_| 1 + self.just_does().len())
    }

    pub(super) fn do_just(&mut self, i: usize, window: &mut gpui::Window, cx: &mut Context<Self>) {
        let Some(entry) = self.just_entry().cloned() else {
            return;
        };
        let Some(does) = i.checked_sub(1).and_then(|i| self.just_does().get(i)) else {
            return self.open_copied(Some(entry.id), window, cx);
        };
        let url = || entry.head.trim().to_owned();
        match *does {
            "Open" => self.deed(Deed::Go(What::Page(url())), window, cx),
            "Keep for later" => self.deed(Deed::Behind(url()), window, cx),
            "Search" => {
                let words = url();
                if let Some(web) = self.around.reader().and_then(|r| r.web(&words)) {
                    self.deed(Deed::Go(What::Search { url: web, words }), window, cx);
                }
            }
            "Task" => self.words_of(entry.id, Deed::Task, window, cx),
            "Note" => self.words_of(entry.id, Deed::Note, window, cx),
            _ => self.words_of(entry.id, Deed::Ask, window, cx),
        }
    }

    /// What was copied a moment ago. Its place is there from the first frame,
    /// so nothing below it moves when it was read.
    pub(super) fn just(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.copied.just?;
        let look = cx.look();
        let row = div()
            .id("launcher-just")
            .flex()
            .flex_none()
            .items_center()
            .gap(space::s12())
            .h(size::control_l() + space::s8())
            .pl(space::s12())
            .pr(space::s8())
            .rounded(radius::groove())
            .bg(look.fill.quiet);
        let Some(entry) = self.just_entry().cloned() else {
            return Some(row.into_any_element());
        };
        let chosen = match self.at {
            At::Just(i) => Some(i),
            _ => None,
        };
        let mark = self.piece_mark(entry.id, size::control_s(), cx);
        let name = self.name_of(&entry);
        let buttons: Vec<_> = self
            .just_does()
            .iter()
            .enumerate()
            .map(|(i, words)| {
                let press = self.press(cx, move |this, window, cx| {
                    this.do_just(i + 1, window, cx);
                });
                div()
                    .relative()
                    .when(chosen == Some(i + 1), |el| {
                        el.child(zephium_ui::material::focus_ring(
                            size::control_s() / 2.,
                            &look,
                        ))
                    })
                    .child(
                        Button::new(("just", i), *words)
                            .size(ButtonSize::Small)
                            .kind(ButtonKind::Bare)
                            .on_press(move |w, cx| press(w, cx)),
                    )
            })
            .collect();
        let open = self.press(cx, |this, window, cx| this.do_just(0, window, cx));
        Some(
            row.when(chosen == Some(0), |el| el.bg(look.fill.slip))
                .child(
                    div()
                        .id("launcher-just-words")
                        .flex()
                        .flex_1()
                        .min_w_0()
                        .items_center()
                        .gap(space::s12())
                        .on_click(move |_, w, cx| open(w, cx))
                        .child(div().flex_none().child(mark))
                        .child(
                            div()
                                .min_w_0()
                                .step(text::label())
                                .text_color(look.ink.primary)
                                .one_line()
                                .child(name),
                        )
                        .child(
                            div()
                                .flex_none()
                                .step(text::small())
                                .text_color(look.ink.tertiary)
                                .child("just copied"),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(space::s2())
                        .children(buttons),
                )
                .into_any_element(),
        )
    }
}

pub(crate) fn said_days(days: u16) -> String {
    match days {
        1 => "1 day".into(),
        days => format!("{days} days"),
    }
}
