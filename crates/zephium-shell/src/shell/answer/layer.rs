//! What is kept of an answer between frames, and the frame itself.

use zephium_ui::movement::Opening;
use zephium_ui::parts::answer::{Marks, Scale, Trace};
use zephium_ui::parts::found::{cables, Cable};
use zephium_ui::tokens::{motion, text, Look};

use super::pictures::Looks;
use super::*;

/// Between an answer and the next, which stands to its right.
pub(in crate::shell) const TURN: f32 = 140.;

/// The answer and its run, drawn over the canvas in world space.
pub struct AnswerLayer {
    pub(in crate::shell) question: Option<QuestionCard>,
    frame: Entity<(Camera, Rect)>,
    /// The canvas it lies on, which moves by a drag where the hand is chosen.
    canvas: Option<gpui::WeakEntity<Canvas>>,
    /// The words of it that are marked.
    pub(super) marks: Marks,
    prior_events: Option<gpui::Subscription>,
    pub(in crate::shell) history: Vec<Entity<AnswerLayer>>,
    pub(in crate::shell) doc: Option<(std::rc::Rc<AnswerView>, Point)>,
    pub(super) plan: Option<std::rc::Rc<super::sheet::Plan>>,
    pub(super) now: Option<(u64, Now)>,
    /// What the controls were set to when the words were written.
    pub(super) written: HashMap<u16, i64>,
    pub(super) picks: HashMap<u16, Option<Cite>>,
    pub(super) cards: HashMap<CardId, Rect>,
    pub(super) arrived: HashMap<u16, Instant>,
    /// When each thing of it was first there, by what it is.
    pub(super) came: HashMap<u64, Instant>,
    /// How wide its head runs, by the words and the room there is.
    pub(super) evened: HashMap<u64, f32>,
    /// All of it was there before it was first drawn, so nothing comes in.
    pub(super) settled: bool,
    /// It stands on the canvas, where the person can write in it.
    pub(super) free: bool,
    /// The thing the pointer is on, and the one that is asked about.
    pub(super) at: Option<usize>,
    pub(super) about: Option<(usize, SharedString)>,
    /// Where its things stand, so that one put elsewhere goes there.
    pub(super) spots: std::rc::Rc<std::cell::RefCell<super::stands::glide::Spots>>,
    /// What they said about it, which had all of it written again.
    pub(super) renewed: super::stands::Renewed,
    /// The lines of its tables, while they are being filled in.
    pub(super) tables: super::stands::Tables,
    /// The pages that stand in it as things of their own.
    pub(super) stood: Vec<Cite>,
    /// What was asked on from this answer, once it is an earlier one, and
    /// the thing it was about.
    pub(super) followed: Option<SharedString>,
    pub(super) led: Option<usize>,
    /// It was asked on another day, and stands before what came of it.
    restored: bool,
    /// Comparison rows on their way from an earlier place: block, option, from.
    moving: HashMap<(u16, usize), (f32, Instant)>,
    /// Chart values on their way from earlier ones.
    bars: HashMap<u16, (Vec<f32>, Instant)>,
    /// The column a pick left, and when.
    left: HashMap<u16, (usize, Instant)>,
    /// What a control changed: block and the place in it.
    fresh: HashMap<(u16, usize), Instant>,
    pub(super) hover: Option<Cite>,
    /// The part the pointer is on.
    pub(super) over: Option<u16>,
    /// Site icons tuned to the appearance they are drawn on.
    pub(super) icons: crate::shell::icons::Icons,
    pub(super) looks: Looks,
    /// The view of its blocks, and who finds what they show.
    pub(super) of_blocks: Option<super::stands::blocks::Kept>,
    pub(super) finds: Finds,
    /// How far to the right each column beside its first part reaches.
    pub(super) ends: std::rc::Rc<std::cell::RefCell<Vec<f32>>>,
    /// The composition's size in canvas units, as last laid out.
    pub(super) extent: std::rc::Rc<std::cell::Cell<Option<Point>>>,
    /// The size of the way that leads to it.
    pub(super) way_extent: std::rc::Rc<std::cell::Cell<Option<Point>>>,
    pub(super) way_measured: std::rc::Rc<std::cell::Cell<f32>>,
    /// The nearness it was measured at.
    pub(super) measured_at: std::rc::Rc<std::cell::Cell<f32>>,
    #[cfg(feature = "check-app")]
    pub(in crate::shell) measured: Option<super::sheet::Probe>,
    /// Where the button stands that asks again with what is set now.
    #[cfg(all(debug_assertions, feature = "check-app"))]
    pub(in crate::shell) anew: crate::shell::check::Target,
    /// Plans already turned into tasks, and parts kept as cards.
    pub(super) made: HashSet<u16>,
    /// What the answer said and picked as it was written, to tell what a control has outdated.
    pub(super) first: Option<First>,
    /// How high its words have been.
    pub(super) high: std::rc::Rc<std::cell::Cell<f32>>,
    /// The whole answer is on the person's list.
    pub(super) tasked: bool,
    pub(super) copied: Option<gpui::Task<()>>,
    /// How wide the sheet was, how wide it is to be, and since when.
    pub(super) wide: Option<(f32, f32, Instant)>,
    /// As wide as the window lets it be, as last laid out.
    pub(super) room: f32,
    /// The way to the answer is shown again, how far it is open, and how
    /// high it is.
    pub(super) unfolded: bool,
    pub(super) failures: bool,
    pub(super) fold: Opening,
    /// How far the sheet has become its picture and its name.
    pub(super) far: Opening,
    pub(super) fold_high: std::rc::Rc<std::cell::Cell<f32>>,
    /// When each page was first opened.
    pub(super) landed: HashMap<String, Instant>,
    /// The search as it branches out while it is read.
    pub(super) reads: super::stands::way::Reads,
    /// The note that holds what the answer wrote, while nobody put it
    /// elsewhere, and its words once they are there.
    pub(super) noted: Option<(CardId, Option<SharedString>)>,
    /// The person has had the finished answer before them.
    seen: bool,
    pub(super) further: Option<(Entity<InputState>, gpui::Subscription)>,
    /// Where they answer what it asks while it works.
    pub(super) reply: Option<(Entity<InputState>, gpui::Subscription)>,
    /// What of that the answer went by they put something else in place of.
    pub(super) changed: Option<String>,
    /// The place in it that is written in.
    pub(super) writing: Option<super::hands::Writing>,
    /// Where the light of a ring stands, for a still picture.
    pub(super) turning: zephium_ui::parts::Turning,
}

/// An answer as it was written, before a control moved.
pub(super) struct First {
    pub name: SharedString,
    pub picks: HashMap<u16, Option<usize>>,
}

impl EventEmitter<AnswerIntent> for AnswerLayer {}

/// How the canvas lies under the window in this frame.
pub(super) struct Sight {
    camera: Camera,
    view: Rect,
    pub scale: Scale,
    pub look: Look,
}

impl Sight {
    /// Of something that lies on no canvas.
    pub fn still(width: f32, scale: Scale, look: Look) -> Self {
        Self {
            camera: Camera::default(),
            view: Rect::new(0., 0., width, width),
            scale,
            look,
        }
    }
    pub fn at(&self, world: Rect) -> Rect {
        let r = self.camera.project(world, self.view);
        r.translated(Point::default() - self.view.origin)
    }
    pub fn point(&self, x: f32, y: f32) -> gpui::Point<gpui::Pixels> {
        let p = self.camera.screen(Point::new(x, y), self.view) - self.view.origin;
        gpui::point(px(p.x), px(p.y))
    }
    pub fn frame(&self) -> (Camera, Rect) {
        (self.camera, self.view)
    }
    /// How wide the canvas is in the window.
    pub fn wide(&self) -> f32 {
        self.view.size.x
    }
    pub fn sees(&self, world: Rect) -> bool {
        self.at(world)
            .overlaps(Rect::new(0., 0., self.view.size.x, self.view.size.y))
    }
    /// The ink of a line. It covers what is under it, so lines that run
    /// together are no darker than one.
    pub fn ink(&self, lit: bool) -> gpui::Hsla {
        let look = &self.look;
        look.tone
            .well
            .blend(if lit { look.ink.secondary } else { look.link })
    }
    /// A line that leaves one place level and comes level to the other.
    pub fn cable(&self, from: Point, to: Point, lit: bool) -> (bool, Cable) {
        // Enough of them that no step is seen.
        const STEPS: usize = 24;
        let steps = if (from.y - to.y).abs() > 1. { STEPS } else { 1 };
        let at = |i: usize| {
            let t = i as f32 / steps as f32;
            // A curve whose ends are pulled level to halfway across.
            let across = 1.5 * t * (1. - t) + t * t * t;
            let down = t * t * (3. - 2. * t);
            self.point(
                from.x + (to.x - from.x) * across,
                from.y + (to.y - from.y) * down,
            )
        };
        let line = Cable {
            points: (0..=steps).map(at).collect(),
            ink: self.ink(lit),
            dot: true,
        };
        (lit, line)
    }
}

impl AnswerLayer {
    /// The words of an answer that is only told, with the pages they rest on.
    #[cfg(test)]
    pub(in crate::shell) fn margin_words(
        &self,
        doc: &AnswerView,
        words: &[zephium_host::cards::runs::Span],
        cx: &gpui::App,
    ) -> Vec<zephium_ui::parts::answer::Run> {
        self.runs(doc, words, &Sight::still(0., Scale(1.), cx.look()))
    }

    pub(in crate::shell) fn margin(
        &mut self,
        doc: &AnswerView,
        width: f32,
        trace: Trace,
        (marks, led): (Vec<Vec<AnyElement>>, bool),
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        use zephium_ui::{
            parts::Typed as _,
            tokens::{space, text},
        };
        let sight = Sight::still(width, Scale(1.), cx.look());
        if let Some(layout) = &doc.stands {
            return vec![self.column(doc, layout, (width, led), (&sight, &trace), cx)];
        }
        if doc.written() {
            return vec![self.paper_of(doc, width, (&sight, &trace), (false, false), cx)];
        }
        doc.blocks
            .iter()
            .zip(marks)
            .filter_map(|(block, mut marks)| {
                let mut section = div()
                    .id(("talk-part", block.id as usize))
                    .flex()
                    .flex_col()
                    .gap(space::s8());
                match &block.part {
                    Part::Text {
                        title, text: words, ..
                    } if !marks.is_empty() => {
                        if !title.is_empty() {
                            section = section.child(div().step(text::title()).child(title.clone()));
                        }
                        section = section.child(zephium_ui::parts::answer::cited_text(
                            words.clone(),
                            std::mem::take(&mut marks),
                            &sight.look,
                        ));
                    }
                    Part::Text { .. }
                    | Part::Excerpt { .. }
                    | Part::Figures { .. }
                    | Part::Table { .. } => {
                        let drawn = self.part(doc, block, width, &sight, cx)?;
                        if !drawn.name.is_empty() {
                            section = section.child(div().step(text::title()).child(drawn.name));
                        }
                        section = section.child(drawn.body);
                    }
                    _ => {
                        section =
                            section.child(div().step(text::reading()).child(block.part.kept()?))
                    }
                }
                if !marks.is_empty() {
                    section = section.child(div().flex().flex_wrap().children(marks));
                }
                Some(section.into_any_element())
            })
            .collect()
    }

    /// One stretch of a written answer, where it stands among others as a row
    /// of a conversation.
    pub(in crate::shell) fn margin_part(
        &mut self,
        doc: &AnswerView,
        part: (super::Stretch, Option<usize>, Option<&Block>),
        width: f32,
        trace: &Trace,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let sight = Sight::still(width, Scale(1.), cx.look());
        self.free = false;
        self.stretch(doc, part, width, (&sight, trace), false, cx)
    }

    pub fn new(canvas: Entity<Canvas>, cx: &mut Context<Self>) -> Self {
        Self {
            canvas: Some(canvas.downgrade()),
            ..Self::with_frame(canvas.read(cx).projection.frame.clone())
        }
    }
    fn with_frame(frame: Entity<(Camera, Rect)>) -> Self {
        Self {
            frame,
            canvas: None,
            marks: Default::default(),
            doc: None,
            history: vec![],
            prior_events: None,
            plan: None,
            question: None,
            now: None,
            written: Default::default(),
            picks: Default::default(),
            cards: HashMap::new(),
            arrived: HashMap::new(),
            came: HashMap::new(),
            evened: HashMap::new(),
            settled: false,
            free: false,
            at: None,
            about: None,
            spots: Default::default(),
            renewed: Default::default(),
            tables: Default::default(),
            stood: vec![],
            followed: None,
            led: None,
            restored: false,
            moving: HashMap::new(),
            bars: HashMap::new(),
            left: HashMap::new(),
            fresh: HashMap::new(),
            hover: None,
            over: None,
            icons: Default::default(),
            looks: Default::default(),
            of_blocks: None,
            finds: Finds::default(),
            extent: Default::default(),
            ends: Default::default(),
            way_extent: Default::default(),
            way_measured: Default::default(),
            measured_at: Default::default(),
            #[cfg(feature = "check-app")]
            measured: None,
            #[cfg(all(debug_assertions, feature = "check-app"))]
            anew: Default::default(),
            made: Default::default(),
            first: None,
            high: Default::default(),
            tasked: false,
            copied: None,
            wide: None,
            room: f32::INFINITY,
            unfolded: false,
            failures: false,
            fold: Opening::fold(),
            far: Opening::fold(),
            fold_high: Default::default(),
            landed: HashMap::new(),
            reads: Default::default(),
            noted: None,
            seen: false,
            further: None,
            reply: None,
            changed: None,
            writing: None,
            turning: zephium_ui::parts::Turning::Going,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.doc.is_none() && self.question.is_none()
    }

    /// Shows the work behind a finished answer, or folds it again.
    pub fn show_work(&mut self, on: bool, cx: &mut Context<Self>) {
        self.unfold(on, cx);
    }

    /// The light of every ring stands still, `seconds` into its turn.
    pub fn hold_still(&mut self, seconds: f32) {
        self.turning = zephium_ui::parts::Turning::Caught(seconds);
    }

    pub(in crate::shell) fn place(&self) -> Option<(CardId, Point)> {
        self.doc.as_ref().map(|(v, at)| (v.card, *at))
    }

    /// All of it, with what was asked before, goes as far as this.
    pub(in crate::shell) fn shift(&mut self, by: Point, cx: &mut Context<Self>) {
        if by.x.abs() < 0.5 && by.y.abs() < 0.5 {
            return;
        }
        for turn in &self.history {
            turn.update(cx, |turn, cx| turn.shift(by, cx));
        }
        if let Some(q) = &mut self.question {
            q.at = q.at + by;
        }
        if let Some((_, at)) = &mut self.doc {
            *at = *at + by;
        }
        self.reads.shift(by);
        cx.notify();
    }

    /// Where the answer's source cards are, so a figure can point at its own.
    pub fn set_cards(&mut self, cards: HashMap<CardId, Rect>, cx: &mut Context<Self>) {
        if self.cards != cards {
            self.cards = cards;
            cx.notify();
        }
    }

    /// Goes on from the answer. It stays where it stands, with its own pages
    /// and what was `asked` of it, and what comes next is to stand at `at`.
    pub fn extend_answer(&mut self, asked: SharedString, at: Point, cx: &mut Context<Self>) {
        if let Some(doc) = self.doc.take() {
            self.further = None;
            self.writing = None;
            let next = QuestionCard {
                hits: vec![],
                asks: None,
                given: None,
                threads: vec![],
                pages: vec![],
                shows: None,
                at,
                words: asked.clone(),
                plan: vec![],
                done: false,
            };
            let question = self.question.replace(next);
            let previous = cx.new(|_| Self {
                doc: Some(doc),
                question,
                written: self.written.clone(),
                picks: self.picks.clone(),
                looks: self.looks.hand_over(),
                finds: self.finds.clone(),
                came: std::mem::take(&mut self.came),
                spots: std::mem::take(&mut self.spots),
                extent: std::mem::take(&mut self.extent),
                ends: std::mem::take(&mut self.ends),
                way_extent: std::mem::take(&mut self.way_extent),
                reads: std::mem::take(&mut self.reads),
                landed: std::mem::take(&mut self.landed),
                wide: self.wide.take(),
                room: self.room,
                cards: self.cards.clone(),
                followed: Some(asked),
                led: self.about.take().map(|(i, _)| i),
                canvas: self.canvas.clone(),
                ..Self::with_frame(self.frame.clone())
            });
            self.listen_to(&previous, cx);
            // Its blocks go with it, and it hears of them itself.
            if let Some(kept) = self.of_blocks.take() {
                previous.update(cx, |previous, cx| previous.hold_blocks(kept.view, cx));
            }
            self.history.push(previous);
            if self.history.len() > HISTORY {
                self.history.remove(0);
            }
        }
    }

    pub(in crate::shell) fn prepend_answer(
        &mut self,
        view: AnswerView,
        asked: SharedString,
        cx: &mut Context<Self>,
    ) {
        let previous = cx.new(|cx| {
            let mut l = Self::with_frame(self.frame.clone());
            l.finds = self.finds.clone();
            l.set_answer(Some((view, Point::new(0., 0.))), cx);
            l.looks.share_reader(&self.looks);
            l.followed = Some(asked);
            l.canvas = self.canvas.clone();
            l.restored = true;
            l
        });
        self.listen_to(&previous, cx);
        self.history.insert(0, previous);
    }

    /// The earlier answers stand to the left, each where it was asked, or in
    /// a row before the first of them that is known.
    pub(super) fn line_up(&self, first: Point, cx: &mut Context<Self>) {
        let mut next = first;
        for turn in self.history.iter().rev() {
            turn.update(cx, |turn, _| {
                let Some((view, at)) = &mut turn.doc else {
                    return;
                };
                if turn.restored {
                    *at = next - Point::new(super::sheet::wide(view) + TURN, 0.);
                }
                next = *at;
            });
        }
    }

    /// Where all of it stands, with what was asked before.
    pub fn span(&self, cx: &gpui::App) -> Option<Rect> {
        let earlier = self.history.iter().filter_map(|t| t.read(cx).bounds());
        earlier.chain(self.paper()).reduce(crate::model::union)
    }

    /// Its height has been seen, and is no guess.
    pub(in crate::shell) fn is_measured(&self) -> bool {
        self.extent.get().is_some()
    }

    /// They said something to it, and it is gone through again.
    pub(in crate::shell) fn has_reply(&self) -> bool {
        self.doc.as_ref().is_some_and(|(doc, _)| doc.said.is_some())
    }

    /// Whether anything of it, now or earlier, is on its way.
    fn moves(&self, cx: &gpui::App) -> bool {
        self.busy() || self.history.iter().any(|t| t.read(cx).busy())
    }

    fn listen_to(&self, previous: &Entity<Self>, cx: &mut Context<Self>) {
        cx.observe(previous, |_, _, cx| cx.notify()).detach();
        let events = cx.subscribe(previous, |_, _, intent: &AnswerIntent, cx| {
            if matches!(
                intent,
                AnswerIntent::OpenRead(..)
                    | AnswerIntent::OpenLink(..)
                    | AnswerIntent::OpenSource(_)
                    | AnswerIntent::Look(_)
                    | AnswerIntent::Keep(_)
                    | AnswerIntent::Hand(..)
            ) {
                cx.emit(intent.clone())
            }
        });
        previous.update(cx, |layer, _| layer.prior_events = Some(events));
    }

    pub(in crate::shell) fn set_note(
        &mut self,
        noted: Option<(CardId, Option<SharedString>)>,
        cx: &mut Context<Self>,
    ) {
        if self.noted != noted {
            self.noted = noted;
            cx.notify();
        }
    }

    pub fn set_question(&mut self, question: Option<QuestionCard>, cx: &mut Context<Self>) {
        match &question {
            Some(q) => self.note_landed(q, q.done || cx.look().reduce_motion),
            None => {
                self.landed.clear();
                self.forget_reads(cx);
                self.history.clear();
            }
        }
        if self.doc.is_none() && question.is_none() != self.question.is_none() {
            self.extent.set(None);
            self.wide = None;
        }
        self.question = question;
        cx.notify();
    }

    /// The same run is called by another number from here on.
    pub(in crate::shell) fn goes_by(&mut self, run: u64) {
        if let Some((number, _)) = &mut self.now {
            *number = run;
        }
    }

    /// Where the run stands, which the card of the question says too.
    pub(in crate::shell) fn set_now(&mut self, now: Option<(u64, Now)>, cx: &mut Context<Self>) {
        if now.as_ref().map(|n| n.0) != self.now.as_ref().map(|n| n.0) {
            self.unfolded = false;
            self.failures = false;
            self.landed.clear();
            self.forget_reads(cx);
            // What was asked may be there before the run that works at it.
            if let Some(q) = self.question.take() {
                self.note_landed(&q, q.done || cx.look().reduce_motion);
                self.question = Some(q);
            }
            self.fold = Opening::fold();
            self.seen = false;
        }
        self.now = now;
        cx.notify();
    }

    /// Whether what the answer comes to can be read in this view.
    fn reads(&self, sight: &Sight) -> bool {
        self.bounds().is_some_and(|answer| {
            // Its headline and what is said first. The rest stands beside it.
            let high = answer.size.y.min(200.);
            let wide = answer.size.x.min(self.first_wide());
            let says = Rect::new(answer.origin.x, answer.origin.y, wide, high);
            let at = sight.camera.project(says, sight.view);
            let (from, to) = (sight.view.origin, sight.view.end());
            sight.camera.zoom() >= 0.5
                && at.origin.x >= from.x
                && at.origin.y >= from.y
                && at.end().x <= to.x
                && at.end().y <= to.y
        })
    }

    /// What the controls were set to when the words were written, and what
    /// each comparison recommends.
    pub fn set_choices(&mut self, written: HashMap<u16, i64>, picks: HashMap<u16, Option<Cite>>) {
        self.written = written;
        self.picks = picks;
    }

    /// Shows an answer with its top left at `at`, or none. Parts already
    /// shown keep their place; new ones join the end.
    pub fn set_answer(&mut self, doc: Option<(AnswerView, Point)>, cx: &mut Context<Self>) {
        let now = Instant::now();
        let other = match (&self.doc, &doc) {
            (Some((old, _)), Some((new, _))) => old.card != new.card,
            (_, None) => true,
            (None, _) => false,
        };
        if other {
            self.further = None;
            self.writing = None;
            self.hover = None;
            self.over = None;
            self.arrived.clear();
            self.came.clear();
            self.renewed = Default::default();
            self.tables.clear();
            self.evened.clear();
            self.at = None;
            self.about = None;
            self.spots.borrow_mut().clear();
            self.moving.clear();
            self.bars.clear();
            self.left.clear();
            self.fresh.clear();
            self.made.clear();
            self.first = None;
            self.high.set(0.);
            self.tasked = false;
            self.copied = None;
            self.extent.set(None);
            self.wide = None;
        }
        let old = self.doc.as_ref().map(|(v, _)| v.card);
        let next = doc.as_ref().map(|(v, _)| v.card);
        if old != next {
            self.looks.change(old, next, cx);
        }
        match &doc {
            Some((view, _)) => {
                let first = self.doc.is_none() || cx.look().reduce_motion;
                for b in &view.blocks {
                    self.arrived.entry(b.id).or_insert(if first {
                        now - motion::open()
                    } else {
                        now
                    });
                }
            }
            None => {
                self.unfolded = false;
                self.failures = false;
                self.landed.clear();
                self.fold = Opening::fold();
                self.written.clear();
                self.picks.clear();
            }
        }
        let waited = self.doc.as_ref().map(|(old, _)| old.asks_back());
        if let (Some((old, _)), Some((new, _))) = (self.doc.take(), &doc)
            && old.card == new.card
            && !cx.look().reduce_motion
        {
            self.note_moves(&old, new, now);
        }
        if let Some((view, _)) = &doc
            && !self.moved(view)
        {
            self.first = Some(First::of(view));
        }
        if let Some((view, _)) = &doc {
            self.renewed.turn(view);
            // The field under it says what it is for.
            if view.next.is_none()
                && waited.is_some_and(|was| was != view.asks_back())
                && let Some((state, _)) = &self.further
                && state.read(cx).value().is_empty()
            {
                self.further = None;
            }
        }
        if other {
            self.of_blocks = None;
        }
        self.keep_blocks(doc.as_ref().map(|(view, _)| view), cx);
        self.doc = doc.map(|(view, at)| (std::rc::Rc::new(view), at));
        self.plan = None;
        cx.notify();
    }

    /// Whether a control is set to something else than the words were
    /// written for.
    pub(super) fn moved(&self, view: &AnswerView) -> bool {
        let set = view.controls();
        let mut written = self.written.iter();
        written.any(|(id, n)| set.get(id).is_some_and(|now| now != n))
    }

    /// Whether the words now name something else than the one thing that was
    /// picked when they were written.
    pub(super) fn outdated(&self, view: &AnswerView) -> bool {
        self.first.as_ref().is_some_and(|f| f.name != view.name())
    }

    /// Whether it says yet what it comes to.
    pub(in crate::shell) fn says(&self) -> bool {
        (self.doc.as_ref()).is_some_and(|(doc, _)| doc.stands.is_some() || doc.made.is_some())
    }

    /// Whether one line says all of it.
    pub(in crate::shell) fn is_a_line(&self) -> bool {
        use zephium_host::cards::runs::Stands;
        let doc = self.doc.as_ref().filter(|(doc, _)| doc.made.is_none());
        let stands = doc.and_then(|(doc, _)| doc.stands.as_ref());
        stands.is_some_and(|s| matches!(s.stands, Stands::Fact(_) | Stands::Said))
    }

    /// The answer's extent on the canvas, for the camera.
    pub fn bounds(&self) -> Option<Rect> {
        let (view, at) = self.doc.as_ref()?;
        let known = || self.of_blocks.as_ref().map(|kept| kept.size);
        let size = self.extent.get().or_else(known);
        let size = size.unwrap_or_else(|| super::sheet::guess(view));
        // On its way to another width it already counts as that wide, and the
        // last frame may have caught it there.
        let wide = super::sheet::wide(view).min(self.room);
        // What stands beside its first part is there as well.
        let all = match view.stands.is_some() || view.made.is_some() {
            true => wide.max(size.x),
            false => wide,
        };
        Some(Rect::new(at.x, at.y, all, size.y))
    }

    /// How wide its first part is.
    pub(in crate::shell) fn first_wide(&self) -> f32 {
        let first = self.doc.as_ref().map(|(view, _)| super::sheet::wide(view));
        first.map_or(0., |wide| wide.min(self.room))
    }

    /// Whether it is made of blocks.
    pub(in crate::shell) fn is_made(&self) -> bool {
        self.of_blocks.is_some()
    }

    /// From how far off all can be read that reaches no farther than `wide`.
    /// What is drawn larger can be read from further off.
    pub(in crate::shell) fn reads_from(&self, wide: f32) -> f32 {
        let parts = self.of_blocks.iter().flat_map(|kept| &kept.parts);
        let parts = parts.filter(|(end, _)| end.x <= wide + 1.);
        match parts.map(|(_, by)| *by).reduce(f32::min) {
            Some(by) => self.reads_beside() / by,
            None => super::run::READS,
        }
    }

    /// How much of its height is only for asking on. What they said stands
    /// there, so it is part of it then.
    pub(in crate::shell) fn asks_on(&self) -> f32 {
        match self.is_made() && !self.has_reply() {
            true => super::stands::blocks::ASKS_ON,
            false => 0.,
        }
    }

    /// What of its `high` is enough to see where all of it has no room: what
    /// was found without the line to ask on in, or the first part of that.
    pub(in crate::shell) fn enough(&self, high: f32) -> [f32; 3] {
        let parts = self.of_blocks.iter().flat_map(|kept| kept.main());
        let main: f32 = parts.map(|(end, _)| end.y).sum();
        let all = self.of_blocks.iter().flat_map(|kept| &kept.parts);
        let below = all.map(|(end, _)| end.y).filter(|end| *end > main + 1.);
        let next = below.fold(f32::MAX, f32::min);
        match self.has_reply() {
            true => [0.; 3],
            false => [
                high - self.asks_on(),
                if next < f32::MAX { next } else { 0. },
                main,
            ],
        }
    }

    /// How far what was asked for reaches, before all else there is to it.
    pub(in crate::shell) fn main_wide(&self) -> f32 {
        let main = self.of_blocks.iter().flat_map(|kept| kept.main());
        main.map(|(end, _)| end.x).sum()
    }

    /// The same of what stands before it, at its own size.
    pub(in crate::shell) fn reads_beside(&self) -> f32 {
        /// Smaller letters than these are no longer read but guessed.
        const LETTERS: f32 = 10.;
        match self.is_made() {
            true => LETTERS / f32::from(text::small().size),
            false => super::run::READS,
        }
    }

    /// How much of it is seen where the view is `room` wide and `before` of
    /// that is taken: as much as can be read, and no column cut through. The
    /// first part always is, and the rest is to the right of it.
    pub(in crate::shell) fn whole_in(&self, room: f32, before: f32) -> f32 {
        let first = self.first_wide();
        let ends = self.ends.borrow();
        let reads = |end: &f32| room / (end + before) >= self.reads_from(*end);
        let Some(kept) = self
            .of_blocks
            .as_ref()
            .filter(|kept| !kept.parts.is_empty())
        else {
            let seen = ends.iter().copied().filter(reads);
            return seen.fold(first, f32::max);
        };
        // Where something goes on over every end, the widest that has room is
        // seen whole at least.
        let all = kept.parts.iter().map(|(end, _)| end.x).filter(reads);
        let least = first.max(self.main_wide());
        let clean = all
            .clone()
            .filter(|end| *end >= least && ends.contains(end));
        let seen = clean.reduce(f32::max).or_else(|| all.reduce(f32::max));
        seen.unwrap_or(first).max(least)
    }

    /// Whether something stands beside its first part.
    pub(in crate::shell) fn is_spread(&self) -> bool {
        let first = self.first_wide();
        self.extent.get().is_some_and(|all| all.x > first + 1.)
    }

    /// Remembers where rows and bars were, so they travel to where they go,
    /// and which values are new.
    fn note_moves(&mut self, old: &AnswerView, new: &AnswerView, now: Instant) {
        use zephium_host::cards::runs::Stands;
        let pick = |view: &AnswerView| match &view.stands.as_ref()?.stands {
            Stands::Choice { pick, table, .. } => Some((*table, (*pick)?)),
            _ => None,
        };
        if let (Some((table, was)), Some((_, now_at))) = (pick(old), pick(new))
            && was != now_at
        {
            self.left.insert(table, (was, now));
        }
        for b in &new.blocks {
            let Some(before) = old.blocks.iter().find(|o| o.id == b.id) else {
                continue;
            };
            let mut marks = Vec::new();
            match (&before.part, &b.part) {
                (Part::Comparison { options: a, .. }, Part::Comparison { options, .. }) => {
                    let was = row_tops(&ranked(a)).0;
                    for (i, y) in row_tops(&ranked(options)).0 {
                        if let Some(&(_, from)) = was.iter().find(|(j, _)| *j == i)
                            && (from - y).abs() > 0.5
                        {
                            let from = self.row_now(b.id, i, from);
                            self.moving.insert((b.id, i), (from, now));
                        }
                    }
                }
                (Part::Chart { points: a, .. }, Part::Chart { points, .. }) => {
                    let was: Vec<f32> = a.iter().map(|p| p.2 as f32).collect();
                    if a.iter().map(|p| p.2).ne(points.iter().map(|p| p.2)) {
                        let was = self.bars_now(b.id, &was);
                        self.bars.insert(b.id, (was, now));
                    }
                    let both = a.iter().zip(points).enumerate();
                    marks.extend(both.filter(|(_, (a, b))| a.2 != b.2).map(|(i, _)| i));
                }
                (
                    Part::Table {
                        rows: a, pick: was, ..
                    },
                    Part::Table { rows, pick, .. },
                ) => {
                    for (r, (a, b)) in a.iter().zip(rows).enumerate() {
                        let both = a.iter().zip(b).enumerate();
                        marks.extend(
                            both.filter(|(_, (a, b))| a.words() != b.words())
                                .map(|(c, _)| r << 6 | c),
                        );
                    }
                    if let (Some(was), true) = (was, was != pick) {
                        self.left.insert(b.id, (*was, now));
                    }
                }
                (Part::Figures { items: a }, Part::Figures { items }) => {
                    let both = a.iter().zip(items).enumerate();
                    marks.extend(both.filter(|(_, (a, b))| a.1 != b.1).map(|(i, _)| i));
                }
                (
                    Part::Text {
                        title: at, text: a, ..
                    },
                    Part::Text { title, text, .. },
                ) if at != title || a != text => marks.push(0),
                _ => {}
            }
            for mark in marks {
                self.fresh.insert((b.id, mark), now);
            }
        }
    }

    pub(super) fn row_now(&self, block: u16, i: usize, settled: f32) -> f32 {
        settled
            + self
                .moving
                .get(&(block, i))
                .map_or(0., |(from, at)| (from - settled) * (1. - eased(*at)))
    }

    /// How long each bar is now, on its way to `settled`.
    pub(super) fn bars_now(&self, block: u16, settled: &[f32]) -> Vec<f32> {
        let Some((from, at)) = self.bars.get(&block) else {
            return settled.to_vec();
        };
        let part = eased(*at);
        let from = from.iter().copied().chain(std::iter::repeat(0.));
        let both = settled.iter().zip(from);
        both.map(|(to, from)| from + (to - from) * part).collect()
    }

    /// The column a pick comes from, and how far it has come.
    pub(super) fn pick_from(&self, block: u16) -> Option<(usize, f32)> {
        let (from, at) = self.left.get(&block)?;
        let part = eased(*at);
        (part < 1.).then_some((*from, part))
    }

    /// How new a value is, from 1 to 0.
    pub(super) fn fresh(&self, block: u16, place: usize) -> f32 {
        self.fresh.get(&(block, place)).map_or(0., |at| {
            1. - (at.elapsed().as_secs_f32() / motion::fresh().as_secs_f32()).min(1.)
        })
    }

    /// Whether anything still moves.
    pub(in crate::shell) fn busy(&self) -> bool {
        let open = motion::open();
        self.moving.values().any(|m| m.1.elapsed() < open)
            || self.bars.values().any(|m| m.1.elapsed() < open)
            || self.left.values().any(|m| m.1.elapsed() < open)
            || self.arrived.values().any(|at| at.elapsed() < open)
            || self.came.values().any(|at| at.elapsed() < open)
            || self.renewed.moves()
            || self.tables.moves()
            || self.spots.borrow().moving()
            || self.fresh.values().any(|at| at.elapsed() < motion::fresh())
            || self.landed.values().any(|at| at.elapsed() < motion::pen())
            || self.reads.moving()
            || self
                .wide
                .is_some_and(|(from, to, at)| from != to && at.elapsed() < open)
            || self.looks.arriving()
    }

    pub fn set_control(&mut self, block: u16, value: i64, cx: &mut Context<Self>) {
        let Some((view, at)) = self.doc.clone() else {
            return;
        };
        if self.written.is_empty() {
            self.written = view.controls();
        }
        let mut next = (*view).clone();
        let mut changed = false;
        for b in &mut next.blocks {
            if b.id == block
                && let Part::Control { value: v, .. } = &mut b.part
                && *v != value
            {
                *v = value;
                changed = true;
            }
        }
        if !changed {
            return;
        }
        let card = view.card;
        self.set_answer(Some((next, at)), cx);
        cx.emit(AnswerIntent::Set { card, block, value });
    }

    /// Opens the page a source is, on the canvas or as it was read.
    pub(super) fn open_source(&mut self, n: Cite, cx: &mut Context<Self>) {
        let Some((doc, _)) = &self.doc else {
            return;
        };
        let (answer, Some(source)) = (doc.card, doc.source(n)) else {
            return;
        };
        match (source.card, source.live, &source.url) {
            (Some(card), false, Some(url)) => {
                let i = AnswerIntent::OpenRead(card, url.to_string());
                cx.emit(i)
            }
            (Some(card), true, _) => cx.emit(AnswerIntent::OpenSource(card)),
            (None, _, Some(url)) => cx.emit(AnswerIntent::OpenLink(answer, url.to_string())),
            _ => {}
        }
    }

    pub(super) fn point_at(&mut self, cite: Option<Cite>, cx: &mut Context<Self>) {
        if self.hover != cite {
            self.hover = cite;
            cx.notify();
        }
    }

    /// What pointing at something in the answer does.
    pub(super) fn trace(&self, cx: &mut Context<Self>) -> Trace {
        let (over, open) = (cx.weak_entity(), cx.weak_entity());
        let marking = cx.weak_entity();
        Trace {
            marks: self.marks.clone(),
            marking: std::rc::Rc::new(move |cx| {
                let _ = marking.update(cx, |_, cx| cx.notify());
            }),
            lit: self.hover,
            over: std::rc::Rc::new(move |to, _, cx| {
                let _ = over.update(cx, |this, cx| this.point_at(to, cx));
            }),
            open: std::rc::Rc::new(move |n, _, cx| {
                let _ = open.update(cx, |this, cx| this.open_source(n, cx));
            }),
        }
    }

    /// The words that are marked, here or in an answer before this one.
    pub(in crate::shell) fn marked(&self, cx: &gpui::App) -> Option<String> {
        let mut earlier = self.history.iter();
        (self.marks.words()).or_else(|| earlier.find_map(|turn| turn.read(cx).marks.words()))
    }

    /// Whether a drag over it moves the view.
    pub(super) fn by_hand(&self, cx: &gpui::App) -> bool {
        let canvas = self.canvas.as_ref().and_then(|c| c.upgrade());
        canvas.is_some_and(|c| c.read(cx).moves_by_hand())
    }

    /// `el` with the presses in it, which would start to choose cards on the
    /// canvas under it.
    pub(super) fn holds<E: gpui::InteractiveElement>(&self, el: E, cx: &mut Context<Self>) -> E {
        el.on_mouse_down(
            gpui::MouseButton::Left,
            cx.listener(|this, _, window, cx| {
                let Some(canvas) = this.canvas.as_ref().and_then(|c| c.upgrade()) else {
                    return;
                };
                if !canvas.read(cx).moves_by_hand() {
                    gpui::Focusable::focus_handle(canvas.read(cx), cx).focus(window, cx);
                    window.prevent_default();
                    cx.stop_propagation();
                }
            }),
        )
    }

    pub(super) fn tuned(
        &self,
        icon: &Option<Arc<RenderImage>>,
        look: &Look,
    ) -> Option<Arc<RenderImage>> {
        let icon = icon.clone()?;
        Some(self.icons.tune(icon, look.is_dark()))
    }
}

/// How far a movement that began at `at` has come.
pub(super) fn eased(at: Instant) -> f32 {
    let t = (at.elapsed().as_secs_f32() / motion::open().as_secs_f32()).clamp(0., 1.);
    1. - (1. - t).powi(3)
}

impl First {
    fn of(view: &AnswerView) -> Self {
        let picks = view.blocks.iter().filter_map(|b| match &b.part {
            Part::Table { pick, .. } => Some((b.id, *pick)),
            _ => None,
        });
        Self {
            name: view.name(),
            picks: picks.collect(),
        }
    }
}

impl Cell {
    pub(super) fn words(&self) -> &SharedString {
        match self {
            Self::Text(s) | Self::Observed(s, _) | Self::Label(s) => s,
        }
    }
}

/// Where each comparison row sits, in rank order: options within the limits,
/// then a line, then those outside them; where that line is, and how high it
/// all is.
pub(super) fn row_tops(order: &[(usize, bool)]) -> (Vec<(usize, f32)>, Option<f32>, f32) {
    use zephium_ui::parts::answer::Options;
    let mut y = 0.;
    let mut cut = None;
    let mut out = Vec::new();
    for &(i, fits) in order {
        if !fits && cut.is_none() && y > 0. {
            cut = Some(y);
            y += Options::CUT;
        }
        out.push((i, y));
        y += Options::ROW;
    }
    (out, cut, y)
}

impl Render for AnswerLayer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(test)]
        crate::shell::bench::ANSWER.with(|n| n.set(n.get() + 1));
        let root = div()
            .quantize_glyphs()
            .absolute()
            .top_0()
            .left_0()
            .size_full();
        let (camera, view): (Camera, Rect) = *self.frame.read(cx);
        if view.size.x < 1. {
            return root;
        }
        let sight = Sight {
            camera,
            view,
            scale: Scale(camera.zoom()),
            look: cx.look(),
        };
        let mut lines = Vec::new();
        let mut kids: Vec<AnyElement> = Vec::new();
        let folds = self.fold.step(Instant::now());
        self.looks.frame();
        self.draw_answer(&sight, &mut lines, &mut kids, window, cx);
        self.looks.trim(cx);
        let turns = self.far.step(Instant::now());
        if !self.seen && matches!(self.now, Some((_, Now::Done(_)))) && self.reads(&sight) {
            self.seen = true;
            cx.emit(AnswerIntent::Seen);
        }
        if folds || turns || self.moves(cx) {
            window.request_animation_frame();
        }
        // The bright ones lie over the rest.
        lines.sort_by_key(|(lit, _)| *lit);
        let lines = lines.into_iter().map(|(_, line)| line).collect();
        root.child(cables(lines, sight.scale)).children(kids)
    }
}

#[cfg(test)]
pub(super) fn test_answer(card: u128) -> AnswerView {
    AnswerView {
        card: CardId::from(card),
        asked: "What is the next stop?".into(),
        blocks: vec![],
        sources: vec![],
        said: None,
        next: None,
        stands: None,
        made: None,
        road: None,
    }
}

#[cfg(test)]
pub(super) fn open_answer(
    zoom: f32,
) -> anyhow::Result<(
    gpui::HeadlessAppContext,
    gpui::AnyWindowHandle,
    Entity<AnswerLayer>,
)> {
    use gpui::HeadlessAppContext;

    let mut app = HeadlessAppContext::with_asset_source(
        gpui_platform::current_text_system(),
        Arc::new(zephium_ui::Assets),
    );
    app.update(|cx| {
        gpui_component::init(cx);
        zephium_ui::theme::install(zephium_ui::Appearance::Light, cx);
    });
    let frame = app.new(|_| {
        (
            Camera::new(Point::default(), zoom),
            Rect::new(0., 0., 1280., 820.),
        )
    });
    let layer = app.new(|cx| {
        let mut layer = AnswerLayer::with_frame(frame);
        layer.set_answer(Some((test_answer(1), Point::default())), cx);
        layer
    });
    let size = gpui::size(1280., 820.).map(gpui::Pixels::from);
    let window = app.open_window(size, |w, cx| {
        cx.new(|cx| gpui_component::Root::new(layer.clone(), w, cx))
    })?;
    app.update_window(window.into(), |_, w, cx| {
        w.activate_window();
        w.draw(cx).clear(cx);
        assert!(layer.read(cx).further.is_none());
    })?;
    Ok((app, window.into(), layer))
}

#[test]
fn ask_further_opens_from_the_tab_order() -> anyhow::Result<()> {
    use gpui::{Focusable as _, KeyUpEvent, Keystroke, PlatformInput};

    let (mut app, window, layer) = open_answer(0.8)?;
    for key in ["enter", "space"] {
        let keystroke = Keystroke::parse(key)?;
        let resting = app.update_window(window, |_, w, cx| {
            w.blur(cx);
            w.draw(cx).clear(cx);
            let resting = layer.read(cx).extent.get().unwrap();
            w.focus_next(cx);
            w.draw(cx).clear(cx);
            w.dispatch_keystroke(keystroke.clone(), cx);
            w.dispatch_event(PlatformInput::KeyUp(KeyUpEvent { keystroke }), cx);
            resting
        })?;
        app.update_window(window, |_, w, cx| {
            w.draw(cx).clear(cx);
            assert_eq!(layer.read(cx).extent.get().unwrap(), resting);
            let input = layer
                .read(cx)
                .further
                .as_ref()
                .expect("editor opened")
                .0
                .clone();
            assert!(input.focus_handle(cx).is_focused(w));
            assert!(input.read(cx).value().is_empty());
            if key == "enter" {
                input.update(cx, |state, cx| state.set_value("   ", w, cx));
            }
        })?;
    }
    Ok(())
}

#[test]
fn ask_further_keeps_a_draft_only_for_its_answer_and_sends_once() -> anyhow::Result<()> {
    use gpui::{Focusable as _, MouseDownEvent, MouseUpEvent, PlatformInput};
    use zephium_ui::parts::answer::PAD;
    use zephium_ui::tokens::{size, space};

    let (mut app, window, layer) = open_answer(1.)?;
    let sent = app.new(|cx| {
        cx.subscribe(&layer, |sent: &mut Vec<_>, _, intent, _| {
            if let AnswerIntent::Further { card, words, .. } = intent {
                sent.push((*card, words.clone()));
            }
        })
        .detach();
        Vec::new()
    });
    let down = |position| {
        PlatformInput::MouseDown(MouseDownEvent {
            position,
            click_count: 1,
            ..Default::default()
        })
    };
    let up = |position| {
        PlatformInput::MouseUp(MouseUpEvent {
            position,
            click_count: 1,
            ..Default::default()
        })
    };
    let (input, send) = app.update_window(window, |_, w, cx| {
        let answer = layer.read(cx);
        let (camera, view) = *answer.frame.read(cx);
        let paper = camera.project(answer.bounds().unwrap(), view);
        let scale = Scale(camera.zoom());
        let half = scale.of(size::control_s() + space::s2()) / 2.;
        let y = px(paper.end().y) - scale.of(space::s12()) - half;
        let send = gpui::point(px(paper.end().x) - scale.at(PAD) - half, y);
        let field = gpui::point(px(paper.center().x), y);
        w.dispatch_event(down(field), cx);
        let input = layer.read(cx).further.as_ref().unwrap().0.clone();
        assert!(input.focus_handle(cx).is_focused(w));
        w.dispatch_event(up(field), cx);
        input.update(cx, |state, cx| state.set_value("   ", w, cx));
        (input, send)
    })?;
    app.update_window(window, |_, w, cx| {
        w.draw(cx).clear(cx);
        w.dispatch_event(down(send), cx);
        w.dispatch_event(up(send), cx);
    })?;
    let draft = "  Which platform?  ";
    app.update_window(window, |_, w, cx| {
        assert!(sent.read(cx).is_empty());
        input.update(cx, |state, cx| state.set_value(draft, w, cx));
        w.blur(cx);
        layer.update(cx, |answer, cx| {
            answer.set_answer(Some((test_answer(1), Point::default())), cx);
        });
    })?;
    app.update_window(window, |_, w, cx| {
        w.draw(cx).clear(cx);
        assert!(!input.focus_handle(cx).is_focused(w));
        assert_eq!(input.read(cx).value(), draft);
        w.dispatch_event(down(send), cx);
        w.dispatch_event(up(send), cx);
    })?;
    app.update_window(window, |_, w, cx| {
        assert_eq!(
            sent.read(cx).as_slice(),
            &[(CardId::from(1u128), draft.trim().to_owned())]
        );
        assert!(input.read(cx).value().is_empty());
        input.update(cx, |state, cx| state.set_value(draft, w, cx));
        layer.update(cx, |answer, cx| {
            answer.set_answer(Some((test_answer(2), Point::default())), cx);
        });
        w.draw(cx).clear(cx);
        assert!(layer.read(cx).further.is_none());
    })?;
    Ok(())
}
