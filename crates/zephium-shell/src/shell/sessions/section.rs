//! One of them on the canvas: a frame with its head, the talk in it, and at
//! its foot the line to speak to it.

use gpui::{DispatchPhase, HitboxBehavior, MouseButton, Pixels, ScrollEvent, Size};
use zephium_ui::parts::composer::Composer;
use zephium_ui::parts::session::{Head, Scale, Section};
use zephium_ui::parts::{inline, Button, ButtonKind, ButtonSize};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{size, space};

use super::layer::{SessionIntent, SessionLayer};
use super::mind;
use super::model::Row;
use super::near::card_number;
use super::rows::Rows;
use super::*;

/// How large one is until somebody makes it larger or smaller, as high as the
/// pages beside it, and at least.
pub(in crate::shell) const SIDE: (f32, f32) = (640., super::super::board::PAGE.high);
pub(super) const LEAST: (f32, f32) = (376., 360.);
/// Between one and the page it makes.
pub(in crate::shell) const GAP: f32 = 32.;

/// The room one takes, as its card says it where that was ever chosen.
pub(in crate::shell) fn room(card: Rect) -> Rect {
    match card.size.x >= LEAST.0 && card.size.y >= LEAST.1 {
        true => card,
        false => room_at(card.origin),
    }
}

pub(super) fn room_at(at: Point) -> Rect {
    Rect::new(at.x, at.y, SIDE.0, SIDE.1)
}

/// What is said and done in one, as rows.
pub(super) struct Talk {
    pub rows: Rows<Row>,
    /// What the rows were made from.
    told: Option<(u64, usize, [bool; 7])>,
    /// How high the part of it is that is seen.
    high: Pixels,
    /// What was done between two things it said, shown one by one.
    pub opened: HashSet<u64>,
}

impl Talk {
    pub fn new() -> Self {
        Self {
            rows: Rows::new(size::ask()),
            told: None,
            high: px(0.),
            opened: HashSet::new(),
        }
    }

    /// Lays the rows again where something new was told.
    pub fn tell(&mut self, work: &mut Work) {
        let (asks, ends) = (work.stops_for_them(), work.leaves());
        let changed = work.changed_any() || work.serves.is_some() && work.page.is_none();
        let goes_on = work.goes_on().is_some();
        let stands = [
            asks,
            ends,
            changed,
            goes_on,
            work.answered,
            work.sending.is_some(),
            work.brings,
        ];
        let told = Some((work.count + work.undone.len() as u64, work.grown(), stands));
        if self.told == told {
            return;
        }
        self.told = told;
        let mut rows = work.rows();
        rows.extend(goes_on.then_some(Row::Works));
        rows.extend(changed.then_some(Row::Changed));
        rows.extend(asks.then_some(Row::Asks));
        rows.extend(ends.then_some(Row::After));
        self.rows.set(rows);
    }

    /// How high what it asks may be to be seen whole, with its own air.
    pub fn room(&self, s: Scale) -> Pixels {
        (self.high - s.of(space::s12() * 2.)).max(px(0.))
    }

    /// The part of it that is seen is as high as this now.
    fn is_high(&mut self, high: Pixels) {
        if self.high != high {
            self.high = high;
            self.rows.again(|row| matches!(row, Row::Asks));
        }
    }

    pub fn unfold(&mut self, first: u64) {
        // What is under it moves down, and the eye stays where it is.
        self.rows.stay();
        if !self.opened.remove(&first) {
            self.opened.insert(first);
        }
    }
}

impl SessionLayer {
    /// Shows one by one what was done from `first` on, or no longer.
    pub(super) fn unfold(&mut self, card: CardId, first: u64, cx: &mut Context<Self>) {
        if let Some(whole) = &mut self.whole {
            whole.brief = false;
        }
        if let Some(talk) = self.talks.get_mut(&card) {
            talk.unfold(first);
            cx.notify();
        }
    }

    /// The talk of one, of which only what is in sight is laid out.
    pub(super) fn talk(&mut self, work: &mut Work, s: Scale, cx: &mut Context<Self>) -> AnyElement {
        let talk = self.talks.entry(work.card).or_insert_with(Talk::new);
        talk.tell(work);
        let (layer, card) = (cx.weak_entity(), work.card);
        let rows = talk.rows.list(move |n, _, cx| {
            let row = layer.update(cx, |this, cx| this.row(card, n, s, cx));
            let row = row.ok().flatten();
            row.unwrap_or_else(|| div().into_any_element())
        });
        let layer = cx.weak_entity();
        // Known before the rows are laid out, which go by it.
        let room = gpui::canvas(
            move |bounds, _, cx| {
                let _ = layer.update(cx, |this, _| {
                    if let Some(talk) = this.talks.get_mut(&card) {
                        talk.is_high(bounds.size.height);
                    }
                });
            },
            |_, _, _, _| (),
        );
        div()
            .id(("session-talk", card_number(card)))
            .relative()
            .size_full()
            .child(room.absolute().size_full())
            .child(rows.size_full())
            .into_any_element()
    }

    /// Whose it is, where it works, and by how much it changed that.
    pub(super) fn head(
        &self,
        work: &Work,
        s: Scale,
        full: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let card = work.card;
        let files = work.files();
        let counts = files.iter().map(|f| f.counts).reduce(|a, b| a + b);
        let counts = counts.filter(|c| !c.is_empty()).map(|counts| {
            let show = self.tells(move || SessionIntent::File(card, 0), cx);
            div()
                .id("session-counts")
                .role(gpui::Role::Button)
                .aria_label("Show what it changed")
                .cursor_pointer()
                .child(counts.at(s))
                .on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    show(window, cx);
                })
        });
        let open = (!full).then(|| {
            let open = self.tells(move || SessionIntent::Open(card), cx);
            Button::icon(
                ("session-open", card_number(card)),
                Sign::Open,
                "Open in full",
            )
            .size(ButtonSize::Small)
            .kind(ButtonKind::Bare)
            .on_press(move |window, cx| open(window, cx))
        });
        let ends = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(space::s8())
            .children(counts)
            .children(open.filter(|_| self.chosen == Some(card)));
        Head {
            maker: work.maker,
            state: work.mark(self.turning),
            title: work.title.clone(),
            free: work.free(),
            about: work.place(),
            end: Some(ends.into_any_element()),
            scale: s,
        }
        .into_any_element()
    }

    /// One of them, `far` of the way to where only the gist of it reads.
    pub(super) fn section(
        &mut self,
        work: &mut Work,
        side: Size<Pixels>,
        (s, far): (Scale, f32),
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let card = work.card;
        let chosen = self.chosen == Some(card);
        let around = space::s12() * 2.;
        let room = gpui::size(side.width - around, side.height - around);
        let gist = (far > 0.).then(|| self.plate(work, room, cx));
        if far >= 1. {
            let frame = Section {
                head: None,
                talk: None,
                foot: None,
                gist: gist.map(|gist| (gist, far)),
                chosen,
                size: side,
                scale: s,
            };
            return self.opens(card, "far", frame, cx).into_any_element();
        }
        let head = self.head(work, s, false, cx);
        let head = match chosen {
            true => self
                .opens(card, "head", head, cx)
                .size_full()
                .into_any_element(),
            false => head,
        };
        let talk = self.talk(work, s, cx);
        let foot = match (chosen, work.visitor) {
            (_, true) => None,
            (true, _) => self
                .words
                .as_ref()
                .map(|words| words.at(side.width).into_any_element()),
            (false, _) => Some(self.rests(work, cx)),
        };
        let talk = div()
            .size_full()
            .child(talk)
            .child(self.wheel(chosen))
            .into_any_element();
        let frame = Section {
            head: Some(head),
            talk: Some(talk),
            foot,
            gist: gist.map(|gist| (gist, far)),
            chosen,
            size: side,
            scale: s,
        };
        if !chosen {
            return self.opens(card, "work", frame, cx).into_any_element();
        }
        div()
            .relative()
            // What is pressed here is not for the canvas under it.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(frame)
            .children(self.grips(card, cx))
            .into_any_element()
    }

    /// Scrolls the talk of the one that is spoken to, and moves the canvas
    /// over every other. With the keys that make it nearer it does that
    /// everywhere.
    fn wheel(&self, scrolls: bool) -> impl IntoElement {
        let canvas = self.canvas.clone();
        gpui::canvas(
            |at, window, _| window.insert_hitbox(at, HitboxBehavior::Normal),
            move |_, here, window, _| {
                window.on_mouse_event(move |e: &ScrollEvent, phase, window, cx| {
                    let nearer = e.modifiers.control || e.modifiers.platform;
                    if phase != DispatchPhase::Capture
                        || scrolls && !nearer
                        || !here.should_handle_scroll(window)
                    {
                        return;
                    }
                    if let Some(canvas) = canvas.as_ref().and_then(|c| c.upgrade()) {
                        cx.stop_propagation();
                        canvas.update(cx, |c, cx| c.scroll(e, window, cx));
                    }
                });
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }

    /// Where it is taken hold of to make it larger or smaller.
    fn grips(&self, card: CardId, cx: &mut Context<Self>) -> [gpui::Div; 3] {
        let reach = space::s8();
        let grip = |across, down, cx: &mut Context<Self>| {
            div().absolute().on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
                    this.grow(card, e.position, (across, down), cx);
                    cx.stop_propagation();
                }),
            )
        };
        [
            grip(true, false, cx)
                .top_0()
                .bottom_0()
                .right(-reach / 2.)
                .w(reach)
                .cursor_ew_resize(),
            grip(false, true, cx)
                .left_0()
                .right_0()
                .bottom(-reach / 2.)
                .h(reach)
                .cursor_ns_resize(),
            grip(true, true, cx)
                .right(-reach / 2.)
                .bottom(-reach / 2.)
                .size(reach * 2.)
                .cursor_nwse_resize(),
        ]
    }

    /// The line at the foot of one that nobody speaks to now. It is as high
    /// as the other, so that nothing moves where one is chosen.
    fn rests(&self, work: &Work, cx: &mut Context<Self>) -> AnyElement {
        let look = cx.look();
        let card = work.card;
        let n = card_number(card);
        let speak = self.tells(move || SessionIntent::Speak(card), cx);
        let press = || {
            let speak = speak.clone();
            move |window: &mut Window, cx: &mut gpui::App| speak(window, cx)
        };
        let add = Button::icon(("rests-give", n), Sign::Add, "Give it something").on_press(press());
        let point = work.page.is_some().then(|| {
            Button::icon(
                ("rests-point", n),
                Sign::Pointer,
                "Point at something on its page",
            )
            .on_press(press())
            .into_any_element()
        });
        let minds = [
            (!work.model.is_empty()).then(|| mind::who(n, &work.model)),
            mind::deep(n, &work.can, &work.effort),
            (!work.mode.is_empty()).then(|| mind::may(n, &work.mode)),
        ];
        let minds = minds.into_iter().flatten();
        let minds = minds.map(|field| field.on_press(press()).into_any_element());
        let tools = std::iter::once(add.into_any_element()).chain(point);
        let tools = tools.chain(minds);
        let stops = work.works() || work.request().is_some();
        let end = match stops {
            true => {
                let stop = self.tells(move || SessionIntent::Stop(card), cx);
                Button::icon(("rests-stop", n), Sign::Stop, "Stop")
                    .kind(ButtonKind::Usual)
                    .on_press(move |window, cx| stop(window, cx))
            }
            false => {
                let speak = speak.clone();
                Button::icon(("rests-send", n), Sign::Send, "Send")
                    .kind(ButtonKind::Usual)
                    .on_press(move |window, cx| speak(window, cx))
            }
        };
        Composer {
            id: ("session-rests", n).into(),
            waits: vec![],
            along: vec![],
            names: vec![],
            words: inline::rests(work.hint(), look.ink.tertiary).into_any_element(),
            tools: tools.collect(),
            ends: vec![end.into_any_element()],
            writes: false,
            bare: true,
            focus: Some(speak),
        }
        .into_any_element()
    }

    /// The one that is about to begin, in the frame it will have.
    pub(super) fn begins(&mut self, side: Size<Pixels>, s: Scale) -> Option<AnyElement> {
        let new = self.begins.as_ref()?;
        let head = Head {
            maker: new.maker,
            state: zephium_ui::parts::RunState::Stopped,
            title: format!("New with {}", new.who).into(),
            free: SharedString::default(),
            about: new.about.clone(),
            end: None,
            scale: s,
        };
        let wide = side.width;
        let frame = Section {
            head: Some(head.into_any_element()),
            talk: self.starts.as_ref().map(|v| v.at(wide).into_any_element()),
            foot: self.words.as_ref().map(|v| v.at(wide).into_any_element()),
            gist: None,
            chosen: true,
            size: side,
            scale: s,
        };
        let el = div()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(frame);
        Some(el.into_any_element())
    }
}
