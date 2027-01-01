//! What a card looks like on the canvas: the library's cards, drawn straight
//! onto the window so that hundreds of them move as one.

use std::{cell::RefCell, rc::Rc, sync::Arc};

use gpui::{
    div, fill, point, px, size as area, AnyElement, App, Bounds, Context, Corners, FontWeight,
    Hsla, InteractiveElement as _, IntoElement, MouseButton, ParentElement, Pixels, RenderImage,
    SharedString, Styled, Window,
};
use zephium_canvas::model::{Point, Rect};
use zephium_canvas::{CardFrame, Shape};
use zephium_ui::maker::MakerMark;
use zephium_ui::material::{mix, round_off, Edge, Outline, Reach, Relief};
use zephium_ui::parts::ground::paint_link;
use zephium_ui::parts::{card, Button, ButtonSize, RunMark, RunState, Turning, Typed as _};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{line, motion, radius, size, space, text, ActiveLook as _, Look, Step};

mod table;

use super::{bounds, Board, Face, Kind};
use crate::shell::menu::Subject;
use crate::shell::{head, paint, CardId, Shell};

/// The smallest a name is drawn, however far the view draws back.
fn least_text() -> Pixels {
    text::caption().size
}
/// Lines of text smaller than this are drawn as bars.
fn least_line() -> Pixels {
    space::s6()
}
/// The least a card measures, in heights of its name, to show one.
const NAMED: (f32, f32) = (3.2, 2.6);
/// The same in heights of the line with it. A smaller page is all picture.
const BODY: f32 = 3.5;
/// The most lines of a note that are drawn from afar: as many as a document
/// has room for.
const LINES: usize = 32;

/// Only the lines a closed card can show. A long pasted line must not
/// allocate the whole note again on every frame.
#[derive(Clone, Debug)]
pub struct NotePreview {
    heading: bool,
    /// It is a table, and is drawn as one.
    table: Option<Rc<table::Afar>>,
    lines: Arc<[SharedString]>,
    /// Its lines in the rows they need, for the width they were broken at.
    rows: Rc<RefCell<Option<(Pixels, Rows)>>>,
    #[cfg(all(debug_assertions, feature = "check-app"))]
    pub text: SharedString,
}

/// Each row, and whether something of its own begins with it.
type Rows = Rc<[(SharedString, bool)]>;

impl NotePreview {
    /// They break at the same words from near and from far, and are measured
    /// once.
    fn rows(&self, room: Pixels, cx: &App) -> Rows {
        const MOST: usize = 40;
        let mut kept = self.rows.borrow_mut();
        if let Some((at, rows)) = kept.as_ref()
            && (*at - room).abs() < px(1.)
        {
            return rows.clone();
        }
        let body = text::reading();
        let mut font = gpui::font(text::family());
        font.weight = FontWeight(body.weight);
        let mut wrapper = cx.text_system().line_wrapper(font, body.size);
        let mut rows = vec![];
        let mut long = false;
        for line in self.lines.iter() {
            let whole = [gpui::LineFragment::text(line)];
            let ends = wrapper.wrap_line(&whole, room, Default::default());
            let ends: Vec<_> = ends.map(|end| end.ix).take(MOST).collect();
            let apart = !rows.is_empty() && (long || !ends.is_empty());
            long = !ends.is_empty();
            let mut from = 0;
            for end in ends.into_iter().chain([line.len()]) {
                let words = line[from..end].trim().to_owned();
                rows.push((words.into(), apart && from == 0));
                from = end;
            }
            if rows.len() >= MOST {
                break;
            }
        }
        let rows = Rows::from(rows);
        *kept = Some((room, rows.clone()));
        rows
    }
}

impl From<&SharedString> for NotePreview {
    fn from(text: &SharedString) -> Self {
        let lines = text
            .lines()
            .skip(1)
            // From afar a note is its words: neither a picture nor the signs
            // a line begins with are any.
            .filter(|l| !l.trim().is_empty() && !l.starts_with("!["))
            .take(LINES)
            .map(|line| {
                let line = &line[zephium_host::product::words::lead(line).mark.len()..];
                zephium_host::product::paragraph(&line[..line.floor_char_boundary(2048)])
                    .into_iter()
                    .map(|run| run.text)
                    .collect::<String>()
                    .into()
            })
            .collect();
        Self {
            heading: text.starts_with("# "),
            table: table::Afar::of(text).map(Rc::new),
            lines,
            rows: Rc::default(),
            #[cfg(all(debug_assertions, feature = "check-app"))]
            text: text.clone(),
        }
    }
}

/// Where the parts of a card lie, on its way from the canvas to the whole view.
pub(super) struct Plan {
    /// How near it is, and how far it is open.
    near: f32,
    open: f32,
    pub card: Bounds<Pixels>,
    pub corner: Pixels,
    /// The height of the line with its name, and whether the name fits.
    head: Pixels,
    named: bool,
    /// Where its page shows, with its corner.
    pub pane: Bounds<Pixels>,
    pane_corner: Pixels,
}

fn between(from: Pixels, to: Pixels, part: f32) -> Pixels {
    from + (to - from) * part
}

/// `at` on whole dots of the screen, where a page leaves no seam beside its
/// card.
fn whole(at: Bounds<Pixels>, dot: f32) -> Bounds<Pixels> {
    let on = |v: Pixels| px((f32::from(v) / dot).round() * dot);
    let (from, to) = (at.origin, at.bottom_right());
    Bounds::from_corners(point(on(from.x), on(from.y)), point(on(to.x), on(to.y)))
}

/// The most a page is high between its place in a card and the whole view, as
/// a part of its width.
pub(in crate::shell) fn highest(card: Point, view: Point) -> f32 {
    let (rim, head) = (f32::from(card::frame()), f32::from(card::head()));
    let on_card = (card.y - head - rim) / (card.x - rim * 2.).max(1.);
    let open = (view.y - f32::from(head::bar())) / view.x.max(1.);
    on_card.max(open)
}

impl Plan {
    pub fn of(frame: &CardFrame) -> Self {
        let (near, open) = (frame.scale, frame.opening);
        let mut at = bounds(frame.bounds);
        at.origin.y -= px(motion::lift_by() * frame.lift);
        Self::at(at, near, open, frame.pixel)
    }

    pub(super) fn at(at: Bounds<Pixels>, near: f32, open: f32, pixel: f32) -> Self {
        let at = whole(at, pixel);
        let least = size::badge();
        let named = at.size.width > least * NAMED.0
            && at.size.height > least * NAMED.1
            && at.size.height > card::head() * near * BODY;
        let rim = card::frame() * near;
        let head = if named {
            (card::head() * near).max(least)
        } else {
            rim
        };
        let corner = radius::card() * near;
        let inside = rim * (1. - open);
        let head = between(head, head::bar(), open);
        let pane = Bounds::new(
            at.origin + point(inside, head),
            area(
                (at.size.width - inside * 2.).max(px(1.)),
                (at.size.height - head - inside).max(px(1.)),
            ),
        );
        Self {
            near,
            open,
            card: at,
            corner: between(corner, radius::well(), open),
            head,
            named,
            pane: whole(pane, pixel),
            pane_corner: (card::pane_corner() * near).max(px(1.)) * (1. - open),
        }
    }

    fn text(&self, step: Step) -> Pixels {
        (step.size * self.near).max(least_text()).min(step.size)
    }

    /// The middle of the line with its name.
    fn middle(&self) -> Pixels {
        self.card.top() + self.head / 2.
    }

    /// The room at the ends of that line, and the side of a mark in it.
    fn ends(&self) -> Pixels {
        ((space::s8() + space::s2()) * self.near).max(space::s6())
    }
    fn mark(&self) -> Pixels {
        (size::mark() * self.near).clamp(least_text(), size::mark())
    }
}

/// Text on one line around `middle`.
#[derive(Clone)]
struct Words {
    words: SharedString,
    at: (Pixels, Pixels),
    size: Pixels,
    weight: FontWeight,
    ink: Hsla,
    room: Pixels,
}

impl Words {
    fn paint(self, window: &mut Window, cx: &mut App) {
        self.paint_wide(window, cx);
    }

    /// Paints it and says how wide it came out.
    fn paint_wide(self, window: &mut Window, cx: &mut App) -> Pixels {
        /// Half the height of a line in its letters' size.
        const RISE: f32 = 0.65;
        let style = paint::Text {
            size: f32::from(self.size),
            weight: self.weight,
            color: self.ink,
            max: f32::from(self.room),
        };
        let at = point(self.at.0, self.at.1 - self.size * RISE);
        px(paint::line(window, cx, self.words, at, style))
    }
}

fn site_mark(icon: Arc<RenderImage>, at: Bounds<Pixels>, window: &mut Window) {
    let corners = Corners::all(radius::mark() * (at.size.width / size::icon_m()));
    let _ = window.paint_image(at, at, corners, icon, 0, false);
}

/// The body of a card: its shadow, its ground and, once it is drawn on, its
/// lit edge with [`edge`].
fn ground(plan: &Plan, frame: &CardFrame, look: &Look, window: &mut Window) {
    let lies = 1. - plan.open;
    if lies > 0. {
        let mut shadow = look.lifted(frame.lift);
        for cast in &mut shadow {
            cast.color = cast.color.opacity(lies);
            cast.offset = point(cast.offset.x * plan.near, cast.offset.y * plan.near);
            cast.blur_radius *= plan.near;
            cast.spread_radius *= plan.near;
        }
        paint::shadows(window, plan.card, plan.corner, &shadow);
    }
    let tone = mix(look.tone.raised, look.tone.well, plan.open);
    window.paint_quad(fill(plan.card, tone).corner_radii(plan.corner));
}

fn edge(plan: &Plan, frame: &CardFrame, written: bool, look: &Look, window: &mut Window) {
    let lies = 1. - plan.open;
    if lies <= 0. {
        return;
    }
    let held = 1. + (look.edge.hover_gain - 1.) * frame.lift;
    let over = if frame.over { look.edge.hover_gain } else { 1. };
    let lit = look.edge(Relief::Raised, Reach::Panel);
    Outline::rounded(plan.card, plan.corner).paint(&lit.gain(held.max(over) * lies), window);
    if plan.open > 0. || written || !(frame.selected || frame.focused) {
        return;
    }
    let out = line::focus() + line::focus_gap();
    let ink = if frame.selected {
        look.focus
    } else {
        look.focus.opacity(0.5)
    };
    Outline::rounded(plan.card.dilate(out), plan.corner + out)
        .paint(&Edge::closed(ink, line::focus()), window);
}

/// The line at its head: what it is, its name, and what is wrong with it.
fn name(
    plan: &Plan,
    face: &Face,
    icon: Option<Arc<RenderImage>>,
    (loads, stopped): (bool, Option<&'static str>),
    look: &Look,
    window: &mut Window,
    cx: &mut App,
) {
    let seen = 1. - plan.open;
    if !plan.named || seen <= 0. {
        return;
    }
    let (ends, side, middle) = (plan.ends(), plan.mark(), plan.middle());
    let mut x = plan.card.left() + ends;
    let place = Bounds::new(point(x, middle - side / 2.), area(side, side));
    match icon {
        // What lies over the card turns in its place.
        _ if loads => {}
        _ if face.pdf => Sign::Pdf.paint(
            x,
            middle,
            side,
            look.ink.secondary.opacity(seen),
            window,
            cx,
        ),
        Some(icon) => site_mark(icon, place, window),
        None => {
            let ink = look.ink.secondary.opacity(seen);
            Sign::Page.paint(x, middle, side, ink, window, cx);
        }
    }
    x += side + space::s8() * plan.near.max(0.7);
    let size = plan.text(text::small());
    let mut right = plan.card.right() - ends;
    if let Some(words) = stopped {
        let room = size * words.chars().count() as f32 * 0.6;
        right -= room;
        Words {
            words: words.into(),
            at: (right, middle),
            size,
            weight: FontWeight::NORMAL,
            ink: look.ink.tertiary.opacity(seen),
            room,
        }
        .paint(window, cx);
        right -= space::s8();
    }
    Words {
        words: face.title.clone(),
        at: (x, middle),
        size,
        weight: FontWeight::NORMAL,
        ink: look.ink.primary.opacity(seen),
        room: right - x,
    }
    .paint(window, cx);
}

/// A page of which there is no picture yet: its site's icon on the site's
/// colour, or the first letter of the site.
#[derive(Clone)]
pub(super) struct Unseen {
    pdf: bool,
    icon: Option<Arc<RenderImage>>,
    colour: Option<Hsla>,
    letter: Option<SharedString>,
    /// Why there is none.
    why: Option<SharedString>,
}

impl Unseen {
    pub fn of(board: &Board, id: CardId, face: &Face) -> Self {
        let icon = board.icon(id, face.site.as_deref());
        let first = |site: &String| site.chars().find(|c| c.is_alphanumeric());
        Self {
            pdf: face.pdf,
            colour: icon.as_ref().and_then(|icon| board.icons.colour(icon)),
            letter: (face.site.as_ref().and_then(first))
                .map(|c| c.to_uppercase().to_string().into()),
            icon,
            why: board.halted.get(&id).cloned(),
        }
    }

    /// `near` is how large the card is drawn against its own size.
    pub fn paint(
        self,
        at: Bounds<Pixels>,
        corner: Pixels,
        near: f32,
        look: &Look,
        window: &mut Window,
        cx: &mut App,
    ) {
        let ground = match self.colour {
            Some(colour) => mix(look.tone.raised, colour, look.accent.wash.a),
            None => mix(look.tone.raised, look.ink.primary, look.fill.quiet.a),
        };
        window.paint_quad(fill(at, ground).corner_radii(corner));
        let side = (size::control_l() * near).clamp(space::s12(), size::control_l());
        let said = text::body();
        let (size, line) = (said.size * near, said.line * near);
        let why = self.why.filter(|_| size >= least_line());
        let told = why.is_some();
        // The sign and the words stand in the middle together.
        let rise = why.as_ref().map_or(px(0.), |_| line);
        let middle = at.center() - point(px(0.), rise);
        if let Some(words) = why {
            let mut told = Words {
                words,
                at: (at.left(), middle.y + side / 2. + line),
                size,
                weight: FontWeight(said.weight),
                ink: gpui::transparent_black(),
                room: at.size.width - space::s24() * near,
            };
            let wide = told.clone().paint_wide(window, cx);
            told.at.0 = at.center().x - wide / 2.;
            told.ink = look.ink.secondary;
            told.paint(window, cx);
        }
        let place = Bounds::new(middle - point(side / 2., side / 2.), area(side, side));
        if self.pdf {
            return Sign::Pdf.paint(
                place.left(),
                place.center().y,
                side,
                look.ink.tertiary,
                window,
                cx,
            );
        }
        if let Some(icon) = self.icon {
            return site_mark(icon, place, window);
        }
        // A letter says whose it is, where the words do not.
        let Some(letter) = self.letter.filter(|_| !told) else {
            let (x, middle) = (place.left(), place.center().y);
            return Sign::Page.paint(x, middle, side, look.ink.tertiary, window, cx);
        };
        paint::letter(window, cx, letter, middle, side, look.ink.secondary);
    }
}

fn note(plan: &Plan, face: &Face, look: &Look, window: &mut Window, cx: &mut App) {
    if let Some(table) = face.body.as_ref().and_then(|body| body.table.clone()) {
        return table.paint(plan, look, window, cx);
    }
    let pad = (plan.card.size.width * crate::shell::note::MARGIN).max(space::s6());
    let room = plan.card.size.width - pad * 2.;
    let (x, foot) = (plan.card.left() + pad, plan.card.bottom() - pad);
    let title = if face.body.as_ref().is_some_and(|p| p.heading) {
        text::heading()
    } else {
        text::reading()
    };
    let high = plan.card.size.height;
    // One of a single line is as low as that line. From afar its name stands in
    // the middle and gives up a little of its size before it goes.
    let size = plan.text(title).min(high * 0.75);
    if room < size || size < least_line() {
        return;
    }
    let line = title.line * (size / title.size);
    let mut y = match pad * 2. + line > high {
        true => plan.card.center().y,
        false => plan.card.top() + pad + line / 2.,
    };
    Words {
        words: face.title.clone(),
        at: (x, y),
        size,
        weight: FontWeight(title.weight),
        ink: look.ink.primary,
        room,
    }
    .paint(window, cx);
    y += title.line * (size / title.size) / 2. + space::s6() * plan.near;
    let body = text::reading();
    let (size, high) = (body.size * plan.near, body.line * plan.near);
    // A little less than there is, for letters are not the same width at
    // every size.
    let across = room / plan.near.max(0.01) * 0.97;
    let rows = face.body.as_ref().map(|body| body.rows(across, cx));
    let rows = rows.as_deref().unwrap_or_default();
    let gap = space::s6() * plan.near;
    for (i, (words, apart)) in rows.iter().enumerate() {
        if *apart {
            y += gap;
        }
        if y + high > foot {
            break;
        }
        let middle = y + high / 2.;
        let next = rows.get(i + 1);
        let last = next.is_some_and(|(_, apart)| {
            let gap = if *apart { gap } else { px(0.) };
            y + high + gap + high > foot
        });
        let words = match last {
            true => format!("{}…", words.trim_end_matches(['.', ',', ':', ';'])).into(),
            false => words.clone(),
        };
        if size >= least_line() {
            Words {
                words,
                at: (x, middle),
                size,
                weight: FontWeight(body.weight),
                ink: look.ink.primary,
                room,
            }
            .paint(window, cx);
        } else {
            let wide = (size * words.chars().count() as f32 * 0.5).min(room);
            let bar = Bounds::new(point(x, middle - size * 0.3), area(wide, size * 0.6));
            window.paint_quad(fill(bar, look.fill.quiet_on).corner_radii(size * 0.3));
        }
        y += high;
    }
}

fn file(
    plan: &Plan,
    face: &Face,
    about: &SharedString,
    look: &Look,
    window: &mut Window,
    cx: &mut App,
) {
    let near = plan.near;
    let pad = (space::s12() * near).max(space::s6());
    let tile = (size::control_l() * near).min(plan.card.size.height - pad);
    let at = point(plan.card.left() + pad, plan.card.center().y - tile / 2.);
    let place = Bounds::new(at, area(tile, tile));
    let corner = radius::inner(radius::card(), space::s8()) * near;
    window.paint_quad(fill(place, look.fill.quiet).corner_radii(corner));
    let sign = if face.title.to_lowercase().ends_with(".pdf") {
        Sign::Pdf
    } else {
        Sign::File
    };
    let side = tile * (size::icon_l() / size::control_l());
    let x = place.center().x - side / 2.;
    sign.paint(x, place.center().y, side, look.ink.secondary, window, cx);
    let x = place.right() + pad;
    let room = plan.card.right() - pad - x;
    let size = plan.text(text::label());
    let small = text::small();
    // Two lines while there is room for both.
    let two = plan.card.size.height > size * 3.2 && !about.is_empty();
    let middle = plan.card.center().y;
    let rise = if two { size * 0.7 } else { px(0.) };
    Words {
        words: face.title.clone(),
        at: (x, middle - rise),
        size,
        weight: FontWeight::MEDIUM,
        ink: look.ink.primary,
        room,
    }
    .paint(window, cx);
    if two {
        Words {
            words: about.clone(),
            at: (x, middle + size * 0.75),
            size: size * (small.size / text::label().size),
            weight: FontWeight::NORMAL,
            ink: look.ink.tertiary,
            room,
        }
        .paint(window, cx);
    }
}

fn picture(
    plan: &Plan,
    shown: Option<Arc<RenderImage>>,
    look: &Look,
    window: &mut Window,
    cx: &App,
) {
    let Some(shown) = shown else {
        window.paint_quad(fill(plan.card, look.fill.quiet).corner_radii(plan.corner));
        let side = (size::control_s() * plan.near).clamp(space::s12(), size::control_s());
        let (x, middle) = (plan.card.center().x - side / 2., plan.card.center().y);
        Sign::Picture.paint(x, middle, side, look.ink.tertiary, window, cx);
        return;
    };
    if plan.open > 0. {
        // Open, it stands whole under the line, with air around it.
        let air = space::s16() * plan.open;
        let at = plan.pane.inset(air);
        paint::contain(window, at, plan.corner, shown);
    } else {
        paint::cover(window, plan.card, Corners::all(plan.corner), shown);
    }
}

/// Paints a card. `live` paints its page and says whether it did; `writes`
/// says that a note draws its own words, `written` that the keyboard is in it.
pub(super) fn paint_card(
    frame: &CardFrame,
    face: &Face,
    board: &Board,
    live: impl FnOnce(&mut Window, &mut App) -> bool,
    (writes, written): (bool, bool),
    window: &mut Window,
    cx: &mut App,
) {
    let look = cx.look();
    let plan = Plan::of(frame);
    let id = CardId::from(frame.id);
    ground(&plan, frame, &look, window);
    match &face.kind {
        Kind::Page => {
            let icon = board.icon(id, face.site.as_deref());
            let halted = board.halted.get(&id);
            let stopped = match (board.crashed.contains(&id), halted) {
                (true, _) => Some("Stopped"),
                // Without a picture it is told where the page would be.
                (_, Some(_)) if board.media.picture(id).is_some() => Some("Didn’t load"),
                _ => None,
            };
            let state = (board.loading.contains(&id), stopped);
            name(&plan, face, icon, state, &look, window, cx);
            let corner = plan.pane_corner;
            if live(window, cx) {
                // Its upper corners are square; the card closes over them.
                if plan.open < 1. {
                    round_off(plan.pane, corner, look.tone.raised, window);
                }
            } else {
                match board.media.picture(id) {
                    Some(shown) if face.pdf => {
                        paint::first_page(window, plan.pane, Corners::all(corner), shown)
                    }
                    Some(shown) => paint::cover(window, plan.pane, Corners::all(corner), shown),
                    None => {
                        let unseen = Unseen::of(board, id, face);
                        unseen.paint(plan.pane, corner, plan.near, &look, window, cx);
                    }
                }
            }
            let lies = card::pane_edge(&look).gain(1. - plan.open);
            if plan.open < 1. {
                Outline::rounded(plan.pane, corner).paint(&lies, window);
            }
        }
        Kind::Calendar | Kind::Note if !writes => note(&plan, face, &look, window, cx),
        Kind::Calendar | Kind::Note | Kind::Task(..) => {}
        Kind::Image => picture(&plan, board.media.picture(id), &look, window, cx),
        Kind::File { size } => file(&plan, face, size, &look, window, cx),
    }
    edge(&plan, frame, written, &look, window);
}

/// What lies over a card and moves by itself: a page on its way, and what an
/// agent does here.
pub(super) fn over(frame: &CardFrame, face: &Face, board: &Board, cx: &App) -> Option<AnyElement> {
    let id = CardId::from(frame.id);
    let plan = Plan::of(frame);
    if let Kind::Task(task, pin, shell) = &face.kind {
        return Some(task_face(
            id,
            *task,
            pin.as_deref(),
            shell.clone(),
            &plan,
            cx,
        ));
    }
    if !plan.named || plan.open > 0. {
        return None;
    }
    let look = cx.look();
    let loads = face.kind == Kind::Page && board.loading.contains(&id);
    let run = board.runs.get(&id);
    let used = board.in_use == Some(id);
    // One that lies in an answer is used as it is.
    let beside = board.read.contains(&id);
    let tools = face.kind == Kind::Page
        && plan.head >= size::badge()
        && (used && !beside || frame.over && run.is_none());
    let watching = board.watches.get(&id).filter(|_| run.is_none() && !tools);
    let maker = board.makers.get(&id).filter(|_| run.is_none() && !tools);
    let devices = board.devices.get(&id);
    let interrupted = board.interruptions.get(&id);
    if devices.is_none()
        && interrupted.is_none()
        && watching.is_none()
        && maker.is_none()
        && !loads
        && run.is_none()
        && !tools
    {
        return None;
    }
    let rise = px(motion::lift_by() * frame.lift);
    let line = div()
        .absolute()
        .top(-rise)
        .left_0()
        .w_full()
        .h(plan.head)
        .px(plan.ends())
        .flex()
        .items_center()
        .children(loads.then(|| RunMark::new(RunState::Working(Turning::Going)).size(plan.mark())))
        .child(div().flex_1())
        .children(interrupted.map(|line| {
            div()
                .min_w_0()
                .one_line()
                .bg(look.tone.raised)
                .px(space::s4())
                .step(text::small())
                .text_size(plan.text(text::small()))
                .text_color(look.ink.secondary)
                .child(line.words)
        }))
        .children(
            devices
                .and_then(|signs| signs.draw(plan.mark(), &look))
                .map(|marks| div().bg(look.tone.raised).px(space::s4()).child(marks)),
        )
        .children(watching.map(|value| {
            div()
                .max_w(plan.card.size.width / 2.)
                .bg(look.tone.raised)
                .pl(space::s8())
                .flex()
                .items_center()
                .gap(space::s4())
                .child(
                    zephium_ui::sign::Glyph::new(Sign::Show)
                        .size(plan.mark())
                        .color(look.ink.secondary),
                )
                .child(
                    div()
                        .min_w_0()
                        .one_line()
                        .step(text::small())
                        .text_size(plan.text(text::small()))
                        .text_color(look.ink.secondary)
                        .child(value.clone()),
                )
        }))
        .children(maker.map(|maker| {
            // The card's name goes on under it.
            let ground = div().flex_none().bg(look.tone.raised).pl(space::s8());
            ground.child(MakerMark::new(*maker).size(plan.mark()))
        }))
        .children(tools.then(|| tools_for(id, beside, plan.head, board, &look, cx)))
        .children(run.map(|(state, words)| {
            let state = run_state(*state);
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(space::s6())
                .max_w(plan.card.size.width / 2.)
                .pl(space::s8())
                // The card's name goes on under it.
                .bg(look.tone.raised)
                .child(
                    div()
                        .min_w_0()
                        .one_line()
                        .step(text::small())
                        .text_size(plan.text(text::small()))
                        .text_color(look.ink.secondary)
                        .child(words.clone()),
                )
                .child(crate::shell::creature::works(
                    state,
                    plan.mark() * (size::icon_l() / size::icon_m()),
                ))
        }));
    Some(overlay_root(frame.id).child(line).into_any_element())
}

// Overlays are prepainted as sibling roots, outside the card's own id scope.
fn overlay_root(id: u128) -> gpui::Stateful<gpui::Div> {
    let mut key = [0; 20];
    key[..4].copy_from_slice(b"over");
    key[4..].copy_from_slice(&id.to_be_bytes());
    div().id(key).size_full()
}

#[test]
fn identical_device_marks_on_different_cards_have_distinct_parents() {
    let parent = |id| gpui::Element::id(&overlay_root(id)).unwrap();
    assert_ne!(parent(7), parent((1 << 96) | 7));
    assert_ne!(parent(7), parent(8));
    assert_eq!(parent(7), parent(7));
}

/// What one does with a page that lies on the canvas. It is used by a click
/// into it. One that lies in an answer goes with the answer.
fn tools_for(
    id: CardId,
    in_answer: bool,
    high: Pixels,
    board: &Board,
    look: &Look,
    cx: &App,
) -> impl IntoElement {
    type Act = fn(&mut Shell, CardId, &mut Window, &mut Context<Shell>);
    let tool = |key: &'static str, sign, name: &'static str, act: Act| {
        let shell = board.shell.clone();
        Button::icon(key, sign, name)
            .size(ButtonSize::Small)
            .help(name)
            .help_above()
            .on_press(move |window, cx| {
                let _ = shell.update(cx, |this, cx| act(this, id, window, cx));
            })
    };
    let back = board.shell.read_with(cx, |shell, _| shell.goes_back(id));
    div()
        .flex()
        .flex_none()
        .items_center()
        // Inside the card's own edge.
        .h(high - line::edge() * 4.)
        .pl(space::s8())
        // The card's name goes on under it.
        .bg(look.tone.raised)
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .children(back.unwrap_or_default().then(|| {
            tool("page-back", Sign::Back, "Back", |this, id, _, _| {
                this.travel(id, false)
            })
        }))
        .child(tool(
            "page-reload",
            Sign::Reload,
            "Reload",
            |this, id, window, cx| this.reload_page(id, false, window, cx),
        ))
        .children((!in_answer).then(|| {
            tool(
                "page-split",
                Sign::Split,
                "Side by side with…",
                |this, id, window, cx| {
                    let at = window.mouse_position();
                    this.open_menu(Subject::Beside(id), at, window, cx);
                },
            )
        }))
        .child(tool(
            "page-open",
            Sign::Whole,
            "Open",
            |this, id, window, cx| this.open_card(id, window, cx),
        ))
        .children((!in_answer).then(|| {
            tool(
                "page-close",
                Sign::Close,
                "Close",
                |this, id, window, cx| this.remove(vec![id], window, cx),
            )
        }))
}

pub(in crate::shell) fn run_state(state: crate::shell::flow::RunState) -> RunState {
    use crate::shell::flow::RunState as Flow;
    match state {
        Flow::Waiting => RunState::Starting,
        Flow::NeedsYou => RunState::Waiting,
        Flow::Working => RunState::Working(Turning::Going),
        Flow::Done => RunState::Done,
        Flow::Failed => RunState::Failed,
    }
}

/// The name over cards that belong together. It keeps its size as the view
/// draws back, until there is no room between the cards.
pub(super) fn group(shape: &Shape, at: Rect, near: f32, window: &mut Window, cx: &mut App) {
    /// Nearer than this there is room for names between groups.
    const ROOM: f32 = 0.16;
    let at = bounds(at);
    if near < ROOM || at.size.width < size::control_l() * 2. {
        return;
    }
    let look = cx.look();
    let step = text::label();
    let size = (step.size * near.sqrt()).clamp(least_text(), step.size);
    let side = size * (size::icon_m() / step.size);
    let middle = at.top() - (space::s8() + step.line / 2.) * near.sqrt().max(0.7);
    let label = Bounds::new(
        point(at.left(), middle - side),
        area(at.size.width, side * 2.),
    );
    if !window.content_mask().bounds.intersects(&label) {
        return;
    }
    let mut x = at.left() + space::s4();
    Sign::Folder.paint(x, middle, side, look.ink.secondary, window, cx);
    x += side + space::s6();
    let count: SharedString = shape.count.to_string().into();
    let tail = size * (count.len() as f32 + 1.);
    let words = Words {
        words: shape.name.clone(),
        at: (x, middle),
        size,
        weight: FontWeight::MEDIUM,
        ink: look.ink.secondary,
        room: at.right() - x - tail,
    };
    let wide = words.paint_wide(window, cx);
    Words {
        words: count,
        at: (x + wide + space::s6(), middle),
        size,
        weight: FontWeight::MEDIUM,
        ink: look.ink.tertiary,
        room: tail,
    }
    .paint(window, cx);
}

/// The line from a card to one that came out of it, where they lie beside
/// each other.
pub(super) fn link(from: Rect, to: Rect, window: &mut Window, cx: &App) {
    let (from, to) = (bounds(from), bounds(to));
    let (start, end) = if to.left() >= from.right() {
        (from.right(), to.left())
    } else if to.right() <= from.left() {
        (from.left(), to.right())
    } else {
        return;
    };
    let start = point(start, from.center().y);
    let end = point(end, to.center().y);
    paint_link(start, end, window, cx);
    let ink = cx.look().link_end;
    let side = size::dot();
    for at in [start, end] {
        let dot = Bounds::new(at - point(side / 2., side / 2.), area(side, side));
        window.paint_quad(fill(dot, ink).corner_radii(side / 2.));
    }
}

struct CarriedPin(SharedString);
impl gpui::Render for CarriedPin {
    fn render(&mut self, _: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
        div()
            .rounded(radius::row())
            .bg(cx.look().tone.overlay)
            .p(space::s12())
            .step(text::label())
            .child(self.0.clone())
    }
}

fn task_face(
    card: CardId,
    task: crate::model::ResourceId,
    pin: Option<&zephium_core::product::TaskPin>,
    shell: gpui::WeakEntity<crate::shell::Shell>,
    plan: &Plan,
    cx: &App,
) -> AnyElement {
    use gpui::{AppContext as _, StatefulInteractiveElement as _};
    use zephium_core::product::TaskState;
    use zephium_ui::parts::{Check, Checked};
    let look = cx.look();
    let Some(pin) = pin else {
        return div().into_any_element();
    };
    let done = pin.state.closed();
    let state = match pin.state {
        TaskState::Inbox | TaskState::Ready => "",
        TaskState::Done => "Done",
        TaskState::Cancelled => "Won’t do",
        TaskState::Running => "Working",
        TaskState::NeedsYou => "Needs you",
        TaskState::Waiting => "Waiting",
    };
    let mut detail: Vec<String> = (!state.is_empty())
        .then(|| state.to_owned())
        .into_iter()
        .collect();
    if let Some(date) = pin.date
        && let Ok(today) = shell.read_with(cx, |s, _| s.today())
        && today != date
    {
        detail.push(crate::shell::places::words::say_day(date, today));
    }
    if let Some((_, name)) = &pin.project {
        detail.push(name.clone());
    }
    let tick = shell.clone();
    let check =
        Check::new(
            SharedString::from(format!("pin-{card}")),
            pin.title.clone(),
            if done { Checked::Yes } else { Checked::No },
        )
        .bare()
        .in_list()
        .on_change(move |_, _, cx| {
            let _ =
                tick.update(cx, |s, cx| {
                    if s.store.state.canvas.pins.get(&card).is_some_and(|p| {
                        p.state != TaskState::Cancelled && p.state.closed() == done
                    }) {
                        s.tick_task(task, done, cx);
                    }
                });
        });
    let title: SharedString = pin.title.clone().into();
    let label = title.clone();
    let mut words = div()
        .id(SharedString::from(format!("pin-title-{card}")))
        .flex_1()
        .min_w_0()
        .cursor_pointer()
        .on_click(move |_, w, cx| {
            let _ = shell.update(cx, |s, cx| s.open_card(card, w, cx));
        })
        .on_drag(card, move |_, _, _, cx| {
            cx.new(|_| CarriedPin(label.clone()))
        })
        .child(
            div()
                .step(text::title())
                .text_size(plan.text(text::title()))
                .text_color(if done {
                    look.ink.tertiary
                } else {
                    look.ink.primary
                })
                .one_line()
                .child(title),
        );
    if !detail.is_empty() && plan.card.size.height >= text::reading().line * 2. {
        words = words.child(
            div()
                .mt(space::s4())
                .step(text::small())
                .text_size(plan.text(text::small()))
                .text_color(look.ink.tertiary)
                .one_line()
                .child(detail.join(" · ")),
        );
    }
    div()
        .size_full()
        .overflow_hidden()
        .flex()
        .items_center()
        .px(plan.ends())
        .gap(space::s8())
        .child(check)
        .child(words)
        .into_any_element()
}
