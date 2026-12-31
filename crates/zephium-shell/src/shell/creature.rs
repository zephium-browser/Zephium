//! The characters that do the work. Each has five states and the way it moves
//! from one to the next, drawn ahead by `scripts/creatures`.
//!
//! A large one plays: its pictures are unpacked one after the other while it
//! moves, and at rest one is left. Small ones only stand.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    img, App, Context, ImageSource, IntoElement, ParentElement, Pixels, Render, RenderImage,
    Styled, Task, Window,
};
use zephium_ui::parts::{Lead, RunMark, RunState};
use zephium_ui::tokens::motion;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum State {
    #[default]
    Rests,
    Reads,
    Asks,
    Found,
    Sleeps,
}

impl State {
    pub const ALL: [State; 5] = [
        State::Rests,
        State::Reads,
        State::Asks,
        State::Found,
        State::Sleeps,
    ];

    pub fn label(self) -> &'static str {
        match self {
            State::Rests => "Rests",
            State::Reads => "Reads",
            State::Asks => "Asks",
            State::Found => "Found it",
            State::Sleeps => "Sleeps",
        }
    }
}

/// One of them, as the preference keeps it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Kin(usize);

struct Known {
    id: &'static str,
    /// What it is, whatever its feathers.
    who: &'static str,
    about: &'static str,
    feathers: Option<&'static str>,
    pack: &'static [u8],
}

macro_rules! known {
    ($($id:literal $who:literal $feathers:expr, $about:literal;)*) => {
        &[$(Known {
            id: $id,
            who: $who,
            about: $about,
            feathers: $feathers,
            pack: include_bytes!(concat!("../../assets/creatures/", $id, ".zcr")),
        }),*]
    };
}

// A static: every use of a constant would carry all the pictures again.
static KNOWN: &[Known] = known! {
    "puff" "Cloud" None, "A cloud of wool, always a little pleased.";
    "pip" "Bird" Some("Snow"), "Flies out and brings something back.";
    "pip-robin" "Bird" Some("Robin"), "Flies out and brings something back.";
    "pip-tit" "Bird" Some("Blue tit"), "Flies out and brings something back.";
    "pip-finch" "Bird" Some("Goldfinch"), "Flies out and brings something back.";
    "pebble" "Stone" None, "A beach stone. Calm, says little.";
    "kite" "Kite" None, "Goes far while you hold the string.";
};

impl Kin {
    pub fn all() -> impl Iterator<Item = Kin> {
        (0..KNOWN.len()).map(Kin)
    }
    pub fn named(id: &str) -> Option<Kin> {
        Self::all().find(|kin| kin.id() == id)
    }
    pub fn id(self) -> &'static str {
        KNOWN[self.0].id
    }
    pub fn who(self) -> &'static str {
        KNOWN[self.0].who
    }
    pub fn about(self) -> &'static str {
        KNOWN[self.0].about
    }
    pub fn feathers(self) -> Option<&'static str> {
        KNOWN[self.0].feathers
    }
    fn shots(self, what: u16) -> Vec<Shot> {
        shots(KNOWN[self.0].pack)
            .filter(|(kind, _)| *kind == what)
            .map(|(_, shot)| shot)
            .collect()
    }
}

thread_local! {
    static CHOSEN: RefCell<(Kin, Option<String>)> = const { RefCell::new((Kin(0), None)) };
    /// The small ones that have been seen. All together they are under two
    /// megabytes.
    static KEPT: RefCell<HashMap<(Kin, State, u16), Arc<RenderImage>>> = RefCell::default();
}

/// The one that does the work in the window in front.
pub fn chosen() -> Kin {
    CHOSEN.with_borrow(|(kin, _)| *kin)
}

/// Its name until the person gives it one, whatever it looks like.
pub const NAME: &str = "Zephium";

/// The sign for it is its own face.
pub fn signs() {
    zephium_ui::sign::agent_looks(|| face(chosen(), State::Rests));
}

/// What it is called.
pub fn called() -> gpui::SharedString {
    CHOSEN.with_borrow(|(_, name)| name.clone().map_or(NAME.into(), Into::into))
}

/// What to press to ask it.
pub fn ask() -> gpui::SharedString {
    format!("Ask {}", called()).into()
}

/// Whether that is another one, or another name, than before.
pub fn choose(kin: &str, name: String) -> bool {
    let now = (
        Kin::named(kin).unwrap_or(Kin(0)),
        (!name.is_empty()).then_some(name),
    );
    CHOSEN.with_borrow_mut(|was| std::mem::replace(was, now.clone()) != now)
}

/// A picture in a pack: its moment in a movement or its state, and its bytes.
#[derive(Clone, Copy)]
struct Shot {
    at: u16,
    bytes: &'static [u8],
}

const STILL: u16 = 0;
const SMALL: u16 = 1;
const TILE: u16 = 2;
/// The way from rest to the first state that is not rest.
const WAYS: u16 = 3;

/// A pack: a mark, how many pictures, for each what it is, when and how long,
/// then the pictures.
fn shots(pack: &'static [u8]) -> impl Iterator<Item = (u16, Shot)> {
    let number = move |at: usize| {
        let bytes = pack.get(at..at + 4)?;
        Some(u32::from_le_bytes(bytes.try_into().ok()?))
    };
    let count = if pack.starts_with(b"ZCR1") {
        number(4).unwrap_or(0) as usize
    } else {
        0
    };
    let mut from = 8 + count * 8;
    (0..count).map_while(move |i| {
        let what = number(8 + i * 8)?;
        let length = number(12 + i * 8)? as usize;
        let bytes = pack.get(from..from.checked_add(length)?)?;
        from += length;
        let at = (what >> 16) as u16;
        Some((what as u16, Shot { at, bytes }))
    })
}

/// A packed picture is twice as high as it is wide: what is seen, over how
/// much of it covers what is behind.
fn unpack(bytes: &[u8]) -> Option<Arc<RenderImage>> {
    let both = image::load_from_memory_with_format(bytes, image::ImageFormat::Jpeg)
        .ok()?
        .into_rgb8();
    let side = both.width();
    if both.height() != side * 2 {
        return None;
    }
    let half = (side * side) as usize;
    let (seen, cover) = both.as_raw().split_at(half * 3);
    let mut out = Vec::with_capacity(half * 4);
    for (seen, cover) in seen.as_chunks::<3>().0.iter().zip(cover.as_chunks::<3>().0) {
        // Packing leaves a breath of grey where there was nothing.
        let a = if cover[1] < 4 { 0 } else { cover[1] };
        let part = |c: u8| {
            if a == 0 {
                0
            } else {
                (u32::from(c) * 255 / u32::from(a)).min(255) as u8
            }
        };
        out.extend([part(seen[0]), part(seen[1]), part(seen[2]), a]);
    }
    let pixels = image::RgbaImage::from_raw(side, side, out)?;
    Some(Arc::new(crate::media::render(pixels)))
}

fn picture(kin: Kin, state: State, what: u16) -> Option<Arc<RenderImage>> {
    let key = (kin, state, what);
    let ready = KEPT.with_borrow(|kept| kept.get(&key).cloned());
    ready.or_else(|| {
        let shot = *kin.shots(what).iter().find(|s| s.at == state as u16)?;
        let picture = unpack(shot.bytes)?;
        KEPT.with_borrow_mut(|kept| kept.insert(key, picture.clone()));
        Some(picture)
    })
}

/// The small one, for a place that draws pictures itself.
pub fn face(kin: Kin, state: State) -> Option<Arc<RenderImage>> {
    picture(kin, state, SMALL)
}

fn kept(kin: Kin, state: State, what: u16, side: Pixels) -> gpui::Div {
    let picture = picture(kin, state, what);
    gpui::div()
        .flex_none()
        .size(side)
        .children(picture.map(|picture| img(ImageSource::Render(picture)).size(side)))
}

/// The chosen one among words, as large as a sign.
pub fn small(state: State, side: Pixels) -> gpui::Div {
    kept(chosen(), state, SMALL, side)
}

/// The chosen one, as large as the place it is given.
pub fn filling(state: State) -> gpui::Div {
    let picture = picture(chosen(), state, SMALL);
    gpui::div()
        .size_full()
        .children(picture.map(|picture| img(ImageSource::Render(picture)).size_full()))
}

/// The chosen one at the start of a row that asks it.
pub fn lead() -> Lead {
    face(chosen(), State::Rests).map_or(Lead::Sign(zephium_ui::sign::Sign::Agent), Lead::Picture)
}

/// Who does a piece of work, as it stands in a row. What failed keeps the
/// mark that says so.
pub fn at_work(state: RunState) -> gpui::AnyElement {
    works(state, zephium_ui::tokens::size::icon_l())
}

/// The same in a size of its own, for what grows with the canvas.
pub fn works(state: RunState, side: Pixels) -> gpui::AnyElement {
    match does(state) {
        Some(does) => small(does, side).into_any_element(),
        None => RunMark::new(state).size(side).into_any_element(),
    }
}

/// The same at the start of a row of the tree.
pub fn leads(state: RunState) -> Lead {
    does(state)
        .and_then(|does| picture(chosen(), does, SMALL))
        .map_or(Lead::Run(state), |picture| Lead::By(state, picture))
}

fn does(state: RunState) -> Option<State> {
    Some(match state {
        RunState::Failed => return None,
        RunState::Starting => State::Rests,
        RunState::Working(_) => State::Reads,
        RunState::Waiting => State::Asks,
        RunState::Stopped => State::Sleeps,
        RunState::Done => State::Found,
    })
}

/// One to choose from.
pub fn tile(kin: Kin, side: Pixels) -> gpui::Div {
    kept(kin, State::Rests, TILE, side)
}

fn moment(ms: u16) -> Duration {
    Duration::from_micros(u64::from(ms) * 1000)
}

/// What is shown next: when, and what of which way that is.
struct Step {
    due: Duration,
    place: (State, usize),
    bytes: &'static [u8],
}

/// Pictures unpacked ahead of the one that is seen.
const AHEAD: usize = 3;

struct Play {
    steps: async_channel::Receiver<(Duration, (State, usize), Arc<RenderImage>)>,
    next: Option<(Duration, (State, usize), Arc<RenderImage>)>,
    began: Option<Instant>,
    /// When the picture that is seen was due.
    shown: Duration,
    _unpack: Task<()>,
}

/// A large one, that moves when it is told what to do.
pub struct Creature {
    kin: Kin,
    state: State,
    side: Pixels,
    /// How far it is on the way from rest to a state. Nought is rest.
    place: (State, usize),
    shown: Option<Arc<RenderImage>>,
    play: Option<Play>,
}

impl Creature {
    pub fn new(kin: Kin, state: State, side: Pixels) -> Self {
        let mut this = Self {
            kin,
            state,
            side,
            place: (state, usize::MAX),
            shown: None,
            play: None,
        };
        this.shown = this.still();
        this
    }

    /// One that takes its picture with it when it goes.
    pub fn visiting(kin: Kin, side: Pixels, cx: &mut App) -> gpui::Entity<Self> {
        use gpui::AppContext as _;
        cx.new(|cx| {
            let gone = cx.on_release(|it: &mut Self, cx| {
                it.play = None;
                it.show(None, cx);
            });
            gone.detach();
            Self::new(kin, State::Sleeps, side)
        })
    }

    pub fn state(&self) -> State {
        self.state
    }

    fn still(&self) -> Option<Arc<RenderImage>> {
        let stills = self.kin.shots(STILL);
        unpack(stills.get(self.state as usize)?.bytes)
    }

    fn show(&mut self, picture: Option<Arc<RenderImage>>, cx: &mut App) {
        if let Some(old) = std::mem::replace(&mut self.shown, picture) {
            cx.drop_image(old, None);
        }
    }

    /// Another one takes its place, doing the same.
    pub fn become_kin(&mut self, kin: Kin, cx: &mut Context<Self>) {
        if self.kin != kin {
            self.kin = kin;
            self.stand(cx);
        }
    }

    /// Is as it is meant to be at once.
    fn stand(&mut self, cx: &mut Context<Self>) {
        self.halt(cx);
        self.place = (self.state, usize::MAX);
        let still = self.still();
        self.show(still, cx);
        cx.notify();
    }

    pub fn to(&mut self, state: State, still: bool, cx: &mut Context<Self>) {
        if self.state == state {
            return;
        }
        self.state = state;
        if still {
            self.stand(cx);
            return;
        }
        self.halt(cx);
        let steps = self.route();
        let (send, steps_in) = async_channel::bounded(AHEAD);
        let unpacking = cx.background_executor().spawn(async move {
            for step in steps {
                let Some(picture) = unpack(step.bytes) else {
                    continue;
                };
                if send.send((step.due, step.place, picture)).await.is_err() {
                    return;
                }
            }
        });
        // What was unpacked for the way not taken has never been painted.
        self.play = Some(Play {
            steps: steps_in,
            next: None,
            began: None,
            shown: Duration::ZERO,
            _unpack: unpacking,
        });
        cx.notify();
    }

    /// From where it is, back over rest, to the state it is meant to be in.
    fn route(&self) -> Vec<Step> {
        let way = |to: State| {
            let mut shots = self.kin.shots(WAYS + to as u16 - 1);
            // The last is only the moment at which it stands still.
            let end = shots.pop().map_or(0, |last| last.at);
            (shots, moment(end))
        };
        let stills = self.kin.shots(STILL);
        let still = |state: State| stills.get(state as usize).map(|s| s.bytes);
        let (on, at) = self.place;
        let mut steps = Vec::new();
        let mut now = Duration::ZERO;
        let mut from = 0;
        if on != State::Rests && at > 0 {
            let (shots, _) = way(on);
            let at = at.min(shots.len() + 1);
            if on == self.state {
                from = at;
            } else {
                // Slow, quick, slow: as long as there is way to go.
                let whole =
                    motion::to_rest().mul_f32((at as f32 / shots.len().max(1) as f32).min(1.));
                for k in (0..at).rev() {
                    let part = (at - k) as f32 / at as f32;
                    let due = whole.mul_f32((1. - 2. * part).acos() / std::f32::consts::PI);
                    let bytes = if k == 0 {
                        still(State::Rests)
                    } else {
                        shots.get(k - 1).map(|s| s.bytes)
                    };
                    let place = (if k == 0 { State::Rests } else { on }, k);
                    steps.extend(bytes.map(|bytes| Step { due, place, bytes }));
                }
                now = whole;
            }
        }
        if self.state != State::Rests {
            let (shots, end) = way(self.state);
            let gone = from.checked_sub(1).and_then(|k| shots.get(k));
            let gone = gone.map_or(Duration::ZERO, |s| moment(s.at));
            let due = |at: Duration| now + at.saturating_sub(gone);
            for (k, shot) in shots.iter().enumerate().skip(from) {
                steps.push(Step {
                    due: due(moment(shot.at)),
                    place: (self.state, k + 1),
                    bytes: shot.bytes,
                });
            }
            steps.extend(still(self.state).map(|bytes| Step {
                due: due(end),
                place: (self.state, shots.len() + 1),
                bytes,
            }));
        }
        steps
    }

    /// Shows what is due. Frames are asked for only while something is.
    fn advance(&mut self, window: &mut Window, cx: &mut App) {
        let now = cx.background_executor().now();
        let mut done = Vec::new();
        while let Some(play) = &mut self.play {
            if play.next.is_none() {
                match play.steps.try_recv() {
                    Ok(next) => play.next = Some(next),
                    Err(async_channel::TryRecvError::Empty) => break,
                    Err(async_channel::TryRecvError::Closed) => {
                        self.play = None;
                        break;
                    }
                }
            }
            let gone = now.duration_since(*play.began.get_or_insert(now));
            let Some((due, place, picture)) = play.next.take_if(|next| next.0 <= gone) else {
                break;
            };
            play.shown = due;
            self.place = place;
            done.extend(self.shown.replace(picture));
        }
        for old in done {
            cx.drop_image(old, Some(window));
        }
        if self.play.is_some() {
            window.request_animation_frame();
        }
    }

    /// The picture on its way in, and how far it is.
    fn coming(&self, now: Instant) -> Option<(Arc<RenderImage>, f32)> {
        let play = self.play.as_ref()?;
        let (due, _, picture) = play.next.as_ref()?;
        let gone = now.duration_since(play.began?).saturating_sub(play.shown);
        let whole = due.saturating_sub(play.shown).as_secs_f32();
        Some((picture.clone(), (gone.as_secs_f32() / whole).min(1.)))
    }

    /// Leaves the way it was on.
    fn halt(&mut self, cx: &mut App) {
        let next = self.play.take().and_then(|play| play.next);
        if let Some((_, _, picture)) = next {
            cx.drop_image(picture, None);
        }
    }
}

impl Render for Creature {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.advance(window, cx);
        // One picture gives way to the next, so that it moves as often as the
        // screen draws, however few pictures there are.
        let coming = self.coming(cx.background_executor().now());
        let picture = |picture: Arc<RenderImage>, seen: f32| {
            img(ImageSource::Render(picture))
                .absolute()
                .size(self.side)
                .opacity(seen)
        };
        gpui::div()
            .relative()
            .flex_none()
            .size(self.side)
            .children(self.shown.clone().map(|shown| picture(shown, 1.)))
            .children(coming.map(|(next, seen)| picture(next, seen)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::px;
    use zephium_core::preferences::Preference;

    #[test]
    fn every_character_has_every_state_and_every_way() {
        let mut names = std::collections::HashSet::new();
        for kin in Kin::all() {
            assert!(names.insert(kin.id()));
            assert_eq!(Kin::named(kin.id()), Some(kin));
            assert!(Preference::Character.spec().accepts(kin.id()));
            for what in [STILL, SMALL] {
                let shots = kin.shots(what);
                let at: Vec<_> = shots.iter().map(|s| s.at).collect();
                assert_eq!(at, [0, 1, 2, 3, 4], "{} {what}", kin.id());
                for shot in shots {
                    assert!(unpack(shot.bytes).is_some());
                }
            }
            assert_eq!(kin.shots(TILE).len(), 1);
            for state in &State::ALL[1..] {
                let shots = kin.shots(WAYS + *state as u16 - 1);
                assert!(shots.len() > 8, "{} {state:?}", kin.id());
                assert!(shots.is_sorted_by_key(|s| s.at));
                assert!(shots.last().unwrap().bytes.is_empty());
                assert!(unpack(shots[0].bytes).is_some());
            }
        }
        assert!(!Preference::Character.spec().accepts("gaze"));
    }

    #[test]
    fn it_goes_back_over_rest_and_turns_round_where_it_is() {
        let mut it = Creature::new(Kin(0), State::Reads, px(0.));
        it.state = State::Asks;
        let steps = it.route();
        let rest = steps
            .iter()
            .position(|s| s.place.0 == State::Rests)
            .unwrap();
        assert!(steps[..rest].iter().all(|s| s.place.0 == State::Reads));
        assert!(steps[rest + 1..].iter().all(|s| s.place.0 == State::Asks));
        assert!(steps.is_sorted_by_key(|s| s.due));
        // Called back half way, it needs no more than the way it came.
        it.place = (State::Asks, 5);
        it.state = State::Rests;
        let steps = it.route();
        assert_eq!(steps.len(), 5);
        assert!(steps.last().unwrap().due < motion::to_rest() / 2);
        // And on again, it goes on from there.
        it.state = State::Asks;
        let steps = it.route();
        assert_eq!(steps[0].place, (State::Asks, 6));
        assert!(steps[0].due < motion::to_rest() / 4);
    }

    #[test]
    fn a_damaged_pack_gives_nothing() {
        assert_eq!(shots(b"").count(), 0);
        assert_eq!(shots(b"ZCR1\xff\xff\xff\xff").count(), 0);
        assert_eq!(shots(b"ZCR1\x01\0\0\0\0\0\0\0\xff\0\0\0abc").count(), 0);
        assert!(unpack(b"not a picture").is_none());
    }
}
