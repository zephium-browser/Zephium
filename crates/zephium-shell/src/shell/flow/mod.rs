//! Workflows and grabbed pieces, as the person sees them: pointing at part of
//! a page, the piece that lands on the canvas, the recorder, the review, the
//! stop before a step that changes something, and the board a run ends on.
//! Everything here is plain data the host fills; choices come back as
//! [`FlowIntent`].

use std::time::Instant;

use gpui::{
    AppContext as _, Context, Entity, EventEmitter, Hsla, RenderImage, SharedString, Window,
};
use gpui_component::input::InputState;
use std::sync::Arc;
use zephium_ui::look::Look;
use zephium_ui::parts::Tone;
use zephium_ui::sign::Sign;

use super::search::Picture;
use super::Shell;
use crate::model::CardId;

mod layer;
mod pointing;
mod review;
mod stop;

pub use layer::{board_places, piece_height, FlowLayer, PIECE_W};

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
    Unknown,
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
        Why::Unknown => "The result is unknown. Check the page before trying again.",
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
    pub id: crate::model::CardId,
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
    /// The page it happens on, by its own title.
    pub page: Option<SharedString>,
    /// What the agent wants it for, in its words.
    pub why: Option<SharedString>,
    /// Who or what it reaches: an address, an account, a list of items.
    pub target: Option<SharedString>,
    /// What it costs is not certain, and why.
    pub cost: Option<SharedString>,
    /// The site they can say yes to once and for all, by its own name.
    pub always: Option<SharedString>,
}

impl StopView {
    /// What the answer is about: where it happens, what for, whom it reaches.
    pub(super) fn facts(&self) -> Vec<(&'static str, SharedString)> {
        let on = (!self.site.is_empty()).then(|| match &self.page {
            Some(page) => ("On", format!("{}, {page}", self.site).into()),
            None => ("On", self.site.clone()),
        });
        // Of what is theirs it is said right under the question.
        let why = self.why.clone().filter(|_| self.kind != Consequence::Here);
        let why = why.map(|why| ("Why", why));
        let target = self.target.clone().map(|target| (self.kind.to(), target));
        let cost = self.cost.clone().map(|cost| ("Cost", cost));
        [on, cost, why, target].into_iter().flatten().collect()
    }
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
    /// Presses something that sends nothing, which they did not ask for.
    Local,
    /// Reads pages with the person's own sign-in, and changes nothing.
    Enter,
    /// The same for a program from outside, from now on.
    LetRead,
    /// Does something with what is theirs, after it read what others wrote,
    /// or for good.
    Here,
}

impl Consequence {
    /// What doing it means, said once, plainly.
    pub fn means(self) -> &'static str {
        match self {
            Self::Send => "This sends information to the site.",
            Self::Publish => "Others will see it as soon as it is up.",
            Self::Pay => "Money leaves your account.",
            Self::Delete => "This removes the selected item.",
            Self::Here => "It asks because it can’t be undone, or because it read pages of others.",
            Self::Irreversible => "The site may make a change when you continue.",
            Self::Local => "It asks because you only asked about this page.",
            Self::Enter => "It only reads. What it finds there goes to the model that answers you.",
            Self::LetRead => {
                "It sees what you see there, until you remove it in Settings. What it reads goes to the service behind it."
            }
        }
    }

    pub(super) fn allow(self) -> &'static str {
        match self {
            Self::Send => "Send once",
            Self::Publish => "Publish once",
            Self::Pay => "Pay once",
            Self::Delete => "Delete once",
            Self::Here | Self::Local => "Go ahead",
            Self::Irreversible => "Allow once",
            Self::Enter => "Open as me",
            Self::LetRead => "Let it read",
        }
    }

    /// What the person answers who doesn't want it done.
    pub(super) fn refuse(self, manual: bool) -> &'static str {
        match self {
            _ if manual => "I’ve done it",
            Self::Enter | Self::LetRead => "Not now",
            Self::Here | Self::Local => "Leave it",
            _ => "I’ll do it",
        }
    }

    pub(super) fn to(self) -> &'static str {
        match self {
            Self::Send => "To",
            Self::Publish => "Where",
            Self::Pay => "With",
            Self::Delete => "What",
            Self::Irreversible | Self::Here | Self::Local => "On",
            Self::Enter | Self::LetRead => "Pages",
        }
    }

    pub(super) fn sign(self) -> Sign {
        match self {
            Self::Send => Sign::Mail,
            Self::Publish => Sign::Page,
            Self::Pay => Sign::Lock,
            Self::Delete => Sign::Delete,
            Self::Irreversible | Self::Here => Sign::Warning,
            Self::Local => Sign::Pointer,
            Self::Enter | Self::LetRead => Sign::Person,
        }
    }

    pub(super) fn tone(self) -> Tone {
        match self {
            Self::Send | Self::Publish | Self::Enter | Self::LetRead | Self::Local => Tone::Plain,
            Self::Pay | Self::Delete | Self::Irreversible | Self::Here => Tone::Wait,
        }
    }
}

#[derive(Clone)]
pub struct WorkflowItem {
    pub id: crate::model::ResourceId,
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
    Run(crate::model::ResourceId),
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
    PointAgain(crate::model::CardId),
    AllowOnce(u64),
    DoItMyself(u64),
    Stop(u64),
}

impl EventEmitter<FlowIntent> for Shell {}

// Pieces on the canvas -------------------------------------------------------------

// Screens the person uses ----------------------------------------------------------

#[derive(Default)]
pub struct FlowState {
    pub grab: Option<GrabView>,
    pub recorder: Option<RecorderView>,
    pub review: Option<ReviewState>,
    pub stop: Option<StopView>,
    /// The site that is asked about is to be opened as them from now on.
    always: bool,
    serial: u64,
    pub workflows: Vec<WorkflowItem>,
}

impl Shell {
    /// The number of the question that waits, new for each one.
    pub(super) fn flow_serial(&self) -> u64 {
        self.flow.serial
    }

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
        self.drop_voice_proposal(cx);
        self.flow.stop = stop;
        self.flow.always = false;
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
    /// Escape has something to end here.
    pub(super) fn flow_leaves(&self) -> bool {
        let editing = |r: &ReviewState| r.editing.is_some();
        self.flow.grab.is_some()
            || self.flow.stop.is_some()
            || self.flow.review.as_ref().is_some_and(editing)
    }

    pub(super) fn flow_escape(&mut self, cx: &mut Context<Self>) -> bool {
        if self.flow.grab.is_some() {
            self.flow_intent(FlowIntent::CancelPointing, cx);
        } else if self.flow.stop.is_some() {
            self.flow_intent(FlowIntent::Stop(self.flow_serial()), cx);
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
