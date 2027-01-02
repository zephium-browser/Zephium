//! Text inputs and the field, the one place where everything starts.
//!
//! The field is a piece joined to the top edge of the content. It opens
//! downward into what it shows: the switch between searching and the agent,
//! suggestions, a run's detail or a decision the run waits for. The shell
//! decides what it says; this module draws it, so the gallery draws exactly
//! what the window does.

use std::ops::Range;
use std::rc::Rc;
use std::time::Instant;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    canvas, div, point, px, size as sz, AnyElement, App, BoxShadow, Corners, Entity,
    Focusable as _, FontWeight, HighlightStyle, InteractiveElement, IntoElement, MouseButton,
    ParentElement, Pixels, RenderOnce, Role, SharedString, StatefulInteractiveElement, Styled,
    StyledText, Window,
};
use gpui_component::input::{Input, InputState};

use crate::activity::{AgentState, StateMark};
use crate::button::{Handler, Keys, ValueHandler};
use crate::controls::{Segment, Segmented};
use crate::icon::{Glyph, Icon, IconName};
use crate::look::{radius, size, space, text, ActiveLook, Elevation, Look};
use crate::motion::Spring;
use crate::style::{focus_ring, TextStyled};

/// A framed single-line text input. The kit edits the text; this draws it.
#[derive(IntoElement)]
pub struct TextInput {
    state: Entity<InputState>,
    label: SharedString,
    icon: Option<IconName>,
    focused: bool,
    invalid: Option<SharedString>,
    width: Option<Pixels>,
}

impl TextInput {
    pub fn new(state: &Entity<InputState>, label: impl Into<SharedString>) -> Self {
        Self {
            state: state.clone(),
            label: label.into(),
            icon: None,
            focused: false,
            invalid: None,
            width: None,
        }
    }
    pub fn icon(mut self, icon: IconName) -> Self {
        self.icon = Some(icon);
        self
    }
    pub fn focused(mut self, focused: bool) -> Self {
        self.focused = focused;
        self
    }
    /// Marks the value as wrong and says why under the input.
    pub fn invalid(mut self, message: impl Into<SharedString>) -> Self {
        self.invalid = Some(message.into());
        self
    }
    pub fn width(mut self, width: Pixels) -> Self {
        self.width = Some(width);
        self
    }
}

impl RenderOnce for TextInput {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let p = look.palette;
        let focused = self.focused || self.state.read(cx).focus_handle(cx).is_focused(window);
        let border = if self.invalid.is_some() {
            p.status.danger
        } else {
            p.control.border
        };
        div()
            .flex()
            .flex_col()
            .gap(space::S4)
            .map(|el| match self.width {
                Some(w) => el.w(w),
                None => el.w_full(),
            })
            .child(
                div()
                    .relative()
                    .flex()
                    .items_center()
                    .gap(space::S6)
                    .h(size::CONTROL_LARGE)
                    .px(space::S8)
                    .rounded(radius::CONTROL)
                    .bg(if look.is_dark() {
                        p.control.fill
                    } else {
                        p.surface.content
                    })
                    .border_1()
                    .border_color(border)
                    .text_step(text::BODY)
                    .text_color(p.text.primary)
                    .when_some(self.icon, |el, icon| {
                        el.child(Icon::new(icon).size(size::ICON).color(p.text.tertiary))
                    })
                    .child(
                        div().flex_1().min_w_0().child(
                            Input::new(&self.state)
                                .appearance(false)
                                .px_0()
                                .py_0()
                                .h(size::CONTROL_LARGE - px(2.))
                                .text_size(text::BODY.size)
                                .line_height(text::BODY.line)
                                .aria_label(self.label.clone()),
                        ),
                    )
                    .when(focused, |el| el.child(focus_ring(radius::CONTROL, &look))),
            )
            .when_some(self.invalid, |el, msg| {
                el.child(
                    div()
                        .px(space::S2)
                        .text_step(text::CALLOUT)
                        .text_color(p.status.danger)
                        .child(msg),
                )
            })
    }
}

/// The field's measures, in points. The shell sizes the piece from them and
/// the gallery draws every state with them.
pub mod measure {
    /// The bar at rest, joined to the top edge.
    pub const BAR: f32 = 40.;
    /// The switch between searching and the agent.
    pub const SWITCH: f32 = 36.;
    /// The kinds of search under the switch.
    pub const MODES: f32 = 28.;
    /// One suggestion.
    pub const ROW: f32 = 32.;
    /// Room above and below the suggestions, equal to their inset from the
    /// sides so the highlight's corners share the field's centres.
    pub const INSET: f32 = 6.;
    /// A one-line notice inside the field, such as being offline.
    pub const NOTE: f32 = 36.;
    /// Where the glyph column starts, from the field's left edge.
    pub const LEAD: f32 = 14.;
    /// The curve where the field meets the top edge.
    pub const SHOULDER: f32 = 16.;
    /// The corners of the field's foot.
    pub const RADIUS: f32 = 14.;
    /// The narrowest and widest the field is drawn.
    pub const MIN: f32 = 320.;
    pub const MAX: f32 = 560.;
    /// A page the run reads, as the bar lists it: favicon, gap and host.
    pub const PAGE: f32 = 160.;
    /// The least room the words of a run's step keep beside its pages.
    pub const STEP: f32 = 160.;
    /// The keycap that says Return.
    pub const RETURN: f32 = 18.;
}

use measure::*;

/// The field's width in a content area `content` wide, keeping `room` free on
/// each side for what sits beside it. It does not depend on what the field
/// shows, so the field never changes width or moves its left edge between
/// rest, typing, suggestions and a working run.
pub fn width(content: f32, room: f32) -> f32 {
    let fit = (content - SHOULDER * 2. - space::S16.as_f32()).max(0.);
    (content - room * 2.).clamp(MIN, MAX).min(fit).round()
}

/// The height of `n` suggestions with the room around them.
pub fn rows_height(n: usize) -> f32 {
    if n == 0 {
        0.
    } else {
        n as f32 * ROW + INSET * 2.
    }
}

/// The height the field opens to with panel parts this tall.
pub fn open_height(parts: f32) -> f32 {
    if parts <= 0. {
        BAR
    } else {
        BAR + 1. + parts
    }
}

/// The field opening into what it shows and closing back to its bar: its
/// height on the `pane` spring, reversible from wherever it is drawn. With
/// reduced motion it lands at once.
#[derive(Clone, Copy, Debug)]
pub struct Motion {
    height: Spring,
}

impl Default for Motion {
    fn default() -> Self {
        Self {
            height: Spring::new(BAR),
        }
    }
}

/// How far the field opens before its contents show fully, and closes after
/// they start to fade.
const FADE: f32 = 40.;

impl Motion {
    /// Aims at `target`: `BAR` closed, the contents' height open.
    pub fn aim(&mut self, target: f32, reduce: bool) {
        self.height.set(target.max(BAR), reduce);
    }

    /// Advances to `now`; true while it still moves.
    pub fn step(&mut self, now: Instant) -> bool {
        self.height.step(now)
    }

    pub fn height(&self) -> f32 {
        self.height.value().max(BAR)
    }

    pub fn target(&self) -> f32 {
        self.height.target()
    }

    pub fn moving(&self) -> bool {
        self.height.moving()
    }

    /// How far the contents show, from 0 closed to 1 open. They come in over
    /// the first part of the opening and leave over the last of the closing,
    /// so growing from two suggestions to five never dims them.
    pub fn shown(&self) -> f32 {
        ((self.height() - BAR) / FADE).clamp(0., 1.)
    }
}

/// How the field stands over what is under it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Raise {
    /// Over an open page at rest: it sits in the page's bar.
    Quiet,
    /// On the canvas at rest: it hangs from the top edge.
    Rest,
    /// Focused or open: a popover.
    Lifted,
}

/// The field: its shape, its bar and what it opened into. Contents taller
/// than the field is drawn are cut by its shape, so it can close from any
/// height and open again from there.
#[derive(IntoElement)]
pub struct Field {
    width: f32,
    height: f32,
    shown: f32,
    raise: Raise,
    bar: AnyElement,
    panel: Vec<AnyElement>,
}

impl Field {
    /// A field `width` wide whose bar is `bar`.
    pub fn new(width: f32, bar: impl IntoElement) -> Self {
        Self {
            width,
            height: BAR,
            shown: 0.,
            raise: Raise::Rest,
            bar: bar.into_any_element(),
            panel: Vec::new(),
        }
    }
    /// Where `Motion` has it.
    pub fn motion(mut self, motion: &Motion) -> Self {
        self.height = motion.height();
        self.shown = motion.shown();
        self
    }
    pub fn raise(mut self, raise: Raise) -> Self {
        self.raise = raise;
        self
    }
    /// What it opens into, top to bottom.
    pub fn panel(mut self, parts: impl IntoIterator<Item = AnyElement>) -> Self {
        self.panel.extend(parts);
        self
    }
}

impl RenderOnce for Field {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let p = look.palette;
        let dark = look.is_dark();
        let (width, height) = (self.width, self.height.max(BAR));
        let fill = if dark {
            p.surface.overlay
        } else {
            p.surface.content
        };
        let edge = if dark {
            p.control.border
        } else {
            p.text.primary.opacity(0.09)
        };
        let depth = match self.raise {
            Raise::Lifted => look.depth(Elevation::Popover),
            Raise::Rest => rest_depth(&look),
            Raise::Quiet => Vec::new(),
        };
        let shape = canvas(
            |_, _, _| {},
            move |b, _, window, _| {
                let body = gpui::Bounds::new(
                    point(b.origin.x, b.origin.y - px(RADIUS)),
                    sz(b.size.width, b.size.height + px(RADIUS)),
                );
                window.paint_drop_shadows(body, Corners::all(px(RADIUS)), &depth);
                if let Some(path) = notch(b, false) {
                    window.paint_path(path, fill);
                }
                if let Some(path) = notch(b, true) {
                    window.paint_path(path, edge);
                }
            },
        )
        .absolute()
        .top_0()
        .left(px(SHOULDER))
        .w(px(width))
        .h(px(height));

        let open = !self.panel.is_empty() && height > BAR + 0.5;
        let content = div()
            .absolute()
            .top_0()
            .left(px(SHOULDER))
            .w(px(width))
            .h(px(height))
            .overflow_hidden()
            .rounded_bl(px(RADIUS))
            .rounded_br(px(RADIUS))
            .flex()
            .flex_col()
            .child(self.bar)
            .when(open, |el| {
                el.child(
                    div()
                        .flex()
                        .flex_none()
                        .flex_col()
                        .opacity(self.shown)
                        .child(div().mx(px(LEAD)).h(px(1.)).bg(p.separator))
                        .children(self.panel),
                )
            });

        div()
            .relative()
            .flex_none()
            .w(px(width + SHOULDER * 2.))
            .h(px(height))
            .child(shape)
            .child(content)
    }
}

/// The field's outline: joined to the top edge by two inward curves, round at
/// its foot. With `stroke`, only its visible edge as a hairline. The curves
/// are a little flatter than a circle's, so they meet the straight edges
/// without a visible break.
fn notch(b: gpui::Bounds<Pixels>, stroke: bool) -> Option<gpui::Path> {
    let (x, y) = (b.origin.x.as_f32(), b.origin.y.as_f32());
    let (w, h) = (b.size.width.as_f32(), b.size.height.as_f32());
    let r = RADIUS.min(h / 2.).min(w / 2.);
    let s = SHOULDER;
    let k = 0.62;
    let pt = |a: f32, b: f32| point(px(a), px(b));
    let mut path = if stroke {
        gpui::PathBuilder::stroke(px(1.))
    } else {
        gpui::PathBuilder::fill()
    };
    path.move_to(pt(x - s, y));
    path.cubic_bezier_to(pt(x, y + s), pt(x - s + s * k, y), pt(x, y + s - s * k));
    path.line_to(pt(x, y + h - r));
    path.cubic_bezier_to(
        pt(x + r, y + h),
        pt(x, y + h - r + r * k),
        pt(x + r - r * k, y + h),
    );
    path.line_to(pt(x + w - r, y + h));
    path.cubic_bezier_to(
        pt(x + w, y + h - r),
        pt(x + w - r + r * k, y + h),
        pt(x + w, y + h - r + r * k),
    );
    path.line_to(pt(x + w, y + s));
    path.cubic_bezier_to(
        pt(x + w + s, y),
        pt(x + w, y + s - s * k),
        pt(x + w + s - s * k, y),
    );
    if !stroke {
        path.close();
    }
    path.build().ok()
}

/// The field at rest: a close contact shadow and a wide soft one, so it hangs
/// from the edge instead of floating over the canvas.
fn rest_depth(look: &Look) -> Vec<BoxShadow> {
    let k = if look.is_dark() { 2.6 } else { 1. };
    let s = |y: f32, blur: f32, spread: f32, a: f32| BoxShadow {
        color: look.palette.shadow.opacity((a * k).min(0.5)),
        offset: point(px(0.), px(y)),
        blur_radius: px(blur),
        spread_radius: px(spread),
        inset: false,
    };
    vec![
        s(1., 2., 0., 0.04),
        s(6., 18., -4., 0.07),
        s(14., 40., -12., 0.06),
    ]
}

/// The kit's text editor dressed for the field.
pub fn field_input(state: &Entity<InputState>) -> Input {
    Input::new(state)
        .appearance(false)
        .px_0()
        .py_0()
        .h(text::TITLE3.line)
        .text_size(text::TITLE3.size)
        .line_height(text::TITLE3.line)
        .aria_label("Search, open or ask")
}

/// The bar with the text: the search glyph, what is typed, and at its end a
/// key hint or a way to clear it.
pub fn input_bar(input: impl IntoElement, focused: bool, end: Option<AnyElement>) -> AnyElement {
    InputBar {
        input: input.into_any_element(),
        focused,
        end,
    }
    .into_any_element()
}

#[derive(IntoElement)]
struct InputBar {
    input: AnyElement,
    focused: bool,
    end: Option<AnyElement>,
}

impl RenderOnce for InputBar {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = cx.look().palette;
        bar()
            .child(
                Icon::new(IconName::Search)
                    .size(size::ICON)
                    .color(if self.focused {
                        p.text.secondary
                    } else {
                        p.text.tertiary
                    }),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_color(p.text.primary)
                    .child(self.input),
            )
            .children(self.end)
    }
}

fn bar() -> gpui::Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(space::S8)
        .h(px(BAR))
        .pl(px(LEAD))
        .pr(space::S8)
}

/// The bar over an open page at rest: the page's mark and its address, the
/// site plain and the rest quieter, cut in the middle when it is long.
pub fn address_bar(glyph: Glyph, host: SharedString, rest: SharedString) -> AnyElement {
    AddressBar { glyph, host, rest }.into_any_element()
}

#[derive(IntoElement)]
struct AddressBar {
    glyph: Glyph,
    host: SharedString,
    rest: SharedString,
}

impl RenderOnce for AddressBar {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = cx.look().palette;
        bar()
            .justify_center()
            .px(px(LEAD))
            .cursor_text()
            .child(self.glyph.render(size::ICON, p.text.secondary))
            .child(
                div()
                    .flex()
                    .min_w_0()
                    .text_step(text::BODY)
                    .child(
                        div()
                            .flex_none()
                            .text_color(p.text.primary)
                            .medium()
                            .child(self.host),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_ellipsis_middle()
                            .text_color(p.text.tertiary)
                            .child(self.rest),
                    ),
            )
    }
}

/// A run as the field says it in one line.
#[derive(Clone)]
pub struct RunLine {
    pub state: AgentState,
    /// What it does now, in plain words.
    pub step: SharedString,
    /// The pages it reads right now, newest first: favicon and host.
    pub pages: Vec<(Glyph, SharedString)>,
}

/// The bar while a run is here: its state in words, what it does now, the
/// pages it reads, and the actions that fit. With `toggle`, the line opens
/// the run below it and says whether it is open.
pub fn run_bar(
    run: RunLine,
    width: f32,
    toggle: Option<(bool, Handler)>,
    actions: Vec<AnyElement>,
) -> AnyElement {
    RunBar {
        run,
        width,
        toggle,
        actions,
    }
    .into_any_element()
}

#[derive(IntoElement)]
struct RunBar {
    run: RunLine,
    width: f32,
    toggle: Option<(bool, Handler)>,
    actions: Vec<AnyElement>,
}

impl RenderOnce for RunBar {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = cx.look().palette;
        let word = self.run.state.word();
        let label = SharedString::from(format!("{word}: {}", self.run.step));
        // The pages take the room the words leave: each needs about one page
        // width, and the words keep at least a third of the bar.
        // The pages take only the room the words leave: what it does keeps
        // at least STEP, and a page shows whole or not at all.
        let mut room = self.width
            - LEAD * 2.
            - size::ICON.as_f32()
            - word.len() as f32 * 7.5
            - (self.actions.len() + usize::from(self.toggle.is_some())) as f32
                * (size::CONTROL.as_f32() + space::S8.as_f32())
            - STEP;
        let mut pages = Vec::new();
        for (glyph, host) in self.run.pages.into_iter().take(3) {
            let w = (size::ICON_SMALL.as_f32() + space::S4.as_f32() + host.len() as f32 * 6.5)
                .min(PAGE)
                + space::S8.as_f32();
            if w > room {
                break;
            }
            room -= w;
            pages.push((glyph, host));
        }
        let open = self.toggle.as_ref().map(|(open, _)| *open);
        let summary = div()
            .id("run-line")
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .items_center()
            .gap(space::S8)
            .child(StateMark::new(self.run.state).size(size::ICON))
            .child(
                div()
                    .flex_none()
                    .text_step(text::BODY)
                    .medium()
                    .text_color(p.text.primary)
                    .child(word),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .one_line()
                    .text_step(text::BODY)
                    .text_color(p.text.secondary)
                    .child(self.run.step.clone()),
            )
            .children(pages.into_iter().enumerate().map(|(i, (glyph, host))| {
                div()
                    .id(("run-page", i))
                    .role(Role::Group)
                    .aria_label(host.clone())
                    .flex_none()
                    .max_w(px(PAGE))
                    .flex()
                    .items_center()
                    .gap(space::S4)
                    .child(glyph.render(size::ICON_SMALL, p.text.secondary))
                    .child(
                        div()
                            .min_w_0()
                            .one_line()
                            .text_step(text::CALLOUT)
                            .text_color(p.text.secondary)
                            .child(host),
                    )
            }))
            .when_some(open, |el, open| {
                el.child(
                    Icon::new(if open {
                        IconName::ArrowUp
                    } else {
                        IconName::ArrowDown
                    })
                    .size(size::ICON_SMALL)
                    .color(p.text.tertiary),
                )
            })
            .map(|el| match self.toggle {
                Some((open, h)) => el
                    .role(Role::Button)
                    .aria_label(label)
                    .aria_expanded(open)
                    .cursor_pointer()
                    .on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        h(window, cx)
                    }),
                None => el.role(Role::Status).aria_label(label),
            });
        bar().child(summary).child(
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(space::S4)
                .children(self.actions),
        )
    }
}

/// One suggestion under the field.
#[derive(Clone)]
pub struct FieldRow {
    pub glyph: Glyph,
    pub title: SharedString,
    /// The part of the title that matches what was typed, as a byte range.
    pub matched: Option<Range<usize>>,
    /// An address: cut in the middle, not at the end, when it is long.
    pub address: bool,
    /// What the row is, said at its end when it is not highlighted.
    pub kind: Option<SharedString>,
    /// A key that does it from anywhere in the field, beside the kind.
    pub key: Option<SharedString>,
    /// What Return does on it, said at its end when it is highlighted.
    pub verb: SharedString,
}

impl FieldRow {
    pub fn new(glyph: impl Into<Glyph>, title: impl Into<SharedString>) -> Self {
        Self {
            glyph: glyph.into(),
            title: title.into(),
            matched: None,
            address: false,
            kind: None,
            key: None,
            verb: "Open".into(),
        }
    }
    /// Marks where the typed words are found in the title, ignoring case.
    pub fn matching(mut self, typed: &str) -> Self {
        self.matched = find(&self.title, typed);
        self
    }
    pub fn address(mut self) -> Self {
        self.address = true;
        self
    }
    pub fn kind(mut self, kind: impl Into<SharedString>) -> Self {
        self.kind = Some(kind.into());
        self
    }
    pub fn key(mut self, key: impl Into<SharedString>) -> Self {
        self.key = Some(key.into());
        self
    }
    pub fn verb(mut self, verb: impl Into<SharedString>) -> Self {
        self.verb = verb.into();
        self
    }
}

/// Where `typed` first appears in `title`, ignoring case, as a byte range of
/// `title`. Only for letters whose case does not change their length.
pub fn find(title: &str, typed: &str) -> Option<Range<usize>> {
    let typed = typed.trim();
    if typed.is_empty() || typed.len() > title.len() {
        return None;
    }
    let lower = title.to_lowercase();
    if lower.len() != title.len() {
        return None;
    }
    let start = lower.find(&typed.to_lowercase())?;
    let end = start + typed.len();
    (title.is_char_boundary(start) && title.is_char_boundary(end)).then_some(start..end)
}

/// The suggestions: the highlight moves at once, a press does the row's
/// thing.
pub fn rows(
    rows: Vec<FieldRow>,
    highlight: usize,
    on_pick: Option<ValueHandler<usize>>,
) -> AnyElement {
    Rows {
        rows,
        highlight,
        on_pick,
    }
    .into_any_element()
}

#[derive(IntoElement)]
struct Rows {
    rows: Vec<FieldRow>,
    highlight: usize,
    on_pick: Option<ValueHandler<usize>>,
}

impl RenderOnce for Rows {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = cx.look().palette;
        let corner = radius::inset_radius(px(RADIUS), px(INSET));
        div()
            .id("field-rows")
            .role(Role::ListBox)
            .aria_label("Suggestions")
            .flex()
            .flex_none()
            .flex_col()
            .p(px(INSET))
            .children(self.rows.into_iter().enumerate().map(|(i, row)| {
                let lit = i == self.highlight;
                let on_pick = self.on_pick.clone();
                let title = match row.matched.clone() {
                    Some(range) => StyledText::new(row.title.clone()).with_highlights([(
                        range,
                        HighlightStyle {
                            font_weight: Some(FontWeight::SEMIBOLD),
                            ..Default::default()
                        },
                    )]),
                    None => StyledText::new(row.title.clone()),
                };
                // The end of a row says what it is, or on the highlighted one
                // what Return does there.
                let end = if lit {
                    div()
                        .flex()
                        .items_center()
                        .gap(space::S6)
                        .text_color(p.text.secondary)
                        .child(row.verb.clone())
                        .child(Keys("↵".into()))
                } else {
                    div()
                        .flex()
                        .items_center()
                        .gap(space::S6)
                        .children(row.kind.clone())
                        .children(row.key.clone().map(Keys))
                };
                div()
                    .id(("field-row", i))
                    .role(Role::ListBoxOption)
                    .aria_label(row.title.clone())
                    .aria_selected(lit)
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(space::S8)
                    .h(px(ROW))
                    .px(px(LEAD - INSET))
                    .rounded(corner)
                    .when(lit, |el| el.bg(p.selection.inactive))
                    .when(!lit && on_pick.is_some(), |el| {
                        el.hover(move |s| s.bg(p.control.fill))
                    })
                    .cursor_pointer()
                    .child(row.glyph.render(size::ICON, p.text.secondary))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .map(|el| {
                                if row.address {
                                    el.text_ellipsis_middle()
                                } else {
                                    el.text_ellipsis()
                                }
                            })
                            .text_step(text::BODY)
                            .text_color(p.text.primary)
                            .child(title),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_step(text::CALLOUT)
                            .text_color(p.text.tertiary)
                            .child(end),
                    )
                    .when_some(on_pick, |el, h| {
                        el.on_mouse_down(MouseButton::Left, move |_, window, cx| {
                            cx.stop_propagation();
                            window.prevent_default();
                            h(i, window, cx)
                        })
                    })
            }))
    }
}

/// The switch between searching and the agent. Tab switches; the key is
/// shown, not explained.
pub fn switch_row(agent: bool, on_agent: Option<ValueHandler<bool>>) -> AnyElement {
    let mut switch = Segmented::new(
        "field-switch",
        "Search or agent",
        vec![Segment::new("Search"), Segment::new("Agent")],
        usize::from(agent),
    )
    .compact();
    if let Some(h) = on_agent {
        switch = switch.on_change(move |i, window, cx| h(i == 1, window, cx));
    }
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(space::S6)
        .h(px(SWITCH))
        .px(px(LEAD))
        .child(switch)
        .child(Keys("Tab".into()))
        .into_any_element()
}

/// The kinds of search, under the switch while searching. They scroll
/// sideways when the field is too narrow for all of them.
pub fn modes_row(
    modes: Vec<(SharedString, bool)>,
    on_mode: Option<ValueHandler<usize>>,
) -> AnyElement {
    ModesRow { modes, on_mode }.into_any_element()
}

#[derive(IntoElement)]
struct ModesRow {
    modes: Vec<(SharedString, bool)>,
    on_mode: Option<ValueHandler<usize>>,
}

impl RenderOnce for ModesRow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let p = look.palette;
        let fill = if look.is_dark() {
            p.surface.overlay
        } else {
            p.surface.content
        };
        let chips = div()
            .id("field-modes")
            .role(Role::RadioGroup)
            .aria_label("Search mode")
            .size_full()
            .flex()
            .items_center()
            .gap(space::S2)
            .pr(space::S24)
            .overflow_x_scroll()
            .children(self.modes.into_iter().enumerate().map(|(i, (name, on))| {
                let h = self.on_mode.clone();
                let live = h.is_some();
                div()
                    .id(("field-mode", i))
                    .role(Role::RadioButton)
                    .aria_label(name.clone())
                    .aria_selected(on)
                    .flex_none()
                    .h(size::CONTROL_SMALL)
                    .px(space::S6)
                    .flex()
                    .items_center()
                    .rounded(radius::CONTROL)
                    .text_step(text::SUBHEAD)
                    .cursor_pointer()
                    .when(on, |el| {
                        el.bg(p.selection.inactive)
                            .text_color(p.text.primary)
                            .medium()
                    })
                    .when(!on, |el| el.text_color(p.text.secondary))
                    .when(!on && live, |el| {
                        el.hover(move |s| s.bg(p.control.fill).text_color(p.text.primary))
                    })
                    .when_some(h, |el, h| {
                        el.on_mouse_down(MouseButton::Left, move |_, window, cx| {
                            cx.stop_propagation();
                            window.prevent_default();
                            h(i, window, cx)
                        })
                    })
                    .child(name)
            }));
        // Kinds past the edge fade out before it, so the row reads as one
        // that goes on.
        div()
            .relative()
            .flex_none()
            .h(px(MODES))
            .mx(px(LEAD) - space::S6)
            .overflow_hidden()
            .child(chips)
            .child(
                div()
                    .absolute()
                    .top_0()
                    .right_0()
                    .h_full()
                    .w(space::S24)
                    .bg(gpui::linear_gradient(
                        90.,
                        gpui::linear_color_stop(fill.opacity(0.), 0.),
                        gpui::linear_color_stop(fill, 1.),
                    )),
            )
    }
}

/// A one-line notice inside the field: being offline, or what cannot be done
/// from here.
pub fn note_row(icon: IconName, words: impl Into<SharedString>) -> AnyElement {
    NoteRow {
        icon,
        words: words.into(),
    }
    .into_any_element()
}

#[derive(IntoElement)]
struct NoteRow {
    icon: IconName,
    words: SharedString,
}

impl RenderOnce for NoteRow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = cx.look().palette;
        div()
            .id("field-note")
            .role(Role::Status)
            .aria_label(self.words.clone())
            .flex()
            .flex_none()
            .items_center()
            .gap(space::S8)
            .h(px(NOTE))
            .px(px(LEAD))
            .child(Icon::new(self.icon).size(size::ICON).color(p.text.tertiary))
            .child(
                div()
                    .min_w_0()
                    .one_line()
                    .text_step(text::CALLOUT)
                    .text_color(p.text.secondary)
                    .child(self.words),
            )
    }
}

/// What a run opened from the field says: what was asked, then what it has
/// to add, and a line to steer it while it works.
#[derive(Clone)]
pub struct RunDetail {
    pub asked: SharedString,
    pub detail: Option<SharedString>,
}

/// The run opened from the field, and its height at `width`.
pub fn run_panel(
    run: RunDetail,
    width: f32,
    steer: Option<AnyElement>,
    actions: Vec<AnyElement>,
    cx: &App,
) -> (AnyElement, f32) {
    let inner = px(width - LEAD * 2.);
    // The words are wrapped as they will be drawn, so the panel is as tall
    // as what it holds.
    let lines = |words: &str, step: crate::look::TextStep, max: usize| -> f32 {
        let mut wrapper = cx
            .text_system()
            .line_wrapper(gpui::font(text::family()), step.size);
        let fragments = [gpui::LineFragment::text(words)];
        let breaks = wrapper
            .wrap_line(&fragments, inner, gpui::IndentAdjustment::NoIndent)
            .count();
        (breaks + 1).min(max) as f32
    };
    let asked = lines(&run.asked, text::READING, 3);
    let detail = run.detail.as_ref().map(|d| lines(d, text::BODY, 3));
    let s12 = space::S12.as_f32();
    let h = s12
        + text::SUBHEAD.line.as_f32()
        + space::S4.as_f32()
        + asked * text::READING.line.as_f32()
        + detail.map_or(0., |n| space::S6.as_f32() + n * text::BODY.line.as_f32())
        + if steer.is_some() {
            s12 + size::CONTROL_LARGE.as_f32()
        } else {
            0.
        }
        + if actions.is_empty() {
            0.
        } else {
            s12 + size::CONTROL.as_f32()
        }
        + s12
        + INSET;
    let el = RunPanel {
        run,
        steer,
        actions,
        height: h,
    };
    (el.into_any_element(), h)
}

#[derive(IntoElement)]
struct RunPanel {
    run: RunDetail,
    steer: Option<AnyElement>,
    actions: Vec<AnyElement>,
    height: f32,
}

impl RenderOnce for RunPanel {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = cx.look().palette;
        div()
            .flex()
            .flex_none()
            .flex_col()
            .h(px(self.height))
            .px(px(LEAD))
            .pt(space::S12)
            .child(
                div()
                    .text_step(text::SUBHEAD)
                    .text_color(p.text.tertiary)
                    .child("You asked"),
            )
            .child(
                div()
                    .mt(space::S4)
                    .text_step(text::READING)
                    .text_color(p.text.primary)
                    .clamp_lines(3)
                    .child(self.run.asked),
            )
            .children(self.run.detail.map(|d| {
                div()
                    .mt(space::S6)
                    .text_step(text::BODY)
                    .text_color(p.text.secondary)
                    .clamp_lines(3)
                    .child(d)
            }))
            .children(self.steer.map(|s| div().mt(space::S12).child(s)))
            .when(!self.actions.is_empty(), |el| {
                el.child(
                    div()
                        .mt(space::S12)
                        .flex()
                        .items_center()
                        .justify_end()
                        .gap(space::S8)
                        .children(self.actions),
                )
            })
    }
}

/// The line to steer a working run: what it is told takes effect after the
/// current step.
pub fn steer_line(input: impl IntoElement, send: AnyElement) -> AnyElement {
    SteerLine {
        input: input.into_any_element(),
        send,
    }
    .into_any_element()
}

#[derive(IntoElement)]
struct SteerLine {
    input: AnyElement,
    send: AnyElement,
}

impl RenderOnce for SteerLine {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let p = look.palette;
        div()
            .h(size::CONTROL_LARGE)
            .pl(space::S8)
            .pr(space::S2)
            .rounded(radius::BUTTON)
            .bg(p.control.fill)
            .flex()
            .items_center()
            .gap(space::S4)
            .text_step(text::BODY)
            .child(div().flex_1().min_w_0().child(self.input))
            .child(self.send)
    }
}

/// A handler from a closure, for the parts' callbacks.
pub fn handler(f: impl Fn(&mut Window, &mut App) + 'static) -> Handler {
    Rc::new(f)
}

/// A value handler from a closure, for the parts' callbacks.
pub fn value_handler<T: 'static>(
    f: impl Fn(T, &mut Window, &mut App) + 'static,
) -> ValueHandler<T> {
    Rc::new(f)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_width_does_not_depend_on_what_the_field_shows() {
        assert_eq!(width(1200., 140.), MAX);
        assert_eq!(width(660., 144.), 372.);
        assert_eq!(width(500., 144.), MIN.min(500. - SHOULDER * 2. - 16.));
        // Never wider than the content leaves room for.
        assert!(width(300., 0.) <= 300. - SHOULDER * 2.);
    }

    #[test]
    fn matches_ignore_case_and_stay_on_character_boundaries() {
        assert_eq!(find("Flights to Lisbon", "lisbon"), Some(11..17));
        assert_eq!(find("Flights", ""), None);
        assert_eq!(find("Straße", "SS"), None);
        assert_eq!(find("café menu", "menu"), Some(6..10));
    }

    #[test]
    fn a_close_fades_from_where_the_open_reached() {
        let mut m = Motion::default();
        m.aim(200., true);
        assert_eq!(m.shown(), 1.);
        m.aim(BAR, false);
        assert_eq!(m.shown(), 1.);
        let mut now = Instant::now();
        while m.step(now) {
            now += std::time::Duration::from_secs_f32(1. / 60.);
        }
        assert_eq!(m.shown(), 0.);
        assert_eq!(m.height(), BAR);
    }
}
