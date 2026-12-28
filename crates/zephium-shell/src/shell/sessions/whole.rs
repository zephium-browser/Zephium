//! A piece of work opened in full: the talk at the left, and what came of it
//! at the right.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{list, ListAlignment, ListState, Pixels, RenderImage};
use zephium_ui::material::{Lit as _, Reach, Relief};
use zephium_ui::parts::answer::{self as look, Scale};
use zephium_ui::parts::session::{Counts, DiffKind, DiffLine, DiffLines, Head};
use zephium_ui::parts::{Button, ButtonKind, ButtonSize, Segment, Segmented, Typed as _};
use zephium_ui::sign::{Glyph, Sign};
use zephium_ui::tokens::{radius, size, space, text, Depth, Look};

use super::layer::{SessionIntent, SessionLayer};
use super::model::File;
use super::words::fading;
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::shell) enum Stage {
    Page,
    Changes,
}

/// One row of the changes.
#[derive(Clone)]
enum Row {
    File(usize),
    Line(usize, usize),
    Foot,
}

/// What a file changed, read once for as long as it stays the same.
struct Read {
    long: usize,
    lines: Rc<Vec<DiffLine>>,
    widest: usize,
}

pub(in crate::shell) struct Whole {
    pub card: CardId,
    pub stage: Stage,
    talk: gpui::ScrollHandle,
    show: ListState,
    rows: Rc<Vec<Row>>,
    read: HashMap<SharedString, Read>,
    /// How far the lines are moved to the left.
    across: f32,
    /// The changes are one stop for the keys, and the arrows go row by row.
    held: std::cell::OnceCell<gpui::FocusHandle>,
    cursor: Option<usize>,
    /// The files whose lines are folded, or unfolded where they are long.
    turned: HashSet<SharedString>,
    /// The newest words are kept in view, as long as one reads at the foot.
    pub follows: bool,
    /// The file to go to, once it is laid out.
    reach: Option<usize>,
    /// What was done between two things it said, shown one by one.
    opened: HashSet<u64>,
    /// So many of the last things that were said and done are shown.
    most: usize,
    /// Where a live page belongs, in the window.
    pub place: Rc<Cell<Option<gpui::Bounds<Pixels>>>>,
}

/// How many things are shown of a long talk, and how many more each time.
const SOME: usize = 60;
/// Longer files begin folded.
const LONG: usize = 400;
/// About as wide as one letter of a changed line.
const LETTER: f32 = 7.3;
/// So many rows a page of them is.
const PAGE: isize = 20;

impl Whole {
    pub fn new(card: CardId, stage: Stage) -> Self {
        Self {
            card,
            stage,
            talk: gpui::ScrollHandle::new(),
            show: ListState::new(0, ListAlignment::Top, zephium_ui::tokens::size::ask()),
            rows: Rc::default(),
            read: HashMap::new(),
            across: 0.,
            held: std::cell::OnceCell::new(),
            cursor: None,
            turned: HashSet::new(),
            follows: true,
            reach: None,
            opened: HashSet::new(),
            most: SOME,
            place: Rc::default(),
        }
    }

    /// The row the keys are at: where they were left, or the one at the top.
    fn at(&self) -> usize {
        let from = self
            .cursor
            .unwrap_or_else(|| self.show.logical_scroll_top().item_ix)
            .min(self.rows.len().saturating_sub(1));
        match self.rows.get(from) {
            Some(Row::Foot) => from.saturating_sub(1),
            _ => from,
        }
    }

    /// So many rows on, past the room between files.
    fn on(&self, by: isize) -> usize {
        let mut at = self.at();
        let mut left = by.unsigned_abs();
        let mut next = at;
        while left > 0 {
            next = match next.checked_add_signed(by.signum()) {
                Some(next) if next < self.rows.len() => next,
                _ => break,
            };
            if !matches!(self.rows[next], Row::Foot) {
                at = next;
                left -= 1;
            }
        }
        at
    }

    /// Moves the lines sideways, as far as the longest of them goes.
    fn slide(&mut self, by: f32) {
        let widest = self.read.values().map(|r| r.widest).max().unwrap_or(0);
        let most = (widest as f32 * LETTER - 240.).max(0.);
        self.across = (self.across + by).clamp(0., most);
    }

    pub fn unfold(&mut self, first: u64) {
        // What is under it moves down, and the eye stays where it is.
        self.follows = false;
        if !self.opened.remove(&first) {
            self.opened.insert(first);
        }
    }

    pub fn reach(&mut self, n: usize) {
        self.stage = Stage::Changes;
        self.reach = Some(n);
    }

    fn shut(&self, file: &File) -> bool {
        let long = self
            .read
            .get(&file.path)
            .is_some_and(|r| r.lines.len() > LONG);
        long != self.turned.contains(&file.path)
    }

    /// Reads what is new and lays out the rows again where they changed.
    fn lay(&mut self, files: &[File]) {
        let mut new = false;
        for file in files {
            let known = self.read.get(&file.path);
            if known.is_none_or(|r| r.long != file.diff.len()) {
                let lines = super::diff::read(&file.diff);
                let widest = lines.iter().map(|l| l.words.len()).max().unwrap_or(0);
                self.read.insert(
                    file.path.clone(),
                    Read {
                        long: file.diff.len(),
                        lines: Rc::new(lines),
                        widest,
                    },
                );
                new = true;
            }
        }
        if !new && !self.rows.is_empty() {
            return;
        }
        self.set_rows(files);
    }

    fn set_rows(&mut self, files: &[File]) {
        let mut rows = vec![];
        for (i, file) in files.iter().enumerate() {
            rows.push(Row::File(i));
            if let Some(read) = self.read.get(&file.path).filter(|_| !self.shut(file)) {
                rows.extend((0..read.lines.len()).map(|j| Row::Line(i, j)));
                rows.push(Row::Foot);
            }
        }
        // Whoever reads stays where they read.
        let top = self.show.logical_scroll_top();
        self.show.reset(rows.len());
        self.show.scroll_to(top);
        self.rows = Rc::new(rows);
    }
}

/// How much of the room the talk takes, and the least and most of it.
pub(super) fn talk(room: f32) -> f32 {
    (room * 0.42).clamp(360., 620.)
}

impl SessionLayer {
    pub(super) fn draw_whole(
        &mut self,
        whole: &mut Whole,
        view: Rect,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let s = Scale(1.);
        let mut works = std::mem::take(&mut self.works);
        let Some(work) = works.iter_mut().find(|w| w.card == whole.card) else {
            self.works = works;
            return div().into_any_element();
        };
        let card = work.card;
        let page = self.page(s, cx);
        let head = Head {
            whole: true,
            maker: work.maker,
            state: work.mark(self.turning),
            title: work.title.clone(),
            free: work.free(),
            about: work.about(true),
            end: None,
            scale: s,
        };
        let mut told = self.told(work, &page, &whole.opened, cx);
        let hidden = told.len().saturating_sub(whole.most);
        told.drain(..hidden);
        let trouble = self.trouble(work, s, cx);
        told.extend(self.after(work, cx).filter(|_| trouble.is_none()));
        told.extend(self.next(work, s, cx));
        let wide = talk(view.size.x);
        let files = work.files();
        let undone = !work.undone.is_empty();
        let served_by = work.page;
        let served = served_by.is_some();
        let serves = work.serves.is_some();
        self.works = works;
        whole.lay(&files);
        if whole.follows {
            whole.talk.scroll_to_bottom();
        }
        let foot = self.foot.max(size::control_m() * 3.) + space::s24();
        let earlier = (hidden > 0).then(|| {
            let layer = cx.weak_entity();
            div().child(
                Button::new("session-earlier", "Show what came before")
                    .kind(ButtonKind::Bare)
                    .size(ButtonSize::Small)
                    .on_press(move |_, cx| {
                        let _ = layer.update(cx, |this, cx| {
                            if let Some(whole) = &mut this.whole {
                                whole.most += SOME;
                                whole.follows = false;
                            }
                            cx.notify();
                        });
                    }),
            )
        });
        let said = div()
            .flex()
            .flex_col()
            .flex_none()
            .h_full()
            .w(px(wide))
            .pl(space::s32())
            .pr(space::s24())
            .child(div().flex_none().pb(space::s16()).child(head))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .id("session-talk")
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&whole.talk)
                            .on_scroll(cx.listener(|this, e, _, cx| this.read_on(e, cx)))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(space::s16())
                                    .pt(space::s8())
                                    // The field stands over the last of it.
                                    .pb(foot)
                                    .children(earlier)
                                    .children(told)
                                    .children(trouble),
                            ),
                    )
                    .child(fading(space::s16(), &look, true)),
            );
        let bar = self.stages(whole, files.len(), served_by, serves, cx);
        let inside = match whole.stage {
            Stage::Changes if files.is_empty() && undone => nothing(
                "What it changed was taken back. The files are as they were before.",
                &look,
            ),
            Stage::Changes if files.is_empty() => nothing(
                "It has changed nothing yet. What it writes shows up here, line by line.",
                &look,
            ),
            Stage::Changes => self.lines(whole, files, &look, cx),
            Stage::Page => self.shows_page(whole, card, served, serves, &look, cx),
        };
        // The page itself lies below, so the ground is left out where it is.
        let open = served && whole.stage == Stage::Page && self.address.there;
        let ground = || div().absolute().bg(look.tone.well).occlude();
        let around = open.then(|| {
            let edge = space::s16();
            [
                ground()
                    .top_0()
                    .left_0()
                    .right_0()
                    .h(super::super::head::bar()),
                ground().bottom_0().left_0().right_0().h(edge),
                ground().top_0().bottom_0().right_0().w(edge),
                ground().top_0().bottom_0().left_0().w(px(wide)),
            ]
        });
        let bar = bar.when(open, |el| el.relative().bg(look.tone.well).occlude());
        let stage = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .h_full()
            .pr(space::s16())
            .pb(space::s16())
            .child(bar)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .when(!open, |el| {
                        el.bg(look.tone.raised).shadow(look.shadow(Depth::Card))
                    })
                    .overflow_hidden()
                    .child(inside)
                    .lit(radius::card(), look.edge(Relief::Raised, Reach::Panel)),
            );
        div()
            .id("session-whole")
            .when(!open, |el| el.occlude().bg(look.tone.well))
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .flex()
            .pt(super::super::head::bar())
            .children(around.into_iter().flatten())
            .child(said)
            .child(stage)
            .into_any_element()
    }

    /// Whoever goes up reads there in peace, and follows again at the foot.
    fn read_on(&mut self, e: &gpui::ScrollEvent, cx: &mut Context<Self>) {
        let up = e.delta.pixel_delta(text::body().line).y > px(0.);
        let Some(whole) = &mut self.whole else { return };
        let left = whole.talk.max_offset().y + whole.talk.offset().y;
        whole.follows = !up && left < space::s24();
        cx.notify();
    }

    fn stages(
        &self,
        whole: &Whole,
        files: usize,
        page: Option<CardId>,
        serves: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let layer = cx.weak_entity();
        let at = usize::from(whole.stage == Stage::Page);
        let name = match files {
            0 => "Changes".into(),
            n => format!("Changes {n}"),
        };
        let choice = Segmented::new(
            "session-stage",
            "What to look at",
            vec![
                Segment::new(name).sign(Sign::Rename),
                Segment::new("Page").sign(Sign::Page),
            ],
            at,
        )
        .on_change(move |n, _, cx| {
            let _ = layer.update(cx, |this, cx| {
                if let Some(whole) = &mut this.whole {
                    whole.stage = if n == 1 { Stage::Page } else { Stage::Changes };
                    cx.emit(SessionIntent::Staged);
                    cx.notify();
                }
            });
        });
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(space::s8())
            .h(size::control_l() + space::s12())
            .pb(space::s12())
            .when(files > 0 || page.is_some() || serves, |el| el.child(choice))
            .children(page.filter(|_| whole.stage == Stage::Page).map(|page| {
                let again = self.tells(move || SessionIntent::Reload(page), cx);
                let find = self.tells(move || SessionIntent::Find(page), cx);
                let (sign, name) = match self.address.loading {
                    true => (Sign::Close, "Stop loading"),
                    false => (Sign::Reload, "Reload"),
                };
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap(space::s4())
                    .child(
                        Button::icon("session-reload", sign, name)
                            .size(ButtonSize::Small)
                            .on_press(move |w, cx| again(w, cx)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .step(text::small())
                            .text_color(cx.look().ink.secondary)
                            .child(self.address.words.clone()),
                    )
                    .child(
                        Button::new("session-find", "On the canvas")
                            .sign(Sign::Canvas)
                            .size(ButtonSize::Small)
                            .on_press(move |w, cx| find(w, cx)),
                    )
            }))
    }

    /// The page it serves. The living page lies over its picture.
    fn shows_page(
        &self,
        whole: &Whole,
        card: CardId,
        served: bool,
        serves: bool,
        look: &Look,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let failed = self
            .work(card)
            .and_then(|w| w.page)
            .filter(|_| served && self.address.failed);
        if let Some(page) = failed {
            let again = self.tells(move || SessionIntent::Reload(page), cx);
            return div()
                .size_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(space::s12())
                .child(
                    div()
                        .step(text::body())
                        .text_color(look.ink.secondary)
                        .child(format!("Nothing answers at {}", self.address.words)),
                )
                .child(
                    Button::new("session-page-again", "Try again")
                        .sign(Sign::Reload)
                        .on_press(move |w, cx| again(w, cx)),
                )
                .into_any_element();
        }
        if served {
            let place = whole.place.clone();
            let layer = cx.weak_entity();
            return div()
                .relative()
                .size_full()
                .overflow_hidden()
                .children(self.picture.clone().filter(|_| !self.address.there).map(
                    |picture: Arc<RenderImage>| {
                        // From its top, as wide as it is here, like the page
                        // that comes in its place.
                        let size = picture.size(0);
                        let wide = place.get().map_or(px(0.), |at| at.size.width);
                        let high = wide * (size.height.0 as f32 / size.width.0.max(1) as f32);
                        gpui::img(picture).w(wide).h(high)
                    },
                ))
                .child(
                    gpui::canvas(
                        move |bounds, _, cx| {
                            if place.replace(Some(bounds)) != Some(bounds) {
                                // The page is laid out by the window, which
                                // is told once this is drawn.
                                let layer = layer.clone();
                                cx.defer(move |cx| {
                                    let _ = layer.update(cx, |_, cx| {
                                        cx.emit(SessionIntent::Staged);
                                    });
                                });
                            }
                        },
                        |_, _, _, _| (),
                    )
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
                )
                .into_any_element();
        }
        if !serves {
            return nothing(
                "It serves no page yet. When it starts one, it shows up here.",
                look,
            );
        }
        let show = self.tells(move || SessionIntent::Serve(card), cx);
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .child(
                Button::new("session-show-page", "Show the page it made")
                    .sign(Sign::Page)
                    .on_press(move |w, cx| show(w, cx)),
            )
            .into_any_element()
    }

    /// Every file it changed, one after the other.
    fn lines(
        &self,
        whole: &mut Whole,
        files: Vec<File>,
        look: &Look,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if let Some(n) = whole.reach.take() {
            if let Some(file) = files.get(n).filter(|f| whole.shut(f)) {
                let path = file.path.clone();
                if !whole.turned.remove(&path) {
                    whole.turned.insert(path);
                }
                whole.set_rows(&files);
            }
            let row = whole
                .rows
                .iter()
                .position(|r| matches!(r, Row::File(i) if *i == n));
            if let Some(item_ix) = row {
                whole.show.scroll_to(gpui::ListOffset {
                    item_ix,
                    offset_in_item: px(0.),
                });
            }
        }
        let layer = cx.weak_entity();
        let rows = whole.rows.clone();
        let read: Vec<_> = files
            .iter()
            .map(|f| whole.read.get(&f.path).map(|r| r.lines.clone()))
            .collect();
        let shut: Vec<_> = files.iter().map(|f| whole.shut(f)).collect();
        let held = whole
            .held
            .get_or_init(|| cx.focus_handle().tab_index(0).tab_stop(true))
            .clone();
        let at = whole.at();
        let group = held.clone();
        let across = px(whole.across);
        let look = *look;
        let drawn = list(whole.show.clone(), move |n, window, _| {
            let Some(row) = rows.get(n) else {
                return div().into_any_element();
            };
            let here = n == at && held.is_focused(window);
            // Seen only where the keys brought it there.
            let ring = (here && window.last_input_was_keyboard()).then(|| {
                div()
                    .absolute()
                    .inset_0()
                    .border_1()
                    .border_color(look.focus)
            });
            match row {
                Row::Foot => div().h(space::s16()).into_any_element(),
                Row::File(i) => {
                    let (Some(file), Some(shut)) = (files.get(*i), shut.get(*i)) else {
                        return div().into_any_element();
                    };
                    let layer = layer.clone();
                    let path = file.path.clone();
                    file_head(*i, file, *shut, &look)
                        .relative()
                        .children(ring)
                        .when(here, |el| el.aria_selected(true).aria_active_descendant())
                        .on_click(move |_, _, cx| {
                            let _ = layer.update(cx, |this, cx| this.fold(path.clone(), cx));
                        })
                        .into_any_element()
                }
                Row::Line(i, j) => {
                    let line = read.get(*i).and_then(|l| l.as_ref()?.get(*j)).cloned();
                    let path = files.get(*i).map(|f| f.path.clone()).unwrap_or_default();
                    let number = line.as_ref().and_then(|l| l.number);
                    let layer = layer.clone();
                    let says = line.as_ref().map(spoken).unwrap_or_default();
                    let shown = DiffLines {
                        language: files.get(*i).map(File::language).unwrap_or_default(),
                        lines: line.into_iter().collect(),
                        across,
                        scale: Scale(1.),
                    };
                    let row = div()
                        .id(("session-line", n))
                        .role(gpui::Role::ListBoxOption)
                        .aria_label(says)
                        .relative()
                        .w_full()
                        .child(shown)
                        .children(ring)
                        .when(here, |el| el.aria_selected(true).aria_active_descendant());
                    let Some(number) = number else {
                        return row.into_any_element();
                    };
                    // A press on a line speaks of it in the field.
                    row.hover(|el| el.bg(look.fill.quiet))
                        .on_click(move |_, _, cx| {
                            let at = format!("{path}:{number}");
                            let _ = layer.update(cx, |_, cx| cx.emit(SessionIntent::Point(at)));
                        })
                        .into_any_element()
                }
            }
        })
        .size_full();
        div()
            .id("session-changes")
            .role(gpui::Role::ListBox)
            .aria_label("Changes, line by line")
            .track_focus(&group)
            .on_key_down(cx.listener(Self::changes_key))
            .size_full()
            .py(space::s6())
            .on_scroll(cx.listener(|this, e: &gpui::ScrollEvent, _, cx| {
                let by = f32::from(e.delta.pixel_delta(text::body().line).x);
                if let Some(whole) = this.whole.as_mut().filter(|_| by != 0.) {
                    whole.slide(-by);
                    cx.notify();
                }
            }))
            .child(drawn)
            .into_any_element()
    }

    fn changes_key(&mut self, e: &gpui::KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if e.keystroke.modifiers.modified() {
            return;
        }
        let Some(whole) = &mut self.whole else { return };
        let to = match e.keystroke.key.as_str() {
            "up" => whole.on(-1),
            "down" => whole.on(1),
            "pageup" => whole.on(-PAGE),
            "pagedown" => whole.on(PAGE),
            "home" => 0,
            "end" => whole.rows.len().saturating_sub(2),
            key @ ("left" | "right") => {
                whole.slide(LETTER * if key == "left" { -8. } else { 8. });
                whole.at()
            }
            "enter" | "space" => {
                let at = whole.at();
                let row = whole.rows.get(at).cloned();
                whole.cursor = Some(at);
                let files = self.works.iter().find(|w| w.card == whole.card);
                let files = files.map(Work::files).unwrap_or_default();
                match row {
                    Some(Row::File(i)) => {
                        if let Some(file) = files.get(i) {
                            self.fold(file.path.clone(), cx);
                        }
                    }
                    Some(Row::Line(i, j)) => {
                        let line = files.get(i).and_then(|file| {
                            let number = whole.read.get(&file.path)?.lines.get(j)?.number?;
                            Some(format!("{}:{number}", file.path))
                        });
                        if let Some(line) = line {
                            cx.emit(SessionIntent::Point(line));
                        }
                    }
                    _ => {}
                }
                window.prevent_default();
                cx.stop_propagation();
                return;
            }
            _ => return,
        };
        whole.cursor = Some(to);
        whole.show.scroll_to_reveal_item(to);
        window.prevent_default();
        cx.stop_propagation();
        cx.notify();
    }

    fn fold(&mut self, path: SharedString, cx: &mut Context<Self>) {
        let Some(whole) = &mut self.whole else { return };
        if !whole.turned.remove(&path) {
            whole.turned.insert(path);
        }
        let files = self.works.iter().find(|w| w.card == whole.card);
        let files = files.map(Work::files).unwrap_or_default();
        whole.set_rows(&files);
        cx.notify();
    }
}

/// A changed line, as it is said.
fn spoken(line: &DiffLine) -> String {
    let what = match line.kind {
        DiffKind::Added => "Added, ",
        DiffKind::Removed => "Removed, ",
        _ => "",
    };
    // A line of thousands of letters is not read out to its end.
    let words: String = line.words.trim().chars().take(400).collect();
    let words = if words.is_empty() { "blank" } else { &words };
    match line.number {
        Some(number) => format!("{what}line {number}: {words}"),
        None => format!("{what}{words}"),
    }
}

fn file_head(i: usize, file: &File, shut: bool, look: &Look) -> gpui::Stateful<gpui::Div> {
    let name = file.name();
    let counts: Counts = file.counts;
    div()
        .id(("session-file", i))
        .role(gpui::Role::Button)
        .aria_label(name.clone())
        .aria_expanded(!shut)
        .cursor_pointer()
        .flex()
        .items_center()
        .gap(space::s8())
        .h(size::control_l())
        .px(space::s12())
        .hover(|el| el.bg(look.fill.quiet_hover))
        .child(
            Glyph::new(Sign::Next)
                .size(size::key_sign())
                .turned(if shut {
                    0.
                } else {
                    std::f32::consts::FRAC_PI_2
                })
                .color(look.ink.tertiary),
        )
        .child(
            div()
                .flex_none()
                .step(text::label())
                .text_color(look.ink.primary)
                .child(name),
        )
        .child(div().flex_1().min_w_0().child(look::words(
            file.folder(),
            text::small(),
            1,
            look.ink.tertiary,
            Scale(1.),
        )))
        .child(counts.at(Scale(1.)))
}

fn nothing(words: &'static str, look: &Look) -> AnyElement {
    div()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .px(space::s32())
        .child(
            div()
                .min_w_0()
                .step(text::body())
                .text_center()
                .text_color(look.ink.tertiary)
                .child(words),
        )
        .into_any_element()
}
