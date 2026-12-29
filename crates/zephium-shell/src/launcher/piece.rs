//! What was copied, as it is drawn: the chosen thing itself large, the others
//! below it, and the few words before it is turned on.

use std::time::Duration;

use gpui::{
    div, img, uniform_list, AnyElement, Context, IntoElement, ParentElement, Rgba, SharedString,
    Styled, StyledImage as _,
};
use zephium_find::{Found, Thing, What};
use zephium_host::clipboard::{colour, Entry, Kind, Stand, ALWAYS, DAYS};
use zephium_system::clipboard::May;
use zephium_ui::material::edge_layer;
use zephium_ui::parts::launcher::{Choice, Do, Face, PieceLook, Row, Stage};
use zephium_ui::parts::{ButtonKind, Segment, Segmented, Typed as _};
use zephium_ui::sign::{Glyph, Sign};
use zephium_ui::tokens::{size, space, text, ActiveLook as _};

use super::copied::{own_title, when, SORTS};
use super::draw::keys;
use super::large::Does;
use super::{At, Launcher};
use crate::clips::Clips;

/// Files that are named, and rows of a table that are shown.
const FILES: usize = 12;
const ROWS: usize = 40;
/// A press that comes right after the question was meant for what lay there.
const NEW: Duration = Duration::from_millis(500);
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

fn is_written(kind: Kind) -> bool {
    matches!(kind, Kind::Text | Kind::Code | Kind::Table)
}

impl Launcher {
    /// What it is, at the beginning of its row.
    pub(super) fn piece_mark(&mut self, id: u64, cx: &mut Context<Self>) -> AnyElement {
        let look = cx.look();
        let side = size::launcher_lead();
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
                return self.mark(&page, cx);
            }
            Kind::Files => {
                if let Some(path) = entry.head.lines().next() {
                    let file = Found::from(&Thing::new(What::File(path.to_owned()), "", 0.));
                    return self.mark(&file, cx);
                }
            }
            _ => {}
        }
        Glyph::new(sign(entry.kind))
            .size(size::icon_m())
            .color(look.ink.secondary)
            .into_any_element()
    }

    /// It among other things.
    pub(super) fn piece_row(&self, id: u64) -> Option<Found> {
        self.entry(id)?;
        let row = Thing::new(What::Copied(id), self.name_of(id), 0.);
        Some(Found::from(&row.detail("Just copied")))
    }

    /// One of the list. A press shows it large, two paste it.
    fn kept(&mut self, i: usize, cx: &mut Context<Self>) -> Option<Row> {
        let look = cx.look();
        let row = self.rows.get(i)?;
        let (What::Copied(id), name) = (row.what.clone(), row.name.clone()) else {
            return None;
        };
        let from = row.detail.clone();
        let entry = self.entry(id)?;
        let (pinned, at) = (entry.pinned, entry.at);
        let taken = self.taken().iter().position(|taken| *taken == id);
        let end = match taken {
            Some(n) => div()
                .flex()
                .items_center()
                .justify_center()
                .size(size::badge())
                .rounded_full()
                .bg(look.ink.primary)
                .text_color(look.tone.material)
                .step(text::small())
                .figures()
                .child((n + 1).to_string()),
            None => div()
                .flex()
                .items_center()
                .gap(space::s6())
                .children(pinned.then(|| {
                    Glyph::new(Sign::Pushpin)
                        .size(size::icon_s())
                        .color(look.ink.tertiary)
                }))
                .child(when(at)),
        };
        let press = cx.weak_entity();
        let more = self.press(cx, move |this, window, cx| {
            this.at = At::Row(i);
            this.more(window, cx);
        });
        let from = match from {
            from if from.is_empty() || name.ends_with(&from) => from,
            from => format!("from {from}"),
        };
        Some(
            Row::new(("copied", i), name)
                .about(from)
                .lead(self.piece_mark(id, cx))
                .end(Some(end.into_any_element()))
                .keys(self.nth(i + 1))
                .chosen(self.at == At::Row(i))
                .on_more(more)
                .on_press(move |click, window, cx| {
                    let twice = click.click_count() > 1;
                    let _ = press.update(cx, |this, cx| {
                        this.at = At::Row(i);
                        if twice {
                            this.paste(id, false, window, cx);
                        }
                        cx.notify();
                    });
                }),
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
                PieceLook::Colour(paint(entry).unwrap_or_default().into())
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
                PieceLook::Words([SharedString::default(), words(), SharedString::default()])
            }
            Kind::Files => {
                let paths: Vec<String> = entry.head.lines().map(Into::into).collect();
                let files = paths.iter().take(FILES).map(|path| {
                    let file = Thing::new(What::File(path.clone()), "", 0.);
                    let name = path.rsplit(['/', '\\']).next().unwrap_or(path).to_owned();
                    let mark = self.mark(&Found::from(&file), cx);
                    (mark, name.into())
                });
                PieceLook::Files(files.collect())
            }
            Kind::Secret => {
                let level = self.copied.level.as_ref();
                if let Some((_, Some(words))) = level.and_then(|level| level.shown.clone()) {
                    return PieceLook::Code(words);
                }
                PieceLook::Secret
            }
        }
    }

    /// What it is, in a word or two.
    fn called(&self, entry: &Entry) -> String {
        match entry.kind {
            Kind::Link => self.name_of(entry.id),
            Kind::Colour => entry.head.trim().to_owned(),
            Kind::Picture if entry.shot => "Screenshot".into(),
            Kind::Picture => "Picture".into(),
            Kind::Files if entry.many > 1 => many(entry.many as usize, "file"),
            Kind::Files => self.name_of(entry.id),
            Kind::Table => "Table".into(),
            Kind::Secret => "A secret".into(),
            Kind::Text => "Text".into(),
            Kind::Code => "Code".into(),
        }
    }

    fn came_from(&self, entry: &Entry) -> Option<String> {
        match (&entry.page, &entry.app) {
            _ if entry.shot => None,
            _ if entry.far => Some("Another device".to_owned()),
            (Some((url, title)), _) if title.is_empty() => zephium_find::pages::address(url),
            (Some((url, title)), _) => Some(own_title(url, title)),
            (None, Some((_, name))) => Some(name.clone()),
            (None, None) => None,
        }
    }

    /// What isn't seen on it, where it is from, and when, as far as there is
    /// room.
    fn origin(&self, entry: &Entry) -> Vec<SharedString> {
        let mut lines = Vec::new();
        lines.extend(entry.until.map(|until| format!("Gone in {}", left(until))));
        match entry.kind {
            Kind::Link => lines.extend(zephium_find::pages::address(entry.head.trim())),
            Kind::Colour => lines.extend(self.ways(entry.id).pop()),
            Kind::Secret => lines.push(match entry.head.as_str() {
                "" => "It is written nowhere.".to_owned(),
                site => format!("A link to {site} with a secret in it. It is written nowhere."),
            }),
            _ => {}
        }
        lines.extend(self.came_from(entry).filter(|_| !is_written(entry.kind)));
        lines.push(when(entry.at));
        lines.truncate(2);
        lines.into_iter().map(SharedString::from).collect()
    }

    /// One of them as it stands large.
    pub(super) fn large_piece(&mut self, id: u64, cx: &mut Context<Self>) -> Stage {
        let Some(entry) = self.entry(id).cloned() else {
            return Stage::default();
        };
        // What is written is read beside: it is called by where it is from.
        let from = self.came_from(&entry).filter(|_| is_written(entry.kind));
        let title = from.unwrap_or_else(|| self.called(&entry));
        let face = if entry.kind == Kind::Link {
            let url = entry.head.trim().to_owned();
            let known = self.sources(|s| s.place(&url));
            let page = known.unwrap_or_else(|| {
                let page = Thing::new(What::Page(url.clone()), title.clone(), 0.);
                Found {
                    url: Some(url),
                    ..Found::from(&page)
                }
            });
            self.page_face(&page, cx)
        } else {
            Face::Piece(self.piece_look(&entry, cx), self.copied.reading.clone())
        };
        Stage {
            face: Some(face),
            title: title.into(),
            lines: self.origin(&entry),
            held: self.held,
            ..Stage::default()
        }
    }

    /// What can be done with it.
    pub(super) fn piece_deeds(&self, id: u64, found: &Found, cx: &Context<Self>) -> Does {
        use zephium_find::doing::Doing;
        let Some(entry) = self.entry(id) else {
            return Does::default();
        };
        let taken = self.taken().len();
        let name = match taken {
            0 | 1 => "Paste".to_owned(),
            many => format!("Paste {many}"),
        };
        let main = Do {
            kind: ButtonKind::Main,
            ..self.deed_for("do-main", name, "↩", cx, move |this, window, cx| {
                this.paste(id, false, window, cx);
            })
        };
        let secret = |name: &'static str, words: &'static str, doing: Doing| {
            self.deed_for(name, words, "", cx, move |this, window, cx| {
                this.with_piece(id, doing.clone(), window, cx);
            })
        };
        let mut does = vec![main];
        if entry.kind == Kind::Secret {
            does.push(secret("piece-show", "Show", Doing::Show));
            does.push(secret("piece-keep", "Keep", Doing::Keep));
        } else if entry.kind == Kind::Link {
            let (keys, does_it) = (keys("⌘O", "Ctrl O"), "piece-open");
            does.push(
                self.deed_for(does_it, "Open it", keys, cx, move |this, window, cx| {
                    this.follow(id, window, cx);
                }),
            );
        } else if entry.dressed {
            let name = "Without its style";
            let keys = keys("⇧↩", "Shift ↩");
            does.push(
                self.deed_for("piece-plain", name, keys, cx, move |this, window, cx| {
                    this.paste(id, true, window, cx);
                }),
            );
        } else if entry.page.is_some() {
            let name = if entry.spot.is_some() {
                "Back to the place"
            } else {
                "Back to the page"
            };
            let keys = keys("⌘B", "Ctrl B");
            does.push(
                self.deed_for("piece-back", name, keys, cx, move |this, window, cx| {
                    this.back_there(id, window, cx);
                }),
            );
        }
        let mut more = Vec::with_capacity(2);
        if self.copied.level.is_some() {
            let is_taken = self.taken().contains(&id);
            let name = if is_taken {
                "Leave it out"
            } else {
                "Take it with others"
            };
            let sign = if is_taken { Sign::Tick } else { Sign::Add };
            let take = self.deed_for(
                "piece-take",
                name,
                keys("⌘↩", "Ctrl ↩"),
                cx,
                |this, _, cx| this.take(cx),
            );
            more.push((sign, take));
        }
        more.extend(self.more_deed(found, cx));
        (does, more)
    }

    /// All that was copied, or why there is none.
    pub(super) fn copied_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        if !self.keeps_copies(cx) {
            return self.begins(cx);
        }
        let Some(found) = self.chosen().or(self.rows.first()).cloned() else {
            return self.nothing(self.none_fits(cx).unwrap_or_default());
        };
        let mut stage = self.large(&found, cx);
        (stage.does, stage.more) = self.does_for(&found, cx);
        let list = uniform_list(
            "copied-list",
            self.rows.len(),
            cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                // One row alone is only asked for to measure it.
                if range.len() > 1 {
                    let ids = this.rows.get(range.clone()).unwrap_or_default();
                    let ids = ids.iter().filter_map(|row| match row.what {
                        What::Copied(id) => Some(id),
                        _ => None,
                    });
                    let ids: Vec<_> = ids.collect();
                    this.copied.seen(&ids);
                }
                range.filter_map(|i| this.kept(i, cx)).collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.copied.list)
        .size_full();
        let list = div().flex_1().min_h_0().pb(space::s8()).child(list);
        self.page(stage, list.into_any_element())
    }

    /// A question or a beginning: only its words, and what can be answered.
    fn alone(&self, sign: Sign, stage: Stage, cx: &Context<Self>) -> AnyElement {
        let stage = Stage {
            lead: Some(self.sign_lead(sign, cx)),
            held: self.held,
            ..stage
        };
        self.page(stage, div().into_any_element())
    }

    /// One plain sentence and the days, before anything is kept.
    fn begins(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Some(clips) = Clips::of(cx) else {
            return self.nothing("This copy of Zephium doesn’t keep what you copy.");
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
                "Zephium keeps it encrypted on this computer until you quit.".to_owned(),
                "Turn on",
            ),
            Stand::Off => (
                "Find again what you copied",
                format!(
                    "Zephium keeps it encrypted on this computer {}.",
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
            Segmented::new("copied-days", "Keep it for", segments, self.copied.days)
                .on_change(move |i, _, cx| {
                    let _ = choose.update(cx, |this, cx| {
                        this.copied.days = i;
                        cx.notify();
                    });
                })
                .into_any_element()
        });
        let mut lines = vec![about.into()];
        if stand == Stand::Off {
            let asks = cfg!(target_os = "macos") && may == May::AskFirst;
            lines.push(if asks {
                format!("{NEVER} macOS may ask you then whether Zephium may read what you copy.")
                    .into()
            } else {
                NEVER.into()
            });
        }
        let on = Do {
            kind: ButtonKind::Main,
            ..self.deed_for("copied-on", does, "↩", cx, |this, window, cx| {
                this.turn_on_copied(window, cx);
            })
        };
        let stage = Stage {
            title: title.into(),
            lines,
            inside: choice,
            does: vec![on],
            ..Stage::default()
        };
        self.alone(Sign::Copy, stage, cx)
    }

    /// Whether Zephium may press the keys, in our words before the system's.
    pub(super) fn asks_paste(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let yes = self.pastes.as_ref()?.yes;
        let answer = |id: &'static str, words: &'static str, says: bool| Do {
            kind: if yes == says {
                ButtonKind::Main
            } else {
                ButtonKind::Soft
            },
            ..self.deed_for(id, words, "", cx, move |this, window, cx| {
                this.answer_paste(says, window, cx);
            })
        };
        let stage = Stage {
            title: "Should Zephium paste for you?".into(),
            lines: vec![
                "It would press ⌘V in the app you came from, only when you choose something here."
                    .into(),
                "macOS lets it do that once you allow it under Accessibility. Without it, what you choose is copied and you paste it yourself."
                    .into(),
            ],
            does: vec![
                answer("paste-no", "I’ll paste it myself", false),
                answer("paste-yes", "Let it paste", true),
            ],
            ..Stage::default()
        };
        Some(self.alone(Sign::Done, stage, cx))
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
}

pub(crate) fn said_days(days: u16) -> String {
    match days {
        ALWAYS => "Until I delete it".into(),
        1 => "1 day".into(),
        days => format!("{days} days"),
    }
}
