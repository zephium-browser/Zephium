//! What an empty workspace offers in the middle of its canvas: where you are,
//! what waits for you, what you were doing, and a few good starts.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    canvas, div, px, relative, AnyElement, Bounds, Context, Div, InteractiveElement, IntoElement,
    ParentElement, Pixels, SharedString, StatefulInteractiveElement, Styled, Window,
};
use zephium_ui::parts::card::{close, frame, pane, pane_corner, piece, Hold};
use zephium_ui::parts::field::Found;
use zephium_ui::parts::{ListRow, RunMark, RunState, Typed as _};
use zephium_ui::sign::{Glyph, Sign};
use zephium_ui::tokens::{size, space, text, ActiveLook as _};

use crate::model::{ResourceId, WorkspaceId};
use crate::shell::places::{PlaceIntent, TaskState};
use crate::shell::{side, Shell};

/// The most tasks that wait, and the most workspaces to go back to.
const WAITING: usize = 4;
const RECENT: usize = 3;

/// One offer of an empty workspace.
#[derive(Clone, Debug, PartialEq)]
enum Offer {
    Task(ResourceId),
    Continue(WorkspaceId),
    Start(Start),
}

#[derive(Clone, Debug, PartialEq)]
struct Start {
    kind: StartKind,
    text: SharedString,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum StartKind {
    Ask,
    Search,
    Open,
    Note,
}

impl StartKind {
    fn about(self) -> (Sign, &'static str) {
        match self {
            Self::Ask => (Sign::Agent, "Ask the agent"),
            Self::Search => (Sign::Search, "Search the web"),
            Self::Open => (Sign::Page, "Open the site"),
            Self::Note => (Sign::Note, "Write a note"),
        }
    }
}

fn slot(inner: impl IntoElement) -> Div {
    div()
        .flex()
        .flex_none()
        .justify_center()
        .w(size::control_s())
        .child(inner)
}

impl Shell {
    /// The name of the open workspace, when it has one of its own.
    fn own_name(&self) -> Option<String> {
        let workspace = &self.store.state.snapshot.canvas.as_ref()?.workspace;
        if workspace.day.is_some() {
            return None;
        }
        side::chosen(&workspace.name).map(str::to_owned)
    }

    fn is_today(&self) -> bool {
        let canvas = self.store.state.snapshot.canvas.as_ref();
        canvas.is_none_or(|c| c.workspace.day.is_some())
    }

    /// Everything it offers, in the order the arrow keys walk it.
    fn offers(&self) -> Vec<Offer> {
        let mut offers = Vec::new();
        if self.is_today() {
            let waiting = self.places_waiting().into_iter().take(WAITING);
            offers.extend(waiting.map(Offer::Task));
            offers.extend(self.recent_workspaces().into_iter().map(Offer::Continue));
        }
        let start = |kind, text: String| {
            Offer::Start(Start {
                kind,
                text: text.into(),
            })
        };
        offers.extend(match self.own_name() {
            Some(name) => [
                start(StartKind::Search, name.clone()),
                start(StartKind::Ask, format!("What should I know about {name}?")),
                start(StartKind::Note, format!("Notes on {name}")),
            ],
            None => [
                start(StartKind::Ask, "Best espresso machine under $300?".into()),
                start(StartKind::Search, "Weekend in Lisbon in March".into()),
                start(StartKind::Open, "wikipedia.org".into()),
            ],
        });
        offers
    }

    fn take_offer(&mut self, offer: Offer, window: &mut Window, cx: &mut Context<Self>) {
        self.field.tile = None;
        match offer {
            Offer::Task(id) => self.place_intent(PlaceIntent::OpenTask(id), window, cx),
            Offer::Continue(w) => self.switch_workspace(w, window, cx),
            Offer::Start(start) if start.kind == StartKind::Note => {
                self.new_note(start.text.to_string())
            }
            Offer::Start(start) => self.type_in_field(&start.text, window, cx),
        }
    }

    /// The arrow keys on an empty canvas walk what it offers and Return takes
    /// it. Says whether the key was for that.
    pub(in crate::shell) fn walk_offers(
        &mut self,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let offers = self.offers();
        let last = offers.len().saturating_sub(1);
        let next = match (key, self.field.tile) {
            ("down" | "right", None) if !offers.is_empty() => Some(0),
            ("down" | "right", Some(i)) => Some((i + 1).min(last)),
            ("up" | "left" | "escape", Some(0)) | ("escape", Some(_)) => None,
            ("up" | "left", Some(i)) => Some(i - 1),
            ("enter", Some(i)) => {
                if let Some(offer) = offers.get(i).cloned() {
                    self.take_offer(offer, window, cx);
                }
                return true;
            }
            _ => return false,
        };
        self.field.tile = next;
        self.field.by_keys = true;
        cx.notify();
        true
    }

    /// Workspaces worth going back to, latest first.
    fn recent_workspaces(&self) -> Vec<WorkspaceId> {
        let active = self.store.state.snapshot.active.iter();
        let mut list: Vec<_> = active.filter(|w| Some(w.id) != self.workspace()).collect();
        list.sort_by_key(|w| std::cmp::Reverse(w.changed));
        list.into_iter()
            .map(|w| w.id)
            .filter(|id| !self.peek(*id).cards.is_empty())
            .take(RECENT)
            .collect()
    }

    fn section(name: &'static str, cx: &gpui::App) -> Div {
        let look = cx.look();
        div().flex().flex_col().mt(space::s32()).child(
            div()
                .pb(space::s8())
                .step(text::label())
                .text_color(look.ink.secondary)
                .child(name),
        )
    }

    /// A list whose marks stand under the headings; only its slip reaches
    /// past them.
    fn aligned(rows: Found) -> Div {
        let mark = (size::control_s() - size::icon_m()) / 2.;
        div().mx(-space::s12() - mark).child(rows)
    }

    /// Rows of offers under one slip. Each comes with its place in the walk.
    fn offer_rows(
        &self,
        id: &'static str,
        rows: Vec<(usize, Offer, ListRow)>,
        cx: &mut Context<Self>,
    ) -> Found {
        let tile = self.field.tile;
        let chosen = rows.iter().position(|(i, ..)| Some(*i) == tile);
        let first = rows.first().map_or(0, |(i, ..)| *i);
        let rows = rows.into_iter().map(|(_, offer, row)| {
            let shell = cx.weak_entity();
            row.on_press(move |window, cx| {
                let _ = shell.update(cx, |this, cx| this.take_offer(offer.clone(), window, cx));
            })
        });
        let shell = cx.weak_entity();
        Found::new(
            id,
            rows.collect(),
            chosen.unwrap_or(usize::MAX),
            self.field.by_keys,
        )
        .on_over(move |row, _, cx| {
            let _ = shell.update(cx, |this, cx| {
                this.field.tile = Some(first + row);
                this.field.by_keys = false;
                cx.notify();
            });
        })
    }

    /// The middle of an empty canvas, `fade` strong. It lines up with the
    /// open field over it.
    pub(in crate::shell) fn render_offers(
        &self,
        well: Bounds<Pixels>,
        fade: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let wide = size::field_open().min(well.size.width - space::s32() * 2.);
        let today = self.is_today();
        let (title, about) = if today {
            (
                today_line(),
                "What you open, search or ask today lands here.",
            )
        } else {
            (
                self.own_name().unwrap_or_else(|| "New workspace".into()),
                "What you open, search or ask lands here.",
            )
        };
        let (mut waiting, mut recent, mut starts) = (Vec::new(), Vec::new(), Vec::new());
        for (i, offer) in self.offers().into_iter().enumerate() {
            match &offer {
                Offer::Task(id) => {
                    let Some(task) = self.places_task(*id) else {
                        continue;
                    };
                    let state = if task.state == TaskState::Failed {
                        RunState::Failed
                    } else {
                        RunState::Waiting
                    };
                    let row = ListRow::new(("waits", i), task.title)
                        .lead(slot(RunMark::new(state)))
                        .detail(task.detail);
                    waiting.push((i, offer, row));
                }
                Offer::Continue(w) => recent.push((i, *w)),
                Offer::Start(start) => {
                    let (sign, what) = start.kind.about();
                    let row = ListRow::new(("start", i), start.text.clone())
                        .lead(slot(Glyph::new(sign)))
                        .detail(what);
                    starts.push((i, offer, row));
                }
            }
        }
        let body = div()
            .id("offers")
            .flex()
            .flex_col()
            .w(wide)
            .on_hover(cx.listener(|this, over: &bool, _, cx| {
                if !over && this.field.tile.take().is_some() {
                    cx.notify();
                }
            }))
            .child(
                div()
                    .one_line()
                    .step(text::heading())
                    .text_color(look.ink.primary)
                    .child(title),
            )
            .child(
                div()
                    .mt(space::s4())
                    .step(text::body())
                    .text_color(look.ink.tertiary)
                    .child(about),
            )
            .when(!waiting.is_empty(), |el| {
                let rows = self.offer_rows("waiting", waiting, cx);
                el.child(Self::section("Needs you", cx).child(Self::aligned(rows)))
            })
            .when(!recent.is_empty(), |el| {
                let tiles = self.recent_tiles(recent, wide, cx);
                el.child(Self::section("Go on with", cx).child(tiles))
            })
            .child({
                let rows = self.offer_rows("starts", starts, cx);
                Self::section("Start", cx).child(Self::aligned(rows))
            });
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .flex()
            .justify_center()
            .child(div().pt(relative(0.16)).opacity(fade).child(body))
            .into_any_element()
    }

    /// Each workspace as one picture of what is in it, with its name.
    fn recent_tiles(
        &self,
        list: Vec<(usize, WorkspaceId)>,
        wide: Pixels,
        cx: &mut Context<Self>,
    ) -> Div {
        let look = cx.look();
        let old = self.look;
        let gap = space::s12();
        let width = ((wide - gap * (RECENT as f32 - 1.)) / RECENT as f32).floor();
        let inside = width - frame() * 2.;
        let tiles = list.into_iter().map(|(i, w)| {
            let peek = self.peek(w);
            let here = self.field.tile == Some(i);
            let hold = Hold {
                chosen: here && self.field.by_keys,
                over: here,
                ..Default::default()
            };
            let count = match peek.cards.len() {
                1 => "1 card".to_string(),
                n => format!("{n} cards"),
            };
            let cards = peek.cards.clone();
            let cover = canvas(
                |_, _, _| {},
                move |area, _, window, cx| side::paint_cover(area, &cards, &old, window, cx),
            )
            .w(inside)
            .h((inside * 0.6).round());
            let cover = pane(cover, pane_corner(), &look)
                .rounded(pane_corner())
                .bg(look.tone.well);
            let words = div()
                .flex()
                .items_baseline()
                .gap(space::s8())
                .px(space::s8())
                .py(space::s8())
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .one_line()
                        .step(text::label())
                        .text_color(look.ink.primary)
                        .child(peek.name.clone()),
                )
                .child(
                    div()
                        .flex_none()
                        .step(text::small())
                        .text_color(look.ink.tertiary)
                        .child(count),
                );
            let tile = piece(hold, &look)
                .w(width)
                .p(frame())
                .pb(px(0.))
                .child(cover)
                .child(words);
            div()
                .id(zephium_ui::element_id(
                    b"cont",
                    u128::from_be_bytes(w.bytes()),
                ))
                .role(gpui::Role::Button)
                .aria_label(SharedString::from(peek.name))
                .on_hover(cx.listener(move |this, over: &bool, _, cx| {
                    if *over {
                        this.field.tile = Some(i);
                        this.field.by_keys = false;
                        cx.notify();
                    }
                }))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.take_offer(Offer::Continue(w), window, cx)
                }))
                .child(close(tile, hold, &look))
        });
        div().flex().gap(gap).children(tiles)
    }
}

/// The day, as a person says it.
fn today_line() -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    let days = now.div_euclid(86_400);
    let (y, m, d) = civil(days);
    let weekday = [
        "Thursday",
        "Friday",
        "Saturday",
        "Sunday",
        "Monday",
        "Tuesday",
        "Wednesday",
    ][days.rem_euclid(7) as usize];
    let month = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ][(m - 1) as usize];
    let _ = y;
    format!("{weekday}, {d} {month}")
}

/// Days since 1970-01-01 to a calendar date.
pub fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}
