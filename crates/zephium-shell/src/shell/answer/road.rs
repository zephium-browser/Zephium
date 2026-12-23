//! The way there that an answer comes with: its steps, who does each, and
//! the places of what they make.

use zephium_ui::maker::{Maker, MakerMark};
use zephium_ui::parts::answer::{self as look, Act, WHO};
use zephium_ui::parts::found::Scale;
use zephium_ui::parts::{Avatar, Face, Handler, RunState, Stand};
use zephium_ui::sign::{Glyph, Sign};
use zephium_ui::tokens::{space, text, Look};

use super::layer::Sight;
use super::*;
use crate::shell::creature;
use gpui::Pixels;

/// Who does a step.
#[derive(Clone)]
pub enum By {
    /// Their name, and what they are known by.
    You(SharedString, Face),
    Zephium,
    /// Another agent, by its maker.
    Agent(Option<Maker>),
    /// Something that was recorded once.
    Workflow,
}

/// What a step made, as it is seen before it is opened.
#[derive(Clone)]
pub struct Made {
    pub head: SharedString,
    pub words: SharedString,
    pub picture: Option<Arc<RenderImage>>,
}

#[derive(Clone)]
pub struct LegView {
    pub title: SharedString,
    /// What it does, asks, found or failed at.
    pub line: SharedString,
    /// The line is for the person to act on.
    pub loud: bool,
    pub stand: Stand,
    pub at: RunState,
    pub by: By,
    pub who: SharedString,
    /// One press ends it: it is theirs, or waits for their look.
    pub ends: bool,
    /// Its own work, to be looked at.
    pub opens: bool,
    /// What will be there once it is done.
    pub makes: SharedString,
    pub made: Option<Made>,
}

#[derive(Clone)]
pub struct RoadView {
    pub legs: Vec<LegView>,
    pub begun: bool,
    /// The answer is finished, so it can be changed and started.
    pub open: bool,
}

/// What the person does on it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum OnRoad {
    Start,
    /// Choose who does this step, from here.
    Give(usize, gpui::Point<Pixels>),
    End(usize),
    Open(usize),
}

/// As wide as the steps stand, beside something and alone.
const BESIDE: (f32, f32) = (400., 472.);
const ALONE: f32 = 616.;
/// From here on they stand beside what was held against each other.
pub(super) const ABREAST: f32 = 1000.;
const GAP: f32 = 16.;
/// A place for something to come, and how many of them stand at once.
const PLACE: f32 = 220.;
const COMING: usize = 4;

/// How wide what stands before the steps is, where they are beside it.
pub(super) fn before(width: f32) -> f32 {
    width - beside(width) - GAP
}

fn beside(width: f32) -> f32 {
    (width * 0.42).clamp(BESIDE.0, BESIDE.1).round()
}

impl LegView {
    fn mark(&self, side: f32, look: &Look, s: Scale) -> AnyElement {
        let size = s.at(side);
        match &self.by {
            By::You(name, face) => Avatar::new(name.clone())
                .face(face.clone())
                .size(size)
                .into_any_element(),
            By::Zephium => creature::works(self.at, s.at(side * 1.2)),
            _ if self.at == RunState::Failed => creature::works(self.at, size),
            By::Agent(Some(maker)) => MakerMark::new(*maker).size(size).into_any_element(),
            By::Agent(None) => Glyph::new(Sign::Agent)
                .size(size)
                .color(look.ink.secondary)
                .into_any_element(),
            By::Workflow => Glyph::new(Sign::Play)
                .size(size)
                .color(look.ink.secondary)
                .into_any_element(),
        }
    }
}

impl AnswerLayer {
    fn on_road(&self, card: CardId, does: OnRoad, cx: &mut Context<Self>) -> Handler {
        self.act(cx, move |_, cx| cx.emit(AnswerIntent::Road(card, does)))
    }

    /// The steps, each with who does it.
    pub(super) fn road(
        &mut self,
        (card, road): (CardId, &RoadView),
        width: f32,
        sight: &Sight,
        cx: &mut Context<Self>,
    ) -> look::Road {
        let (s, look) = (sight.scale, sight.look);
        let done = road.legs.iter().filter(|leg| leg.stand.closed()).count();
        let mut legs = Vec::with_capacity(road.legs.len());
        for (i, leg) in road.legs.iter().enumerate() {
            let ink = match (leg.at, leg.loud) {
                (RunState::Failed, _) => look.status.bad.text,
                (_, true) => look.status.wait.text,
                _ => look.ink.secondary,
            };
            let layer = cx.weak_entity();
            let choose: look::GiveAt = std::rc::Rc::new(move |at, _, cx| {
                let give = AnswerIntent::Road(card, OnRoad::Give(i, at));
                let _ = layer.update(cx, |_, cx| cx.emit(give));
            });
            legs.push(look::Leg {
                id: i,
                title: leg.title.clone(),
                line: (!leg.line.is_empty()).then(|| (leg.line.clone(), ink)),
                stand: leg.stand,
                mark: leg.mark(WHO, &look, s),
                who: leg.who.clone(),
                tick: leg.ends.then(|| self.on_road(card, OnRoad::End(i), cx)),
                choose: (road.open && !leg.stand.closed()).then_some(choose),
                open: leg.opens.then(|| self.on_road(card, OnRoad::Open(i), cx)),
            });
        }
        // What only the person does doesn't start: it is theirs to keep.
        let theirs = road.legs.iter().all(|leg| matches!(leg.by, By::You(..)));
        let foot = (!road.begun && road.open).then(|| {
            let does = if theirs { "Add to Tasks" } else { "Start" };
            let start = Act::new(does, self.on_road(card, OnRoad::Start, cx)).main();
            div()
                .flex()
                .items_center()
                .gap(s.of(space::s12()))
                .child(start.draw("start-the-way", &look, s))
                .children((!theirs).then(|| {
                    let says = "Nothing starts before you say so.";
                    look::words(says, text::body(), 1, look.ink.secondary, s)
                }))
                .into_any_element()
        });
        look::Road {
            name: match theirs {
                true => "What is left for you".into(),
                false => "How we get there".into(),
            },
            count: road
                .begun
                .then(|| format!("{done} of {}", road.legs.len()).into()),
            legs,
            foot,
            width: width.min(ALONE),
            scale: s,
        }
    }

    /// The things its steps make, each in the place it has had since before.
    pub(super) fn places(
        &mut self,
        (card, road): (CardId, &RoadView),
        width: f32,
        sight: &Sight,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let (s, look) = (sight.scale, sight.look);
        // What is there, and what somebody else is to make. Of what only the
        // person can do, the very next thing has a place; a line says the rest,
        // and all of it where there is only one.
        let next = road.legs.iter().position(|leg| !leg.stand.closed());
        let next = next.filter(|_| road.legs.len() > 1);
        let mut room = COMING;
        let made: Vec<_> = (road.legs.iter().enumerate())
            .filter(|(i, leg)| {
                let theirs = matches!(leg.by, By::You(..));
                let comes = !leg.makes.is_empty() && (!theirs || next == Some(*i)) && room > 0;
                room -= usize::from(leg.made.is_none() && comes);
                leg.made.is_some() || comes
            })
            .collect();
        if made.is_empty() {
            return None;
        }
        let abreast = width >= ABREAST;
        let two = width >= 640. && made.len() > 1;
        let mut lines = div().flex().flex_col().gap(s.at(GAP));
        for (row, pair) in made.chunks(if two { 2 } else { 1 }).enumerate() {
            let mut line = div().flex().gap(s.at(GAP));
            for (n, (i, leg)) in pair.iter().enumerate() {
                let wide = match (two, abreast, n) {
                    (false, ..) => width.min(before(BROAD_ENOUGH)),
                    (true, true, 0) => before(width),
                    (true, true, _) => beside(width),
                    (true, false, _) => (width - GAP) / 2.,
                };
                let drawn = match &leg.made {
                    Some(made) => {
                        let open = self.on_road(card, OnRoad::Open(*i), cx);
                        let name = match leg.makes.is_empty() {
                            true => leg.title.clone(),
                            false => leg.makes.clone(),
                        };
                        look::Made {
                            id: *i,
                            mark: leg.mark(16., &look, s),
                            name,
                            head: made.head.clone(),
                            words: made.words.clone(),
                            picture: made.picture.clone(),
                            size: (wide, PLACE),
                            open,
                        }
                        .draw(&look, s)
                        .into_any_element()
                    }
                    None => {
                        let line = match !road.begun || leg.line.is_empty() {
                            true => leg.title.clone(),
                            false => leg.line.clone(),
                        };
                        let mark = leg.mark(16., &look, s);
                        let size = (wide, PLACE);
                        look::place(leg.makes.clone(), line, mark, size, &look, s)
                            .into_any_element()
                    }
                };
                line = line.child(self.coming(("place", row, n, leg.made.is_some()), drawn, sight));
            }
            lines = lines.child(line);
        }
        Some(lines)
    }
}

/// A single place is no wider than beside the steps.
const BROAD_ENOUGH: f32 = 1108.;
