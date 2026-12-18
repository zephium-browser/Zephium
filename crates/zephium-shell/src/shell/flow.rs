//! Workflows and grabbed pieces, as the person sees them: pointing at part of
//! a page, the piece that lands on the canvas, the recorder, the review, the
//! stop before a step that changes something, and the board a run ends on.
//! Everything here is plain data the host fills; choices come back as
//! [`FlowIntent`].

use std::time::Instant;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, px, AnyElement, AppContext as _, Context, Entity, EventEmitter, FontWeight, Hsla,
    InteractiveElement, IntoElement, ParentElement, Render, RenderImage, SharedString,
    StatefulInteractiveElement as _, Styled, Window,
};
use gpui_component::input::{Input, InputState};
use std::sync::Arc;
use zephium_canvas::model::{Camera, Rect};
use zephium_canvas::Canvas;
use zephium_ui::look::{radius, space, text, Elevation, Look};
use zephium_ui::style::TextStyled;
use zephium_ui::{Button, ButtonKind, ButtonSize, Icon, IconName};

use super::search::{picture, spark, Ink, Picture, Z};
use super::Shell;
use crate::model::CardId;

/// Why a page could not be read or a step could not run, in the groups a
/// person can act on. The host maps each engine reason to one of these.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    PageChanged,
    NotLoaded,
    SiteError,
    SignIn,
    ProveHuman,
    Empty,
    CannotOpen,
    StepFailed,
    Stopped,
    NotSaved,
    FieldMoved,
    InFrame,
    Hidden,
    Covered,
    Unreachable,
    TooLarge,
    TooSlow,
    Unclear,
    ItemGone,
    ButtonChanged,
    RecordingEnded,
    RecordingTooLong,
    PointingClosed,
    Internal,
    NoPicture,
    PictureTooLarge,
    DifferentValue,
    CannotReadAgain,
    PrivateWindow,
    PageClosed,
    OtherProfile,
    PrivateAddress,
    BadAddress,
    AlreadyCollected,
    TooManyPieces,
    BadName,
    // What the workflow store itself can refuse.
    Missing,
    Busy,
    NoHistory,
    ChangedElsewhere,
}

/// One short sentence for each reason. Never a code word.
pub fn say(why: Why) -> &'static str {
    match why {
        Why::PageChanged => "The page changed, so this part was not found.",
        Why::NotLoaded => "The page did not finish loading in time.",
        Why::SiteError => "The site answered with an error.",
        Why::SignIn => "The site asked to sign in again.",
        Why::ProveHuman => "The site asked to prove this is a person.",
        Why::Empty => "That part of the page was empty.",
        Why::CannotOpen => "The page could not be opened.",
        Why::StepFailed => "The step did not go through on the page.",
        Why::Stopped => "It was stopped.",
        Why::NotSaved => "It could not be saved.",
        Why::FieldMoved => "A field on the page was not where it was.",
        Why::InFrame => "That part sits in an embedded frame that cannot be read.",
        Why::Hidden => "That part is hidden on the page now.",
        Why::Covered => "Something on the page covers that part.",
        Why::Unreachable => "The site could not be reached.",
        Why::TooLarge => "That part is too large to keep.",
        Why::TooSlow => "It took too long.",
        Why::Unclear => "More than one part of the page matches, so none was taken.",
        Why::ItemGone => "The item is no longer on the page.",
        Why::ButtonChanged => "The button changed, so the step was not taken.",
        Why::RecordingEnded => "The recording ended.",
        Why::RecordingTooLong => "The recording grew too long.",
        Why::PointingClosed => "Pointing was closed before choosing.",
        Why::Internal => "Something went wrong inside Zephium.",
        Why::NoPicture => "The picture of that part could not be taken.",
        Why::PictureTooLarge => "The picture of that part is too large.",
        Why::DifferentValue => "What is there now is a different kind of value.",
        Why::CannotReadAgain => "That part cannot be read again.",
        Why::PrivateWindow => "Private windows are not used for workflows.",
        Why::PageClosed => "The page is not open any more.",
        Why::OtherProfile => "That page belongs to another profile.",
        Why::PrivateAddress => "The address holds something private, so it was not kept.",
        Why::BadAddress => "That address cannot be visited.",
        Why::AlreadyCollected => "That part is already collected.",
        Why::TooManyPieces => "This workflow collects as much as it can.",
        Why::BadName => "That name is too long or empty.",
        Why::Missing => "This workflow or a part of it no longer exists.",
        Why::Busy => "Too much is running at once. Try again in a moment.",
        Why::NoHistory => "There is no earlier value to compare with yet.",
        Why::ChangedElsewhere => "It changed in another window. Open it again to see the latest.",
    }
}

/// Reads a time of day the way people write it: "8:30", "08.30", "830",
/// "20:30", "8 pm", "8:30am".
pub fn clock(text: &str) -> Option<(u8, u8)> {
    let t = text.trim().to_lowercase();
    let (t, pm) = match (t.strip_suffix("pm"), t.strip_suffix("am")) {
        (Some(r), _) => (r.trim().to_string(), Some(true)),
        (_, Some(r)) => (r.trim().to_string(), Some(false)),
        _ => (t, None),
    };
    let digits: String = t.chars().filter(char::is_ascii_digit).collect();
    let (h, m): (u32, u32) = match t.find([':', '.', 'h']) {
        Some(i) => (t[..i].trim().parse().ok()?, {
            let m = t[i + 1..].trim();
            if m.is_empty() {
                0
            } else {
                m.parse().ok()?
            }
        }),
        None if digits.len() >= 3 && digits.len() == t.len() => {
            let (a, b) = digits.split_at(digits.len() - 2);
            (a.parse().ok()?, b.parse().ok()?)
        }
        None if digits.len() == t.len() && !t.is_empty() => (t.parse().ok()?, 0),
        None => return None,
    };
    let h = match pm {
        Some(_) if !(1..=12).contains(&h) => return None,
        Some(true) => h % 12 + 12,
        Some(false) => h % 12,
        None => h,
    };
    (h < 24 && m < 60).then_some((h as u8, m as u8))
}

/// Which direction of change the person hopes for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Better {
    Up,
    Down,
}

/// What a piece holds.
#[derive(Clone)]
pub enum Reading {
    /// A number or an amount, as the page wrote it.
    Value {
        value: SharedString,
        change: Option<(f32, SharedString)>,
        /// Which way is good news for the person: a price falling, a score
        /// rising. Unknown keeps the change neutral.
        better: Option<Better>,
    },
    Count {
        amount: u64,
        noun: SharedString,
    },
    Text(SharedString),
    List(Vec<SharedString>),
    Table(Vec<Vec<SharedString>>),
    /// Only its picture.
    Picture,
}

#[derive(Clone)]
pub enum Fresh {
    /// Read again at this time.
    Read(SharedString),
    /// Could not be read since this time, for this reason.
    Stale { since: SharedString, why: Why },
}

/// A grabbed piece of a page.
#[derive(Clone)]
pub struct PieceView {
    pub id: u64,
    pub name: SharedString,
    pub site: SharedString,
    pub icon: Option<Arc<RenderImage>>,
    pub reading: Reading,
    pub picture: Option<Picture>,
    pub fresh: Fresh,
    /// Earlier values, oldest first, for a number that is followed over time.
    pub history: Vec<f32>,
}

/// The board a run ends on.
#[derive(Clone)]
pub struct BoardView {
    pub command: SharedString,
    pub when: SharedString,
    pub summary: SharedString,
    pub pieces: Vec<PieceView>,
    /// Steps that did not work: what it was, and why.
    pub problems: Vec<(SharedString, Why)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Follow {
    Item,
    Top(u8),
}

/// Pointing at part of a page.
#[derive(Clone)]
pub struct GrabView {
    pub card: CardId,
    /// The highlighted part, as fractions of the page: x, y, width, height.
    pub at: (f32, f32, f32, f32),
    pub name: SharedString,
    pub preview: SharedString,
    /// When the part is an item in a list: how many items the list has.
    pub list: Option<u8>,
    pub follow: Follow,
}

#[derive(Clone)]
pub struct RecorderView {
    pub command: SharedString,
    pub steps: Vec<SharedString>,
    pub paused: bool,
    pub started: Instant,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepKind {
    Visit,
    Read,
    Ask,
    Changes,
    Note,
}

#[derive(Clone)]
pub struct ReviewStep {
    /// Its place in the recording, so the host can apply the changes.
    pub from: usize,
    pub sentence: SharedString,
    pub kind: StepKind,
    /// For a step that reads something: whether it is collected.
    pub collect: Option<bool>,
}

pub struct ReviewState {
    pub name: Entity<InputState>,
    pub command: Entity<InputState>,
    pub steps: Vec<ReviewStep>,
    pub hour: u8,
    pub minute: u8,
    /// The time as the person writes it: "8:30", "20.30", "8:30 pm".
    pub time: Entity<InputState>,
    pub days: [bool; 7],
    pub timed: bool,
    pub editing: Option<(usize, Entity<InputState>)>,
}

/// The stop before a step that sends, buys or deletes something.
#[derive(Clone)]
pub struct StopView {
    /// The workflow or question the run came from.
    pub command: SharedString,
    /// The exact thing it is about to do, as a sentence.
    pub step: SharedString,
    pub site: SharedString,
    pub kind: Consequence,
    /// Who or what it reaches: an address, an account, a list of items.
    pub target: Option<SharedString>,
}

/// What a step that waits for the person would change.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Consequence {
    Send,
    Publish,
    Pay,
    Delete,
    /// Changes something that cannot be put back.
    Irreversible,
}

impl Consequence {
    /// What doing it means, said once, plainly.
    pub fn means(self) -> &'static str {
        match self {
            Self::Send => "Once sent, it can't be called back.",
            Self::Publish => "Others will see it as soon as it is up.",
            Self::Pay => "Money leaves your account.",
            Self::Delete => "It can't be brought back.",
            Self::Irreversible => "This can't be undone.",
        }
    }

    fn allow(self) -> &'static str {
        match self {
            Self::Send => "Send once",
            Self::Publish => "Publish once",
            Self::Pay => "Pay once",
            Self::Delete => "Delete once",
            Self::Irreversible => "Allow once",
        }
    }

    fn to(self) -> &'static str {
        match self {
            Self::Send => "To",
            Self::Publish => "Where",
            Self::Pay => "With",
            Self::Delete => "What",
            Self::Irreversible => "On",
        }
    }

    fn icon(self) -> IconName {
        match self {
            Self::Send => IconName::Mail,
            Self::Publish => IconName::Globe,
            Self::Pay => IconName::Lock,
            Self::Delete => IconName::Delete,
            Self::Irreversible => IconName::Alert,
        }
    }
}

#[derive(Clone)]
pub struct WorkflowItem {
    pub id: u64,
    pub name: SharedString,
    pub command: SharedString,
    pub when: Option<SharedString>,
}

/// How a page card looks while a run uses it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunState {
    Waiting,
    Working,
    Done,
    NeedsYou,
    Failed,
}

/// What the person chose, for the host to carry out.
#[derive(Clone, Debug)]
pub enum FlowIntent {
    Run(u64),
    Record,
    Grab,
    PauseRecording(bool),
    FinishRecording,
    CancelRecording,
    Save {
        name: String,
        command: String,
        /// The steps kept, in their new order, by their place in the recording.
        steps: Vec<(usize, String, Option<bool>)>,
        /// Hour, minute and weekdays from Monday, when it runs by itself.
        schedule: Option<(u8, u8, Vec<u8>)>,
    },
    Discard,
    Larger,
    Smaller,
    Follow(Follow),
    Keep,
    CancelPointing,
    PointAgain(u64),
    AllowOnce,
    DoItMyself,
    Stop,
}

impl EventEmitter<FlowIntent> for Shell {}

// Pieces on the canvas -------------------------------------------------------------

/// Pieces and run boards drawn on the canvas, in canvas units.
pub struct FlowLayer {
    canvas: Entity<Canvas>,
    look: Look,
    pieces: Vec<(PieceView, Rect)>,
    board: Option<(BoardView, Rect)>,
    icons: super::icons::Icons,
}

impl EventEmitter<FlowIntent> for FlowLayer {}

pub const PIECE_W: f32 = 280.;

impl FlowLayer {
    pub fn new(canvas: Entity<Canvas>, look: Look, cx: &mut Context<Self>) -> Self {
        cx.observe(&canvas, |_, _, cx| cx.notify()).detach();
        Self {
            canvas,
            look,
            pieces: Vec::new(),
            board: None,
            icons: Default::default(),
        }
    }

    pub fn set_look(&mut self, look: Look, cx: &mut Context<Self>) {
        self.look = look;
        cx.notify();
    }

    pub fn set_pieces(&mut self, pieces: Vec<(PieceView, Rect)>, cx: &mut Context<Self>) {
        self.pieces = pieces;
        cx.notify();
    }

    pub fn set_board(&mut self, board: Option<(BoardView, Rect)>, cx: &mut Context<Self>) {
        self.board = board;
        cx.notify();
    }

    pub fn is_empty(&self) -> bool {
        self.pieces.is_empty() && self.board.is_none()
    }
}

/// How tall a piece of `width` is, for placing it.
pub fn piece_height(piece: &PieceView, width: f32) -> f32 {
    let foot = 40.;
    let head = 44.;
    let body = match &piece.reading {
        Reading::Value { .. } | Reading::Count { .. } => {
            if piece.history.len() > 1 {
                112.
            } else {
                64.
            }
        }
        Reading::Text(t) => 20. * (t.len() as f32 / (width / 7.5)).ceil().clamp(1., 4.) + 8.,
        Reading::List(rows) => rows.len().min(6) as f32 * 30. + 4.,
        Reading::Table(rows) => rows.len().min(6) as f32 * 28. + 4.,
        Reading::Picture => {
            let a = piece.picture.as_ref().map_or(1.6, |p| p.aspect());
            return width / a + foot;
        }
    };
    let stale = if matches!(piece.fresh, Fresh::Stale { .. }) {
        66.
    } else {
        0.
    };
    head + body + foot + stale
}

impl Render for FlowLayer {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let root = div().absolute().top_0().left_0().size_full();
        let (camera, view): (Camera, Rect) = {
            let c = self.canvas.read(cx);
            (c.camera(), c.viewport())
        };
        if view.size.x < 1. || self.is_empty() {
            return root;
        }
        let look = self.look;
        let z = Z(camera.zoom());
        let ink = Ink { look, z };
        let place = |r: Rect| {
            let s = camera.project(r, view);
            (
                px(s.origin.x - view.origin.x),
                px(s.origin.y - view.origin.y),
                px(s.size.x),
                px(s.size.y),
            )
        };
        let dark = look.is_dark();
        let mut kids = Vec::new();
        for (piece, rect) in &self.pieces {
            let mut piece = piece.clone();
            piece.icon = piece.icon.map(|i| self.icons.tune(i, dark));
            let (x, y, w, h) = place(*rect);
            kids.push(
                div()
                    .absolute()
                    .left(x)
                    .top(y)
                    .w(w)
                    .h(h)
                    .child(piece_card(&piece, &ink, rect.size.x, cx))
                    .into_any_element(),
            );
        }
        if let Some((board, rect)) = &self.board {
            let mut board = board.clone();
            for p in &mut board.pieces {
                p.icon = p.icon.take().map(|i| self.icons.tune(i, dark));
            }
            let (x, y, w, h) = place(*rect);
            kids.push(
                div()
                    .absolute()
                    .left(x)
                    .top(y)
                    .w(w)
                    .h(h)
                    .child(board_card(&board, &ink, rect.size.x, cx))
                    .into_any_element(),
            );
        }
        root.children(kids)
    }
}

fn source_line(piece: &PieceView, ink: &Ink) -> AnyElement {
    let p = ink.look.palette;
    let z = ink.z;
    let (when, color) = match &piece.fresh {
        Fresh::Read(t) => (t.clone(), p.text.tertiary),
        Fresh::Stale { since, .. } => (format!("Last read {since}").into(), p.status.warning),
    };
    div()
        .flex()
        .items_center()
        .gap(z.u(6.))
        .min_w_0()
        .child(match &piece.icon {
            Some(icon) => gpui::img(icon.clone())
                .size(z.u(13.))
                .rounded(z.u(3.))
                .into_any_element(),
            None => div().size(z.u(13.)).into_any_element(),
        })
        .child(ink.text(
            piece.site.clone(),
            11.5,
            15.,
            1,
            p.text.secondary,
            FontWeight::MEDIUM,
        ))
        .child(div().flex_1())
        .child(ink.text(when, 11.5, 15., 1, color, FontWeight::NORMAL))
        .into_any_element()
}

/// A piece looks like a part of the canvas: its value set in our own type,
/// where it came from and how fresh it is. Only a picture piece shows pixels.
fn piece_card(piece: &PieceView, ink: &Ink, width: f32, cx: &mut Context<FlowLayer>) -> AnyElement {
    let look = ink.look;
    let p = look.palette;
    let z = ink.z;
    let stale = matches!(piece.fresh, Fresh::Stale { .. });
    let value_color = if stale {
        p.text.secondary
    } else {
        p.text.primary
    };
    let body: AnyElement = match &piece.reading {
        Reading::Value {
            value,
            change,
            better,
        } => div()
            .flex()
            .flex_col()
            .gap(z.u(6.))
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .gap(z.u(10.))
                    .child(ink.text(
                        value.clone(),
                        38.,
                        44.,
                        1,
                        value_color,
                        FontWeight::SEMIBOLD,
                    ))
                    .children(change.as_ref().map(|(c, since)| {
                        // Colour follows meaning, not sign.
                        let tone = match better {
                            Some(Better::Up) if *c > 0. => p.status.positive,
                            Some(Better::Down) if *c < 0. => p.status.positive,
                            Some(_) if *c != 0. => p.status.warning,
                            _ => p.text.secondary,
                        };
                        div()
                            .flex()
                            .items_baseline()
                            .gap(z.u(4.))
                            .child(ink.text(
                                format!("{}{:.1}%", if *c >= 0. { "+" } else { "−" }, c.abs()),
                                13.,
                                16.,
                                1,
                                tone,
                                FontWeight::SEMIBOLD,
                            ))
                            .child(ink.text(
                                since.clone(),
                                11.5,
                                15.,
                                1,
                                p.text.tertiary,
                                FontWeight::NORMAL,
                            ))
                    })),
            )
            .when(piece.history.len() > 1, |el| {
                el.child(div().h(z.u(44.)).child(spark(
                    piece.history.clone(),
                    if stale { p.text.tertiary } else { p.accent },
                    true,
                )))
            })
            .into_any_element(),
        Reading::Count { amount, noun } => div()
            .flex()
            .items_baseline()
            .gap(z.u(8.))
            .child(ink.text(
                amount.to_string(),
                38.,
                44.,
                1,
                value_color,
                FontWeight::SEMIBOLD,
            ))
            .child(ink.text(
                noun.clone(),
                15.,
                20.,
                1,
                p.text.secondary,
                FontWeight::MEDIUM,
            ))
            .into_any_element(),
        Reading::Text(t) => ink.text(t.clone(), 15., 20., 4, value_color, FontWeight::NORMAL),
        Reading::List(rows) => div()
            .flex()
            .flex_col()
            .children(rows.iter().take(6).enumerate().map(|(i, row)| {
                div()
                    .h(z.u(30.))
                    .flex()
                    .items_center()
                    .gap(z.u(10.))
                    .when(i > 0, |el| el.border_t_1().border_color(p.separator))
                    .child(div().w(z.u(16.)).child(ink.text(
                        (i + 1).to_string(),
                        11.5,
                        15.,
                        1,
                        p.text.tertiary,
                        FontWeight::MEDIUM,
                    )))
                    .child(div().flex_1().min_w_0().child(ink.text(
                        row.clone(),
                        13.,
                        17.,
                        1,
                        value_color,
                        FontWeight::NORMAL,
                    )))
            }))
            .into_any_element(),
        Reading::Table(rows) => div()
            .flex()
            .flex_col()
            .children(rows.iter().take(6).enumerate().map(|(i, row)| {
                div()
                    .h(z.u(28.))
                    .flex()
                    .items_center()
                    .gap(z.u(8.))
                    .when(i > 0, |el| el.border_t_1().border_color(p.separator))
                    .children(row.iter().take(4).enumerate().map(|(c, cell)| {
                        div()
                            .flex_1()
                            .min_w_0()
                            .when(c > 0, |el| el.flex().justify_end())
                            .child(ink.text(
                                cell.clone(),
                                12.,
                                16.,
                                1,
                                if i == 0 { p.text.tertiary } else { value_color },
                                if i == 0 || c == 0 {
                                    FontWeight::MEDIUM
                                } else {
                                    FontWeight::NORMAL
                                },
                            ))
                    }))
            }))
            .into_any_element(),
        Reading::Picture => div().into_any_element(),
    };
    let warn = match &piece.fresh {
        Fresh::Stale { why, .. } => Some(*why),
        Fresh::Read(_) => None,
    };
    let id = piece.id;
    let again = warn.map(|why| {
        div()
            .mx(z.u(-16.))
            .mt(z.u(10.))
            .px(z.u(16.))
            .py(z.u(10.))
            .bg(p.status.warning_tint)
            .flex()
            .items_center()
            .gap(z.u(10.))
            .child(div().flex_1().min_w_0().child(ink.text(
                say(why),
                12.,
                16.,
                2,
                p.text.primary,
                FontWeight::NORMAL,
            )))
            .child(
                div()
                    .id(("again", id))
                    .role(gpui::Role::Button)
                    .aria_label("Point again")
                    .flex_none()
                    .h(z.u(26.))
                    .px(z.u(10.))
                    .rounded(z.u(13.))
                    .bg(p.surface.content)
                    .border_1()
                    .border_color(p.control.border)
                    .flex()
                    .items_center()
                    .cursor_pointer()
                    .hover(move |s| s.bg(p.control.fill))
                    .on_click(cx.listener(move |_, _, _, cx| cx.emit(FlowIntent::PointAgain(id))))
                    .child(ink.text(
                        "Point again",
                        12.,
                        16.,
                        1,
                        p.text.primary,
                        FontWeight::MEDIUM,
                    )),
            )
    });
    if let Reading::Picture = piece.reading {
        let pic = piece.picture.clone();
        let h = pic.as_ref().map_or(width / 1.6, |p| width / p.aspect());
        return div()
            .size_full()
            .flex()
            .flex_col()
            .rounded(z.u(14.))
            .overflow_hidden()
            .bg(p.surface.content)
            .border_1()
            .border_color(p.separator)
            .shadow(look.depth(Elevation::Flat))
            .children(pic.map(|pic| picture(&pic, z.u(width), z.u(h), z.u(0.), &look)))
            .child(
                div()
                    .flex_1()
                    .px(z.u(14.))
                    .flex()
                    .items_center()
                    .child(source_line(piece, ink)),
            )
            .into_any_element();
    }
    div()
        .size_full()
        .flex()
        .flex_col()
        .rounded(z.u(14.))
        .overflow_hidden()
        .bg(p.surface.content)
        .border_1()
        .border_color(if stale {
            p.status.warning.opacity(0.55)
        } else {
            p.separator
        })
        .shadow(look.depth(Elevation::Flat))
        .px(z.u(16.))
        .pt(z.u(14.))
        .child(
            div()
                .h(z.u(30.))
                .flex()
                .items_center()
                .gap(z.u(6.))
                .child(ink.text(
                    piece.name.clone(),
                    13.,
                    17.,
                    1,
                    p.text.secondary,
                    FontWeight::SEMIBOLD,
                )),
        )
        .child(div().flex_1().child(body))
        .children(again)
        .child(
            div()
                .h(z.u(40.))
                .mx(z.u(-16.))
                .px(z.u(16.))
                .flex()
                .items_center()
                .border_t_1()
                .border_color(p.separator)
                .child(source_line(piece, ink)),
        )
        .into_any_element()
}

/// Where each piece sits on a board `width` wide, below its head.
pub fn board_places(board: &BoardView, width: f32) -> (Vec<Rect>, f32) {
    let pad = 28.;
    let gap = 16.;
    let cols = ((width - pad * 2. + gap) / (PIECE_W + gap)).floor().max(1.) as usize;
    let w = (width - pad * 2. - gap * (cols as f32 - 1.)) / cols as f32;
    let top = 112.;
    let mut heights = vec![top; cols];
    let mut out = Vec::new();
    for piece in &board.pieces {
        let (c, y) = heights
            .iter()
            .copied()
            .enumerate()
            .fold(
                (0, f32::MAX),
                |a, (c, h)| if h < a.1 - 0.5 { (c, h) } else { a },
            );
        let h = piece_height(piece, w);
        out.push(Rect::new(pad + c as f32 * (w + gap), y, w, h));
        heights[c] = y + h + gap;
    }
    let bottom = heights.iter().copied().fold(top, f32::max);
    let problems = board.problems.len() as f32;
    let total = bottom
        + if problems > 0. {
            44. + problems * 52.
        } else {
            0.
        }
        + pad
        - gap;
    (out, total)
}

fn board_card(board: &BoardView, ink: &Ink, width: f32, cx: &mut Context<FlowLayer>) -> AnyElement {
    let look = ink.look;
    let p = look.palette;
    let z = ink.z;
    let (places, total) = board_places(board, width);
    let pieces_bottom = places.iter().map(|r| r.end().y).fold(112., f32::max);
    let mut el = div()
        .relative()
        .size_full()
        .rounded(z.u(24.))
        .bg(if look.is_dark() {
            p.surface.overlay
        } else {
            p.surface.content
        })
        .border_1()
        .border_color(p.separator)
        .shadow(look.depth(Elevation::Popover))
        .child(
            div()
                .absolute()
                .left(z.u(28.))
                .top(z.u(26.))
                .right(z.u(28.))
                .flex()
                .flex_col()
                .gap(z.u(6.))
                .child(
                    div()
                        .flex()
                        .items_baseline()
                        .gap(z.u(10.))
                        .child(ink.text(
                            board.command.clone(),
                            24.,
                            30.,
                            1,
                            p.text.primary,
                            FontWeight::SEMIBOLD,
                        ))
                        .child(ink.text(
                            board.when.clone(),
                            13.,
                            17.,
                            1,
                            p.text.tertiary,
                            FontWeight::NORMAL,
                        )),
                )
                .child(ink.text(
                    board.summary.clone(),
                    15.,
                    21.,
                    2,
                    p.text.secondary,
                    FontWeight::NORMAL,
                )),
        );
    for (piece, r) in board.pieces.iter().zip(places) {
        el = el.child(
            div()
                .absolute()
                .left(z.u(r.origin.x))
                .top(z.u(r.origin.y))
                .w(z.u(r.size.x))
                .h(z.u(r.size.y))
                .child(piece_card(piece, ink, r.size.x, cx)),
        );
    }
    if !board.problems.is_empty() {
        el = el.child(
            div()
                .absolute()
                .left(z.u(28.))
                .right(z.u(28.))
                .top(z.u(pieces_bottom + 20.))
                .flex()
                .flex_col()
                .child(ink.text(
                    "Not done",
                    12.,
                    16.,
                    1,
                    p.text.tertiary,
                    FontWeight::SEMIBOLD,
                ))
                .children(board.problems.iter().map(|(what, why)| {
                    div()
                        .h(z.u(52.))
                        .flex()
                        .items_center()
                        .gap(z.u(12.))
                        .border_b_1()
                        .border_color(p.separator)
                        .child(div().size(z.u(8.)).rounded_full().bg(p.status.warning))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .child(ink.text(
                                    what.clone(),
                                    13.,
                                    17.,
                                    1,
                                    p.text.primary,
                                    FontWeight::MEDIUM,
                                ))
                                .child(ink.text(
                                    say(*why),
                                    12.,
                                    16.,
                                    1,
                                    p.text.secondary,
                                    FontWeight::NORMAL,
                                )),
                        )
                }))
                .into_any_element(),
        );
    }
    let _ = total;
    el.into_any_element()
}

// Screens the person uses ----------------------------------------------------------

#[derive(Default)]
pub struct FlowState {
    pub grab: Option<GrabView>,
    pub recorder: Option<RecorderView>,
    pub review: Option<ReviewState>,
    pub stop: Option<StopView>,
    serial: u64,
    pub workflows: Vec<WorkflowItem>,
}

fn sheet(look: &Look) -> gpui::Div {
    let p = look.palette;
    div()
        .bg(if look.is_dark() {
            p.surface.overlay
        } else {
            p.surface.content
        })
        .border_1()
        .border_color(if look.is_dark() {
            p.separator
        } else {
            p.control.border.opacity(0.6)
        })
        .shadow(look.depth(Elevation::Popover))
}

impl Shell {
    /// The workflows the field and the sidebar offer.
    pub fn set_workflows(&mut self, list: Vec<WorkflowItem>, cx: &mut Context<Self>) {
        self.flow.workflows = list;
        cx.notify();
    }

    pub fn flow_layer(&self) -> Entity<FlowLayer> {
        self.flow_layer.clone()
    }

    /// Shows pointing on the open page.
    pub fn point(&mut self, grab: Option<GrabView>, cx: &mut Context<Self>) {
        self.flow.grab = grab;
        cx.notify();
    }

    pub fn recording(&mut self, recorder: Option<RecorderView>, cx: &mut Context<Self>) {
        self.flow.recorder = recorder;
        cx.notify();
    }

    /// Opens the review of a finished recording.
    pub fn review(
        &mut self,
        name: &str,
        command: &str,
        steps: Vec<ReviewStep>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let name_input = cx.new(|cx| {
            let mut s = InputState::new(window, cx);
            s.set_value(name.to_owned(), window, cx);
            s
        });
        let command_input = cx.new(|cx| {
            let mut s = InputState::new(window, cx);
            s.set_value(command.to_owned(), window, cx);
            s
        });
        let time = cx.new(|cx| {
            let mut s = InputState::new(window, cx).placeholder("8:30");
            s.set_value("08:30", window, cx);
            s
        });
        self.flow.review = Some(ReviewState {
            name: name_input,
            command: command_input,
            steps,
            hour: 8,
            minute: 30,
            time,
            days: [true, true, true, true, true, false, false],
            timed: true,
            editing: None,
        });
        cx.notify();
    }

    pub fn close_review(&mut self, cx: &mut Context<Self>) {
        self.flow.review = None;
        cx.notify();
    }

    /// Stops a run before a step that changes something.
    pub fn stop_before(&mut self, stop: Option<StopView>, cx: &mut Context<Self>) {
        self.question_serial += 1;
        self.flow.serial = self.question_serial;
        self.flow.stop = stop;
        cx.notify();
    }

    /// Marks a page card as part of a running workflow.
    pub fn mark_run(
        &mut self,
        card: CardId,
        state: Option<(RunState, SharedString)>,
        cx: &mut Context<Self>,
    ) {
        let mut b = self.board.borrow_mut();
        match state {
            Some(s) => {
                b.runs.insert(card, s);
            }
            None => {
                b.runs.remove(&card);
            }
        }
        drop(b);
        self.canvas.update(cx, |_, cx| cx.notify());
    }

    pub(super) fn flow_intent(&mut self, intent: FlowIntent, cx: &mut Context<Self>) {
        if self.store.product().is_none() {
            match &intent {
                FlowIntent::CancelPointing | FlowIntent::Keep => self.flow.grab = None,
                FlowIntent::AllowOnce | FlowIntent::DoItMyself | FlowIntent::Stop => {
                    self.flow.stop = None
                }
                FlowIntent::Discard | FlowIntent::Save { .. } => self.flow.review = None,
                FlowIntent::CancelRecording | FlowIntent::FinishRecording => {}
                _ => {}
            }
        }
        cx.emit(intent);
        cx.notify();
    }

    /// Keys while pointing: up takes more of the page, down less, Return keeps.
    pub(super) fn flow_key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        if self.flow.grab.is_some() {
            let intent = match key {
                "up" => FlowIntent::Larger,
                "down" => FlowIntent::Smaller,
                "enter" => FlowIntent::Keep,
                _ => return false,
            };
            self.flow_intent(intent, cx);
            return true;
        }
        if self.flow.stop.is_some() && key == "enter" {
            // Return never allows a step that changes something.
            return true;
        }
        false
    }

    /// The answer Escape gives to whatever workflow screen is in front.
    pub(super) fn flow_escape(&mut self, cx: &mut Context<Self>) -> bool {
        if self.flow.grab.is_some() {
            self.flow_intent(FlowIntent::CancelPointing, cx);
        } else if self.flow.stop.is_some() {
            self.flow_intent(FlowIntent::Stop, cx);
        } else if self
            .flow
            .review
            .as_ref()
            .is_some_and(|r| r.editing.is_some())
        {
            if let Some(r) = &mut self.flow.review {
                r.editing = None;
            }
            cx.notify();
        } else {
            return false;
        }
        true
    }

    /// The highlight and its controls over the open page.
    pub(super) fn render_grab(
        &mut self,
        cw: f32,
        ch: f32,
        top: f32,
        cx: &mut Context<Self>,
    ) -> Option<(AnyElement, Vec<gpui::Bounds<gpui::Pixels>>)> {
        let g = self.flow.grab.clone()?;
        if self.place.card() != Some(g.card) {
            return None;
        }
        let look = self.look;
        let p = look.palette;
        let (fx, fy, fw, fh) = g.at;
        let ph = ch - top;
        let (x, y, w, h) = (fx * cw, top + fy * ph, fw * cw, fh * ph);
        let shell = cx.entity().downgrade();
        let intent = move |i: FlowIntent| {
            let shell = shell.clone();
            move |_: &mut Window, cx: &mut gpui::App| {
                let _ = shell.update(cx, |this, cx| this.flow_intent(i.clone(), cx));
            }
        };
        let veil = p
            .text
            .primary
            .opacity(if look.is_dark() { 0.35 } else { 0.18 });
        let shade = |x: f32, y: f32, w: f32, h: f32| {
            div()
                .absolute()
                .left(px(x))
                .top(px(y))
                .w(px(w.max(0.)))
                .h(px(h.max(0.)))
                .bg(veil)
        };
        let ring = div()
            .absolute()
            .left(px(x - 4.))
            .top(px(y - 4.))
            .w(px(w + 8.))
            .h(px(h + 8.))
            .rounded(px(10.))
            .border_2()
            .border_color(p.accent)
            .bg(p.accent.opacity(0.06));
        let follow = g.list.map(|n| {
            let (chosen, top_n) = match g.follow {
                Follow::Item => (0, n.min(5)),
                Follow::Top(k) => (1, k.min(n)),
            };
            let shell = cx.entity().downgrade();
            zephium_ui::controls::Segmented::new(
                "grab-follow",
                "What to keep",
                vec![
                    zephium_ui::controls::Segment::new("This item"),
                    zephium_ui::controls::Segment::new(format!("Top {top_n} of this list")),
                ],
                chosen,
            )
            .compact()
            .on_change(move |i, _, cx| {
                let f = if i == 0 {
                    Follow::Item
                } else {
                    Follow::Top(top_n)
                };
                let _ = shell.update(cx, |this, cx| this.flow_intent(FlowIntent::Follow(f), cx));
            })
        });
        let bar_w = (if g.list.is_some() { 760. } else { 560. } as f32).min(cw - 24.);
        let bar_x = ((cw - bar_w) / 2.).max(12.);
        let bar_y = ch - 76.;
        let bar = sheet(&look)
            .absolute()
            .left(px(bar_x))
            .top(px(bar_y))
            .w(px(bar_w))
            .h(px(52.))
            .rounded(px(16.))
            .px(space::S12)
            .flex()
            .items_center()
            .gap(space::S8)
            .occlude()
            .child(
                Button::icon("grab-smaller", IconName::Minus, "Take less")
                    .size(ButtonSize::Regular)
                    .on_click(intent(FlowIntent::Smaller)),
            )
            .child(
                Button::icon("grab-larger", IconName::Add, "Take more")
                    .size(ButtonSize::Regular)
                    .on_click(intent(FlowIntent::Larger)),
            )
            .child(div().w(px(1.)).h(px(20.)).bg(p.separator))
            .children(follow)
            .child(
                // What is selected, said where there is room, never over the page.
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_baseline()
                    .justify_end()
                    .gap(px(6.))
                    .overflow_hidden()
                    .child(
                        div()
                            .flex_none()
                            .text_step(text::CALLOUT)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.text.primary)
                            .child(g.name.clone()),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .text_step(text::CALLOUT)
                            .text_color(p.text.secondary)
                            .truncate()
                            .child(g.preview.clone()),
                    ),
            )
            .child(
                Button::new("grab-cancel", "Cancel")
                    .kind(ButtonKind::Ghost)
                    .size(ButtonSize::Regular)
                    .on_click(intent(FlowIntent::CancelPointing)),
            )
            .child(
                Button::new("grab-keep", "Keep on canvas")
                    .kind(ButtonKind::Primary)
                    .size(ButtonSize::Regular)
                    .shortcut("↩")
                    .on_click(intent(FlowIntent::Keep)),
            );
        let hint = div()
            .absolute()
            .left(px(bar_x))
            .top(px(bar_y - 24.))
            .w(px(bar_w))
            .flex()
            .justify_center()
            .text_step(text::SUBHEAD)
            .text_color(p.text.secondary)
            .child("Point at what you came for · ↑ more · ↓ less");
        let el = div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .child(shade(0., top, cw, y - 4. - top))
            .child(shade(0., y + h + 4., cw, ch - (y + h + 4.)))
            .child(shade(0., y - 4., x - 4., h + 8.))
            .child(shade(x + w + 4., y - 4., cw - (x + w + 4.), h + 8.))
            .child(ring)
            .child(hint)
            .child(bar)
            .into_any_element();
        // The page keeps showing; only the controls are cut out of it.
        let cut = gpui::Bounds::new(
            gpui::point(px(bar_x), px(bar_y - 24.)),
            gpui::size(px(bar_w), px(76.)),
        );
        Some((el, vec![cut]))
    }

    /// The small recorder in the corner while the person goes through it once.
    pub(super) fn render_recorder(
        &mut self,
        cw: f32,
        top: f32,
        cx: &mut Context<Self>,
    ) -> Option<(AnyElement, gpui::Bounds<gpui::Pixels>)> {
        let r = self.flow.recorder.clone()?;
        let look = self.look;
        let p = look.palette;
        let w = 300.;
        let x = cw - w - 16.;
        let y = top + 12.;
        let shell = cx.entity().downgrade();
        let intent = move |i: FlowIntent| {
            let shell = shell.clone();
            move |_: &mut Window, cx: &mut gpui::App| {
                let _ = shell.update(cx, |this, cx| this.flow_intent(i.clone(), cx));
            }
        };
        let secs = r.started.elapsed().as_secs();
        let clock = format!("{}:{:02}", secs / 60, secs % 60);
        let n = r.steps.len();
        let shown: Vec<(usize, SharedString)> = r
            .steps
            .iter()
            .cloned()
            .enumerate()
            .skip(n.saturating_sub(4))
            .collect();
        let rows = shown.len() as f32;
        let h = 52. + if rows > 0. { rows * 30. + 14. } else { 0. };
        let dot = if r.paused {
            p.text.tertiary
        } else {
            p.status.danger
        };
        let el = sheet(&look)
            .id("recorder")
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(px(w))
            .rounded(px(16.))
            .occlude()
            .flex()
            .flex_col()
            .child(
                div()
                    .h(px(52.))
                    .px(space::S12)
                    .flex()
                    .items_center()
                    .gap(space::S8)
                    .child(
                        div()
                            .size(px(10.))
                            .rounded_full()
                            .bg(dot)
                            .border_2()
                            .border_color(if r.paused {
                                p.separator
                            } else {
                                p.status.danger_tint
                            }),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_step(text::BODY)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.text.primary)
                                    .child(if r.paused {
                                        "Paused".to_string()
                                    } else {
                                        format!("Recording {}", r.command)
                                    }),
                            )
                            .child(
                                div()
                                    .text_step(text::SUBHEAD)
                                    .text_color(p.text.tertiary)
                                    .child(format!(
                                        "{clock} · {} {}",
                                        n,
                                        if n == 1 { "step" } else { "steps" }
                                    )),
                            ),
                    )
                    .child(
                        Button::icon(
                            "rec-pause",
                            if r.paused {
                                IconName::Play
                            } else {
                                IconName::Stop
                            },
                            if r.paused { "Go on" } else { "Pause" },
                        )
                        .size(ButtonSize::Regular)
                        .on_click(intent(FlowIntent::PauseRecording(!r.paused))),
                    )
                    .child(
                        Button::new("rec-finish", "Finish")
                            .kind(ButtonKind::Primary)
                            .size(ButtonSize::Regular)
                            .on_click(intent(FlowIntent::FinishRecording)),
                    ),
            )
            .when(!shown.is_empty(), |el| {
                el.child(
                    div()
                        .border_t_1()
                        .border_color(p.separator)
                        .px(space::S12)
                        .py(px(7.))
                        .flex()
                        .flex_col()
                        .children(shown.iter().map(|(i, s)| {
                            let newest = *i + 1 == n;
                            let age = (n - 1 - i) as f32;
                            div()
                                .h(px(30.))
                                .flex()
                                .items_center()
                                .gap(space::S8)
                                .opacity(1. - age * 0.18)
                                .child(
                                    div()
                                        .w(px(18.))
                                        .text_step(text::SUBHEAD)
                                        .text_color(p.text.tertiary)
                                        .child((i + 1).to_string()),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .one_line()
                                        .text_step(text::CALLOUT)
                                        .text_color(if newest {
                                            p.text.primary
                                        } else {
                                            p.text.secondary
                                        })
                                        .when(newest, |el| el.font_weight(FontWeight::MEDIUM))
                                        .child(s.clone()),
                                )
                        })),
                )
            })
            .into_any_element();
        Some((
            el,
            gpui::Bounds::new(gpui::point(px(x), px(y)), gpui::size(px(w), px(h))),
        ))
    }

    /// The review: name it, order the steps, choose what to collect, and when.
    pub(super) fn render_review(
        &mut self,
        cw: f32,
        ch: f32,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<(AnyElement, gpui::Bounds<gpui::Pixels>)> {
        let review = self.flow.review.as_ref()?;
        let look = self.look;
        let p = look.palette;
        let w = (cw - 64.).min(600.);
        let x = (cw - w) / 2.;
        let shell = cx.entity().downgrade();
        let n = review.steps.len();
        let editing = review.editing.as_ref().map(|(i, s)| (*i, s.clone()));
        let rows = review.steps.iter().enumerate().map(|(i, step)| {
            let (tag, tone) = match step.kind {
                StepKind::Visit => ("Opens", p.text.tertiary),
                StepKind::Read => ("Reads", p.text.tertiary),
                StepKind::Ask => ("Waits for you", p.text.secondary),
                StepKind::Changes => ("Stops to ask you", p.status.warning),
                StepKind::Note => ("Note", p.text.tertiary),
            };
            let s1 = shell.clone();
            let s2 = shell.clone();
            let s3 = shell.clone();
            let s4 = shell.clone();
            let sentence: AnyElement = match &editing {
                Some((e, state)) if *e == i => div()
                    .flex_1()
                    .child(
                        Input::new(state)
                            .appearance(false)
                            .text_size(px(13.))
                            .aria_label("Step"),
                    )
                    .into_any_element(),
                _ => div()
                    .id(("step-text", i))
                    .flex_1()
                    .min_w_0()
                    .one_line()
                    .text_step(text::BODY)
                    .text_color(p.text.primary)
                    .cursor_text()
                    .child(step.sentence.clone())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.edit_step(i, window, cx);
                    }))
                    .into_any_element(),
            };
            div()
                .id(("step", i))
                .group("step")
                .h(px(46.))
                .px(space::S8)
                .flex()
                .items_center()
                .gap(space::S8)
                .rounded(radius::BUTTON)
                .hover(move |s| s.bg(p.control.fill))
                .child(
                    div()
                        .w(px(20.))
                        .text_step(text::CALLOUT)
                        .text_color(p.text.tertiary)
                        .child((i + 1).to_string()),
                )
                .child(sentence)
                .children(step.collect.map(|on| {
                    zephium_ui::controls::Check::new(("collect", i), "Collect", on).on_change(
                        move |v, _, cx| {
                            let _ = s1.update(cx, |this, cx| {
                                if let Some(r) = &mut this.flow.review
                                    && let Some(s) = r.steps.get_mut(i)
                                {
                                    s.collect = Some(v);
                                }
                                cx.notify();
                            });
                        },
                    )
                }))
                .child(
                    div()
                        .flex_none()
                        .text_step(text::SUBHEAD)
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(tone)
                        .child(tag),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(2.))
                        .child(
                            Button::icon(("step-up", i), IconName::ArrowUp, "Move up")
                                .size(ButtonSize::Regular)
                                .disabled(i == 0)
                                .on_click(move |_, cx| {
                                    let _ = s2.update(cx, |this, cx| this.move_step(i, -1, cx));
                                }),
                        )
                        .child(
                            Button::icon(("step-down", i), IconName::ArrowDown, "Move down")
                                .size(ButtonSize::Regular)
                                .disabled(i + 1 == n)
                                .on_click(move |_, cx| {
                                    let _ = s3.update(cx, |this, cx| this.move_step(i, 1, cx));
                                }),
                        )
                        .child(
                            Button::icon(("step-remove", i), IconName::Cancel, "Remove step")
                                .size(ButtonSize::Regular)
                                .on_click(move |_, cx| {
                                    let _ = s4.update(cx, |this, cx| {
                                        if let Some(r) = &mut this.flow.review
                                            && i < r.steps.len()
                                        {
                                            r.steps.remove(i);
                                            r.editing = None;
                                        }
                                        cx.notify();
                                    });
                                }),
                        ),
                )
        });
        let days = ["M", "T", "W", "T", "F", "S", "S"];
        let day_chips = days.iter().enumerate().map(|(d, l)| {
            let on = review.days[d];
            let s = shell.clone();
            div()
                .id(("day", d))
                .role(gpui::Role::CheckBox)
                .aria_label(SharedString::from(
                    [
                        "Monday",
                        "Tuesday",
                        "Wednesday",
                        "Thursday",
                        "Friday",
                        "Saturday",
                        "Sunday",
                    ][d],
                ))
                .aria_selected(on)
                .size(px(28.))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .text_step(text::CALLOUT)
                .font_weight(FontWeight::MEDIUM)
                .cursor_pointer()
                .when(on, |el| el.bg(p.accent).text_color(p.text.on_accent))
                .when(!on, |el| {
                    el.border_1()
                        .border_color(p.control.border)
                        .text_color(p.text.secondary)
                        .hover(move |st| st.bg(p.control.fill))
                })
                .on_click(move |_, _, cx| {
                    let _ = s.update(cx, |this, cx| {
                        if let Some(r) = &mut this.flow.review {
                            r.days[d] = !r.days[d];
                        }
                        cx.notify();
                    });
                })
                .child(*l)
        });
        let written = review.time.read(cx).value().to_string();
        let read = clock(&written);
        let st = shell.clone();
        let schedule = div()
            .flex()
            .items_center()
            .gap(space::S12)
            .child(
                zephium_ui::controls::Switch::new("timed", "Runs by itself", review.timed)
                    .hide_label()
                    .on_change(move |v, _, cx| {
                        let _ = st.update(cx, |this, cx| {
                            if let Some(r) = &mut this.flow.review {
                                r.timed = v;
                            }
                            cx.notify();
                        });
                    }),
            )
            .child(
                div()
                    .text_step(text::BODY)
                    .text_color(p.text.secondary)
                    .child("Runs by itself at"),
            )
            .child(
                div()
                    .flex_none()
                    .w(px(96.))
                    .min_w(px(96.))
                    .opacity(if review.timed { 1. } else { 0.45 })
                    .child(zephium_ui::field::TextInput::new(&review.time, "Time").width(px(96.))),
            )
            .child(
                div()
                    .text_step(text::CALLOUT)
                    .text_color(if read.is_some() {
                        p.text.tertiary
                    } else {
                        p.status.warning
                    })
                    .child(match read {
                        Some((h, m)) => {
                            let (h12, half) = match h {
                                0 => (12, "at night"),
                                1..=11 => (h, "in the morning"),
                                12 => (12, "noon"),
                                13..=17 => (h - 12, "in the afternoon"),
                                _ => (h - 12, "in the evening"),
                            };
                            if h == 12 && m == 0 {
                                "noon".to_string()
                            } else {
                                format!("{h12}:{m:02} {half}")
                            }
                        }
                        None => "Write it like 8:30".to_string(),
                    }),
            )
            .child(div().flex_1())
            .child(
                div()
                    .flex()
                    .gap(px(4.))
                    .opacity(if review.timed { 1. } else { 0.45 })
                    .children(day_chips),
            );
        let s_save = shell.clone();
        let s_discard = shell.clone();
        let label = |t: &'static str| {
            div()
                .text_step(text::CALLOUT)
                .font_weight(FontWeight::MEDIUM)
                .text_color(p.text.tertiary)
                .child(t)
        };
        let panel = sheet(&look)
            .id("review")
            .w(px(w))
            .max_h(px(ch - 80.))
            .rounded(px(22.))
            .occlude()
            .flex()
            .flex_col()
            .child(
                div()
                    .px(space::S24)
                    .pt(space::S24)
                    .pb(space::S16)
                    .flex()
                    .flex_col()
                    .gap(space::S16)
                    .child(
                        div()
                            .text_step(text::TITLE2)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.text.primary)
                            .child("Your workflow"),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(space::S16)
                            .child(
                                div()
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .gap(space::S4)
                                    .child(label("Name"))
                                    .child(zephium_ui::field::TextInput::new(&review.name, "Name")),
                            )
                            .child(
                                div()
                                    .w(px(180.))
                                    .flex()
                                    .flex_col()
                                    .gap(space::S4)
                                    .child(label("Command"))
                                    .child(zephium_ui::field::TextInput::new(
                                        &review.command,
                                        "Command",
                                    )),
                            ),
                    ),
            )
            .child(
                div()
                    .id("review-steps")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(space::S12)
                    .border_t_1()
                    .border_b_1()
                    .border_color(p.separator)
                    .py(space::S6)
                    .children(rows),
            )
            .child(div().px(space::S24).py(space::S16).child(schedule))
            .child(
                div()
                    .px(space::S24)
                    .pb(space::S20)
                    .flex()
                    .items_center()
                    .gap(space::S8)
                    .child(
                        div()
                            .flex_1()
                            .text_step(text::CALLOUT)
                            .text_color(p.text.tertiary)
                            .child("Steps that send, buy or delete always stop and ask you first."),
                    )
                    .child(
                        Button::new("review-discard", "Discard")
                            .kind(ButtonKind::Ghost)
                            .on_click(move |_, cx| {
                                let _ = s_discard.update(cx, |this, cx| {
                                    this.flow_intent(FlowIntent::Discard, cx)
                                });
                            }),
                    )
                    .child(
                        Button::new("review-save", "Save workflow")
                            .kind(ButtonKind::Primary)
                            .on_click(move |_, cx| {
                                let _ = s_save.update(cx, |this, cx| this.save_review(cx));
                            }),
                    ),
            );
        let el = div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .bg(gpui::black().opacity(if look.is_dark() { 0.42 } else { 0.16 }))
            .flex()
            .items_center()
            .justify_center()
            .occlude()
            .child(panel)
            .into_any_element();
        Some((
            el,
            gpui::Bounds::new(gpui::point(px(0.), px(0.)), gpui::size(px(cw), px(ch))),
        ))
        .map(|(e, b)| {
            let _ = x;
            (e, b)
        })
    }

    fn edit_step(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(r) = &mut self.flow.review else {
            return;
        };
        let Some(step) = r.steps.get(i) else {
            return;
        };
        let text = step.sentence.to_string();
        let state = cx.new(|cx| {
            let mut s = InputState::new(window, cx);
            s.set_value(text, window, cx);
            s
        });
        state.update(cx, |s, cx| s.focus(window, cx));
        cx.subscribe(
            &state,
            move |this, state, e: &gpui_component::input::InputEvent, cx| {
                if matches!(
                    e,
                    gpui_component::input::InputEvent::PressEnter { .. }
                        | gpui_component::input::InputEvent::Blur
                ) {
                    let value = state.read(cx).value().trim().to_string();
                    if let Some(r) = &mut this.flow.review {
                        if !value.is_empty()
                            && let Some(s) = r.steps.get_mut(i)
                        {
                            s.sentence = value.into();
                        }
                        r.editing = None;
                    }
                    cx.notify();
                }
            },
        )
        .detach();
        r.editing = Some((i, state));
        cx.notify();
    }

    fn move_step(&mut self, i: usize, by: i32, cx: &mut Context<Self>) {
        if let Some(r) = &mut self.flow.review {
            let j = i as i32 + by;
            if j >= 0 && (j as usize) < r.steps.len() {
                r.steps.swap(i, j as usize);
                r.editing = None;
            }
        }
        cx.notify();
    }

    pub(super) fn save_review(&mut self, cx: &mut Context<Self>) {
        let Some(r) = &self.flow.review else {
            return;
        };
        let name = r.name.read(cx).value().trim().to_string();
        let mut command = r.command.read(cx).value().trim().to_string();
        if !command.is_empty() && !command.starts_with('/') {
            command.insert(0, '/');
        }
        let steps = r
            .steps
            .iter()
            .map(|s| (s.from, s.sentence.to_string(), s.collect))
            .collect();
        let days: Vec<u8> = (0..7u8).filter(|d| r.days[*d as usize]).collect();
        let (hour, minute) = clock(&r.time.read(cx).value()).unwrap_or((r.hour, r.minute));
        let schedule = (r.timed && !days.is_empty()).then_some((hour, minute, days));
        self.flow_intent(
            FlowIntent::Save {
                name,
                command,
                steps,
                schedule,
            },
            cx,
        );
    }

    /// The stop before a step that changes something, hanging from the
    /// field that says the run waits for it.
    /// The decision a run waits for: what it is about to do and where, and
    /// the answers. The same words and buttons under the field or in it.
    fn stop_parts(&self, cx: &mut Context<Self>) -> Option<(gpui::Div, gpui::Div)> {
        let serial = self.flow.serial;
        let s = self.flow.stop.clone()?;
        let look = self.look;
        let p = look.palette;
        let shell = cx.entity().downgrade();
        let intent = move |i: FlowIntent| {
            let shell = shell.clone();
            move |_: &mut Window, cx: &mut gpui::App| {
                let _ = shell.update(cx, |this, cx| {
                    if this.flow.serial == serial && this.flow.stop.is_some() {
                        this.flow_intent(i.clone(), cx)
                    }
                });
            }
        };
        let k = s.kind;
        let manual = self.connected.workflow.manual;
        let pending = self.connected.workflow.waiting;
        let tone = match k {
            Consequence::Pay | Consequence::Delete | Consequence::Irreversible => p.status.warning,
            Consequence::Send | Consequence::Publish => p.accent,
        };
        let info = div()
            .flex()
            .gap(space::S16)
            .child(
                div()
                    .flex_none()
                    .size(px(36.))
                    .rounded(radius::PANEL)
                    .bg(tone.opacity(0.13))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(Icon::new(k.icon()).size(px(18.)).color(tone)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(space::S4)
                    .child(
                        div()
                            .text_step(text::CALLOUT)
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(p.text.tertiary)
                            .child(if s.command.is_empty() {
                                // The field above already says it waits.
                                s.site.to_string()
                            } else {
                                format!("{} · waits for you on {}", s.command, s.site)
                            }),
                    )
                    .child(
                        div()
                            .text_step(text::READING)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.text.primary)
                            .child(s.step.clone()),
                    )
                    .when_some(s.target.clone(), |el, t| {
                        el.child(
                            div()
                                .mt(space::S4)
                                .px(space::S8)
                                .py(space::S6)
                                .rounded(radius::BUTTON)
                                .bg(p.control.fill.opacity(0.7))
                                .flex()
                                .items_baseline()
                                .gap(space::S4)
                                .child(
                                    div()
                                        .flex_none()
                                        .w(px(40.))
                                        .text_step(text::CALLOUT)
                                        .text_color(p.text.tertiary)
                                        .child(k.to()),
                                )
                                .child(
                                    div()
                                        .min_w_0()
                                        .text_step(text::BODY)
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(p.text.primary)
                                        .child(t),
                                ),
                        )
                    })
                    .child(
                        div()
                            .text_step(text::BODY)
                            .text_color(p.text.secondary)
                            .child(if manual {
                                "Complete this step yourself, then continue."
                            } else {
                                k.means()
                            }),
                    ),
            );
        let buttons = div()
            .flex()
            .items_center()
            .gap(space::S8)
            .child(
                Button::new("stop-stop", "Stop the run")
                    .disabled(pending)
                    .kind(ButtonKind::Ghost)
                    .on_click(intent(FlowIntent::Stop)),
            )
            .child(div().flex_1())
            .child(
                Button::new(
                    "stop-self",
                    if manual { "I've done it" } else { "I'll do it" },
                )
                .disabled(pending)
                .kind(ButtonKind::Secondary)
                .on_click(intent(FlowIntent::DoItMyself)),
            )
            .when(!manual, |el| {
                el.child(
                    Button::new("stop-allow", k.allow())
                        .disabled(pending)
                        .kind(ButtonKind::Primary)
                        .on_click(intent(FlowIntent::AllowOnce)),
                )
            });
        Some((info, buttons))
    }

    pub(super) fn render_stop(
        &mut self,
        cw: f32,
        cx: &mut Context<Self>,
    ) -> Option<(AnyElement, gpui::Bounds<gpui::Pixels>)> {
        if self.field.hosts_stop {
            return None;
        }
        let s = self.flow.stop.clone()?;
        let (info, buttons) = self.stop_parts(cx)?;
        let look = self.look;
        let w = (cw - 48.).min(520.);
        let x = (cw - w) / 2.;
        let h = if s.target.is_some() { 236. } else { 184. };
        let y = super::field::FIELD_H + 10.;
        let el = sheet(&look)
            .id("stop")
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(px(w))
            .rounded(radius::WINDOW)
            .occlude()
            .p(space::S20)
            .flex()
            .flex_col()
            .gap(space::S12)
            .child(info)
            .child(buttons)
            .into_any_element();
        Some((
            el,
            gpui::Bounds::new(gpui::point(px(x), px(y)), gpui::size(px(w), px(h))),
        ))
    }

    /// The decision as the field shows it, and its height at `width`.
    pub(super) fn stop_panel(
        &mut self,
        width: f32,
        cx: &mut Context<Self>,
    ) -> Option<(AnyElement, f32)> {
        let s = self.flow.stop.clone()?;
        let (info, buttons) = self.stop_parts(cx)?;
        let lead = zephium_ui::field::measure::LEAD;
        // The words sit beside the mark; they wrap at about seven and a half
        // points a letter.
        let inner = width - lead * 2. - 36. - space::S16.as_f32();
        let lines = (s.step.chars().count() as f32 * 7.6 / inner.max(1.))
            .ceil()
            .clamp(1., 4.);
        let h = space::S16.as_f32()
            + text::CALLOUT.line.as_f32()
            + space::S4.as_f32()
            + lines * text::READING.line.as_f32()
            + if s.target.is_some() { 40. } else { 0. }
            + space::S4.as_f32()
            + text::BODY.line.as_f32() * 2.
            + space::S16.as_f32()
            + zephium_ui::ButtonSize::Regular.height().as_f32()
            + space::S16.as_f32();
        let el = div()
            .id("stop-in-field")
            .flex()
            .flex_col()
            .flex_none()
            .h(px(h))
            .px(px(lead))
            .py(space::S16)
            .child(info)
            .child(div().flex_1())
            .child(buttons)
            .into_any_element();
        Some((el, h))
    }
}

/// The colour of a run's state on a card.
pub fn run_tone(state: RunState, look: &Look) -> Hsla {
    let p = look.palette;
    match state {
        RunState::Waiting => p.text.tertiary,
        RunState::Working => p.accent,
        RunState::Done => p.status.positive,
        RunState::NeedsYou => p.status.warning,
        RunState::Failed => p.status.danger,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_read_as_people_write_them() {
        assert_eq!(clock("8:30"), Some((8, 30)));
        assert_eq!(clock("20.15"), Some((20, 15)));
        assert_eq!(clock("830"), Some((8, 30)));
        assert_eq!(clock("8 pm"), Some((20, 0)));
        assert_eq!(clock("12:05am"), Some((0, 5)));
        assert_eq!(clock("25:00"), None);
        assert_eq!(clock("soon"), None);
    }

    #[test]
    fn every_reason_reads_as_a_sentence() {
        for why in [Why::SignIn, Why::Unclear, Why::ItemGone, Why::TooSlow] {
            let s = say(why);
            assert!(s.ends_with('.') && s.chars().next().is_some_and(char::is_uppercase));
        }
    }
}
