//! What was copied, as it is drawn: by day at the left, the chosen thing
//! itself beside it, and the few words before it is turned on.

use std::time::Duration;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, img, uniform_list, AnyElement, Context, InteractiveElement, IntoElement, ParentElement,
    Pixels, Rgba, SharedString, StatefulInteractiveElement as _, Styled, StyledImage as _,
};
use zephium_find::{Found, Thing, What};
use zephium_host::clipboard::{colour, Entry, Kind, Stand, ALWAYS, DAYS};
use zephium_system::clipboard::May;
use zephium_ui::material::edge_layer;
use zephium_ui::parts::field::under::{corner, pad};
use zephium_ui::parts::launcher::{
    act, Choice, Deed as Do, Kept, KeptDay, Origin, Piece, PieceLook,
};
use zephium_ui::parts::{Button, ButtonKind, ButtonSize, Segment, Segmented, Typed as _};
use zephium_ui::sign::{Glyph, Sign};
use zephium_ui::tokens::{size, space, text, ActiveLook as _};

use super::copied::{own_title, when, Line, SORTS};
use super::draw::keys;
use super::{At, Deed, Launcher};
use crate::clips::Clips;

/// Files that are named, and rows of a table that are shown.
const FILES: usize = 12;
const ROWS: usize = 40;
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

/// "640 KB", "2.1 MB".
pub(crate) fn said_size(bytes: u64) -> String {
    const STEP: f64 = 1000.;
    let kilo = bytes as f64 / STEP;
    match kilo {
        k if k < 1. => format!("{bytes} bytes"),
        k if k < STEP => format!("{k:.0} KB"),
        k if k < STEP * STEP => format!("{:.1} MB", k / STEP),
        k => format!("{:.1} GB", k / STEP / STEP),
    }
}

fn many(n: usize, one: &str) -> String {
    match n {
        1 => format!("1 {one}"),
        n => format!("{n} {one}s"),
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
    pub(super) fn piece_end(&self, i: usize, id: u64, cx: &Context<Self>) -> Option<AnyElement> {
        if self.at == At::Row(i) {
            return Some(act("Paste".into(), cx).into_any_element());
        }
        Some(self.quiet(format!("Copied {}", ago(self.entry(id)?.at)), cx))
    }

    fn quiet(&self, words: String, cx: &Context<Self>) -> AnyElement {
        div()
            .step(text::small())
            .figures()
            .text_color(cx.look().ink.tertiary)
            .child(words)
            .into_any_element()
    }

    /// One of the list at the left. A press chooses it, two paste it.
    fn kept(&mut self, i: usize, by_day: bool, cx: &mut Context<Self>) -> Option<AnyElement> {
        let look = cx.look();
        let row = self.rows.get(i)?;
        let (What::Copied(id), name) = (row.what.clone(), row.name.clone()) else {
            return None;
        };
        let entry = self.entry(id)?;
        let (pinned, at) = (entry.pinned, entry.at);
        let taken = self.taken().iter().position(|taken| *taken == id);
        let end = match taken {
            Some(n) => Some(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(size::badge())
                    .rounded_full()
                    .bg(look.ink.primary)
                    .text_color(look.tone.material)
                    .step(text::small())
                    .figures()
                    .child((n + 1).to_string())
                    .into_any_element(),
            ),
            None if pinned => Some(
                Glyph::new(Sign::Pushpin)
                    .size(size::icon_s())
                    .color(look.ink.tertiary)
                    .into_any_element(),
            ),
            // The day above the rows says it otherwise.
            None if !by_day => Some(self.quiet(when(at), cx)),
            None => None,
        };
        let press = cx.weak_entity();
        let more = self.press(cx, move |this, window, cx| {
            this.at = At::Row(i);
            this.more(window, cx);
        });
        Some(
            div()
                .w_full()
                .child(Kept {
                    id: ("copied", i).into(),
                    name: name.into(),
                    mark: self.piece_mark(id, size::control_s(), cx),
                    end,
                    chosen: self.at == At::Row(i),
                    over: false,
                })
                .id(("copied-row", i))
                .on_mouse_down(gpui::MouseButton::Right, move |_, w, cx| more(w, cx))
                .on_click(move |click, window, cx| {
                    let twice = click.click_count() > 1;
                    let _ = press.update(cx, |this, cx| {
                        this.at = At::Row(i);
                        if twice {
                            this.paste(id, false, window, cx);
                        }
                        cx.notify();
                    });
                })
                .into_any_element(),
        )
    }

    /// The kinds, at the end of the line.
    pub(super) fn choices_of_kind(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let level = self.copied.level.as_ref()?;
        let sorts = self.sorts();
        let asks = self.with.is_some() || self.pastes.is_some();
        if asks || sorts.len() < 2 || !self.keeps_copies(cx) {
            return None;
        }
        let choices = sorts.into_iter().map(|sort| {
            let (name, sign, _) = SORTS[sort];
            let on = level.sort == Some(sort);
            Choice {
                id: ("copied-sort", sort).into(),
                name: name.into(),
                sign,
                on,
                press: self.press(cx, move |this, _, cx| {
                    this.only_sort((!on).then_some(sort));
                    cx.notify();
                }),
            }
        });
        // It grows into the line, so none of them moves.
        let name = level.sort.map(|sort| {
            div()
                .pr(space::s6())
                .step(text::small())
                .text_color(cx.look().ink.secondary)
                .child(SORTS[sort].0)
        });
        let row = div().flex().items_center().gap(space::s2());
        Some(row.children(name).children(choices).into_any_element())
    }

    /// The chosen one itself.
    fn piece_look(&mut self, entry: &Entry, cx: &mut Context<Self>) -> PieceLook {
        let id = entry.id;
        let whole = self.whole_of(entry, cx);
        let words = || SharedString::from(whole.trim_end().to_owned());
        match entry.kind {
            Kind::Colour if paint(entry).is_some() => {
                let other = self.ways(id).pop().unwrap_or_default();
                let colour = paint(entry).unwrap_or_default();
                PieceLook::Colour(colour.into(), words(), other.into())
            }
            Kind::Text | Kind::Colour => PieceLook::Words(match &entry.spot {
                // Where it stood says more than the words alone.
                Some(spot) if entry.is_short() => {
                    let before = match spot.before.trim_start() {
                        "" => String::new(),
                        before => format!("… {before}"),
                    };
                    let after = match spot.after.trim_end() {
                        "" => String::new(),
                        after => format!("{after} …"),
                    };
                    [before.into(), words(), after.into()]
                }
                _ => [SharedString::default(), words(), SharedString::default()],
            }),
            Kind::Code => PieceLook::Code(words()),
            Kind::Table => {
                let rows = whole.lines().filter(|line| !line.trim().is_empty());
                let cells = |row: &str| {
                    let cells = row.split('\t').map(|cell| cell.trim().to_owned().into());
                    cells.collect()
                };
                PieceLook::Table(rows.take(ROWS).map(cells).collect())
            }
            Kind::Picture => {
                PieceLook::Picture(self.picture_of(id, true, cx), entry.sides.unwrap_or([1, 1]))
            }
            Kind::Link => {
                let url = entry.head.trim().to_owned();
                let known = self.sources(|s| s.place(&url));
                let picture = known.and_then(|page| self.seen(&page, cx));
                let title = self.title_of(entry);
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
            Kind::Secret => {
                let level = self.copied.level.as_ref();
                if let Some((_, Some(words))) = level.and_then(|level| level.shown.clone()) {
                    return PieceLook::Code(words);
                }
                let what = match entry.head.as_str() {
                    "" => "It looks like a secret".to_owned(),
                    site => format!("A link to {site} with a secret in it"),
                };
                PieceLook::Secret(
                    format!("{what}, so it is written nowhere.").into(),
                    vec![
                        self.piece_button("piece-show", "Show", id, cx),
                        self.piece_button("piece-keep", "Keep", id, cx),
                    ],
                )
            }
        }
    }

    /// Where it is from, when, and how much it is. Each of it once.
    fn origin(&mut self, entry: &Entry, cx: &mut Context<Self>) -> Origin {
        let look = cx.look();
        let id = entry.id;
        let side = size::control_s();
        let sign = |sign| {
            Glyph::new(sign)
                .size(size::icon_l())
                .color(look.ink.secondary)
                .into_any_element()
        };
        let mut facts = Vec::with_capacity(4);
        // Said last: there is the least room for it, and its icon says it too.
        let mut site = None;
        let (mark, name) = match (&entry.page, &entry.app) {
            _ if entry.shot => (sign(Sign::Crop), "Screenshot".to_owned()),
            _ if entry.far => (sign(Sign::Monitor), "Another device".to_owned()),
            (Some((url, title)), _) => {
                let mut page = Found::from(&Thing::new(What::Page(String::new()), "", 0.));
                page.url = Some(url.clone());
                let address = zephium_find::pages::address(url).unwrap_or_default();
                let name = if title.is_empty() {
                    address
                } else {
                    site = address.split('/').next().map(str::to_owned);
                    own_title(url, title)
                };
                (self.mark(&page, side, cx), name)
            }
            (None, Some((app, name))) => {
                let icon = self.icon(&What::App(app.clone()), cx);
                let mark = match icon {
                    Some(icon) => img(icon).flex_none().size(side).into_any_element(),
                    None => sign(Sign::Monitor),
                };
                (mark, name.clone())
            }
            (None, None) => (sign(Sign::Copy), "Copied".to_owned()),
        };
        facts.push(match entry.until {
            Some(until) => format!("gone in {}", left(until)),
            None => ago(entry.at),
        });
        facts.extend(match entry.kind {
            Kind::Picture => entry.sides.map(|[wide, high]| format!("{wide} × {high}")),
            Kind::Text | Kind::Code if entry.many > 1 => Some(many(entry.many as usize, "line")),
            Kind::Text if entry.is_short() => {
                let words = entry.head.split_whitespace().count();
                (words > 1).then(|| many(words, "word"))
            }
            Kind::Table => Some(many(entry.many as usize, "row")),
            _ => None,
        });
        if entry.kind == Kind::Picture {
            facts.push(said_size(entry.size));
        }
        // Where three things are said already, its icon has to do for the site.
        facts.extend(site.filter(|_| facts.len() < 3));
        let back = match (&entry.kind, &entry.page) {
            (Kind::Link, _) => Some(("Open it", Sign::Outside, keys("⌘O", "Ctrl O"), false)),
            (_, Some(_)) if entry.spot.is_some() => {
                Some(("Back to the place", Sign::Back, keys("⌘B", "Ctrl B"), true))
            }
            (_, Some(_)) => Some(("Back to the page", Sign::Back, keys("⌘B", "Ctrl B"), true)),
            _ => None,
        };
        Origin {
            mark,
            name: name.into(),
            facts: facts.join("  ·  ").into(),
            back: back.map(|(name, sign, keys, back)| {
                Do {
                    id: "piece-back",
                    name: name.into(),
                    sign,
                    keys,
                    press: self.press(cx, move |this, window, cx| {
                        if back {
                            this.back_there(id, window, cx);
                        } else {
                            this.follow(id, window, cx);
                        }
                    }),
                }
                .into_any_element()
            }),
        }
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

    /// All that was copied, or why there is none.
    pub(super) fn copied_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        if !self.keeps_copies(cx) {
            return self.begins(cx);
        }
        let chosen = match self.chosen().map(|found| &found.what) {
            Some(What::Copied(id)) => self.entry(*id).cloned(),
            _ => None,
        };
        let Some(entry) = chosen else {
            return self.nothing(self.none_fits(cx).unwrap_or_default(), cx);
        };
        let lines = self.copied.level.as_ref().map(|level| level.lines.clone());
        let lines = std::rc::Rc::new(lines.unwrap_or_default());
        let by_day = matches!(lines.first(), Some(Line::Day(_)));
        let list = uniform_list(
            "copied-list",
            lines.len(),
            cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                let shown = lines.get(range).unwrap_or_default();
                // One line alone is only asked for to measure it.
                if shown.len() > 1 {
                    let ids = shown.iter().filter_map(|line| match line {
                        Line::Row(i) => match this.rows.get(*i)?.what {
                            What::Copied(id) => Some(id),
                            _ => None,
                        },
                        Line::Day(_) => None,
                    });
                    let ids: Vec<_> = ids.collect();
                    this.copied.seen(&ids);
                }
                let line = |line: &Line| match line {
                    Line::Day(day) => Some(KeptDay(day.clone()).into_any_element()),
                    Line::Row(i) => this.kept(*i, by_day, cx),
                };
                shown.iter().filter_map(line).collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.copied.list)
        .size_full()
        .pb(pad());
        // A day above the first row begins where the room does.
        let list = div()
            .h_full()
            .px(pad())
            .when(by_day, |el| el.mt(-space::s12()))
            .child(list);
        self.beside(list, &entry, cx)
    }

    /// What can be done with one of them, and the thing itself stays where it
    /// was.
    pub(super) fn copied_with(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let with = self.with.as_ref().filter(|_| self.copied.level.is_some())?;
        let What::Copied(id) = with.of.what else {
            return None;
        };
        let entry = self.entry(id)?.clone();
        let list = self.list(cx);
        Some(self.beside(list, &entry, cx))
    }

    fn beside(
        &mut self,
        list: impl IntoElement,
        entry: &Entry,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = self.piece_look(entry, cx);
        let origin = self.origin(entry, cx);
        div()
            .flex()
            .flex_1()
            .min_h_0()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .w(size::launcher_list())
                    .h_full()
                    .overflow_hidden()
                    .child(list),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .pr(pad())
                    .child(Piece {
                        look,
                        origin,
                        scroll: self.copied.reading.clone(),
                    }),
            )
            .into_any_element()
    }

    /// A quiet word in the middle of the room.
    pub(super) fn nothing(&self, words: &'static str, cx: &Context<Self>) -> AnyElement {
        div()
            .flex()
            .flex_1()
            .min_h_0()
            .items_center()
            .justify_center()
            .step(text::body())
            .text_color(cx.look().ink.tertiary)
            .child(words)
            .into_any_element()
    }

    /// A question or a beginning: one thing in the middle of the room.
    fn alone(
        &self,
        sign: Sign,
        title: &'static str,
        about: String,
        does: impl IntoElement,
        cx: &Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .items_center()
            .justify_center()
            .gap(space::s24())
            .child(
                Glyph::new(sign)
                    .size(size::control_m())
                    .color(look.ink.secondary),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(space::s6())
                    .max_w(size::launcher() * 0.62)
                    .text_center()
                    .child(
                        div()
                            .step(text::heading())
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
            .child(does)
            .into_any_element()
    }

    /// One plain sentence and the days, before anything is kept.
    fn begins(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let look = cx.look();
        let Some(clips) = Clips::of(cx) else {
            return self.nothing("This copy of Zephium doesn’t keep what you copy.", cx);
        };
        let days = DAYS[self.copied.days];
        let (stand, may) = (clips.stand(), clips.may());
        const NEVER: &str =
            "What an app marks as secret and what you copy in a private window is never kept.";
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
                format!("Zephium keeps it encrypted on this computer until you quit. {NEVER}"),
                "Turn on",
            ),
            Stand::Off => (
                "Find again what you copied",
                format!(
                    "Zephium keeps it encrypted on this computer {}. {NEVER}",
                    match days {
                        ALWAYS => "until you delete it".to_owned(),
                        days => format!("for {}", said_days(days)),
                    }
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
        let asks = cfg!(target_os = "macos") && stand == Stand::Off && may == May::AskFirst;
        let press = self.press(cx, |this, window, cx| this.turn_on_copied(window, cx));
        let does = div()
            .flex()
            .flex_col()
            .items_center()
            .gap(space::s16())
            .children(choice)
            .child(
                Button::new("copied-on", does)
                    .kind(ButtonKind::Main)
                    .on_press(move |w, cx| press(w, cx)),
            )
            .when(asks, |el| {
                el.child(
                    div()
                        .step(text::small())
                        .text_color(look.ink.tertiary)
                        .child("macOS may ask you then whether Zephium may read what you copy."),
                )
            });
        self.alone(Sign::Copy, title, about, does, cx)
    }

    /// Whether Zephium may press the keys, in our words before the system's.
    pub(super) fn asks_paste(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let yes = self.pastes.as_ref()?.yes;
        let answer = |name: &'static str, words: &'static str, says: bool| {
            let press = self.press(cx, move |this, window, cx| {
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
        let does = div()
            .flex()
            .gap(space::s8())
            .child(answer("paste-no", "I’ll paste it myself", false))
            .child(answer("paste-yes", "Let it paste", true));
        let about = "It would press ⌘V in the app you came from, only when you choose something here. macOS lets it do that once you allow it under Accessibility. Without it, what you choose is copied and you paste it yourself.";
        Some(self.alone(
            Sign::Done,
            "Should Zephium paste for you?",
            about.to_owned(),
            does,
            cx,
        ))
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
            .h(super::first::just_high())
            .pl(space::s12())
            .pr(space::s8())
            .rounded(corner())
            .bg(look.fill.quiet);
        let Some(entry) = self.just_entry().cloned() else {
            return Some(row.into_any_element());
        };
        let chosen = match self.at {
            At::Just(i) => Some(i),
            _ => None,
        };
        let mark = self.piece_mark(entry.id, size::control_s(), cx);
        let name = self.name_of(entry.id);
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
        ALWAYS => "Until I delete it".into(),
        1 => "1 day".into(),
        days => format!("{days} days"),
    }
}
