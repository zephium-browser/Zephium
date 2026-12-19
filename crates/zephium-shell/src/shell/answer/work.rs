//! The way to an answer: where the run stands, and each thing it looked for
//! with the pages that led to. A page has its place from the moment it is
//! opened and keeps it.

use zephium_ui::parts::answer::{words, Act, PageFace, PageTile, State, WorkLine};
use zephium_ui::parts::found::Still;
use zephium_ui::parts::{Handler, RunState};
use zephium_ui::tokens::{radius, space, text};

use super::layer::{eased, AnswerLayer, Sight};
use super::parts::still;
use super::*;

/// A small page is about this wide, and this far from the next.
const TILE: f32 = 176.;
const BETWEEN: f32 = 16.;

/// What was looked for, if anything was, and the pages opened for it.
type Group = (Option<(CardId, WorkLine)>, Vec<Read>);

/// A page that was opened for a line of work.
struct Read {
    url: String,
    title: SharedString,
    site: SharedString,
    icon: Option<Arc<RenderImage>>,
    picture: Option<Arc<RenderImage>>,
    face: PageFace,
    open: AnswerIntent,
}

impl AnswerLayer {
    /// Whether the run goes on. One that stopped reads nothing any more,
    /// whatever was last heard of its pages.
    fn goes(&self) -> bool {
        use Now::*;
        matches!(self.now, Some((_, Starting | Working(_) | Stopping)))
    }

    /// The answer with the pages that stand open for it.
    pub(super) fn whole(&self) -> Option<Rect> {
        let cards = self.question.iter().flat_map(|q| &q.pages);
        let cards = cards.filter_map(|p| self.cards.get(&p.0).copied());
        cards.chain(self.paper()).reduce(crate::model::union)
    }

    /// Opens the way to the answer, or folds it into its line.
    pub(super) fn unfold(&mut self, open: bool, cx: &mut Context<Self>) {
        self.unfolded = open;
        self.fold.turn(open, cx.look().reduce_motion);
        cx.notify();
    }

    fn run_act(&self, i: RunIntent, cx: &mut Context<Self>) -> Handler {
        let layer = cx.weak_entity();
        std::rc::Rc::new(move |_, cx| {
            let i = i.clone();
            let _ = layer.update(cx, |_, cx| cx.emit(AnswerIntent::Run(i)));
        })
    }

    /// Where the run stands, in one line.
    pub(super) fn state(&self, q: &QuestionCard, sight: &Sight, cx: &mut Context<Self>) -> State {
        let mut acts = Vec::new();
        let mut act = |this: &Self, name: SharedString, i: RunIntent, cx: &mut Context<Self>| {
            let first = acts.is_empty();
            let act = Act::new(name, this.run_act(i, cx));
            let act = if first { act.main() } else { act };
            let id = ("asked-act", acts.len());
            acts.push(act.draw(id, &sight.look, sight.scale).into_any_element());
        };
        let (id, now) = match &self.now {
            Some((id, now)) => (*id, Some(now)),
            None => (0, None),
        };
        let (state, says): (RunState, SharedString) = match now {
            None | Some(Now::Done(_)) if q.done => (RunState::Done, "Answered".into()),
            None => (
                RunState::Stopped,
                "Stopped before the answer was ready".into(),
            ),
            Some(Now::Done(words)) => (RunState::Done, words.clone()),
            Some(Now::Starting) => (RunState::Working(self.turning), "Making a plan".into()),
            Some(Now::Working(words)) => (RunState::Working(self.turning), words.clone()),
            Some(Now::Stopping) => (RunState::Working(self.turning), "Stopping".into()),
            Some(Now::NeedsPage(card)) => {
                act(self, "Open the page".into(), RunIntent::Open(*card), cx);
                (RunState::Waiting, "It needs you on a page".into())
            }
            Some(Now::Stopped(_)) => {
                act(self, "Continue".into(), RunIntent::Continue(id), cx);
                (RunState::Stopped, "You stopped it".into())
            }
            Some(Now::Failed { what, remedies }) => {
                for remedy in remedies {
                    let (name, i) = match remedy {
                        Remedy::TryAgain => ("Try again".into(), RunIntent::TryAgain(id)),
                        Remedy::Continue => ("Continue".into(), RunIntent::Continue(id)),
                        Remedy::Open(card, name) => (name.clone(), RunIntent::Open(*card)),
                        Remedy::SetUp => ("Choose a model".into(), RunIntent::SetUp),
                    };
                    act(self, name, i, cx);
                }
                (RunState::Failed, what.clone())
            }
            Some(Now::NotSetUp) => {
                act(self, "Choose a model".into(), RunIntent::SetUp, cx);
                (
                    RunState::Waiting,
                    "Choose what answers your questions first".into(),
                )
            }
        };
        let live = matches!(state, RunState::Working(_));
        State {
            state,
            now: says,
            kept: if live || q.done {
                "".into()
            } else {
                q.kept.clone()
            },
            acts,
            scale: sight.scale,
        }
    }

    /// Each thing that was looked for with the pages opened for it, then
    /// the pages that came without a search.
    pub(super) fn work(
        &mut self,
        q: &QuestionCard,
        doc: Option<&AnswerView>,
        width: f32,
        sight: &Sight,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let goes = self.goes();
        let mut shown: HashSet<&str> = HashSet::new();
        let mut groups: Vec<Group> = Vec::new();
        for f in &q.searches {
            let mut hits: Vec<&Hit> = f
                .hits
                .iter()
                .filter(|h| h.fate != Fate::Found)
                // Once all is done, a page that gave nothing is no part of it.
                .filter(|h| goes || h.fate != Fate::Failed)
                .filter(|h| shown.insert(&h.url))
                .collect();
            // In the order they were first opened, whatever comes later.
            hits.sort_by_key(|h| self.landed.get(&h.url).copied());
            let read = hits
                .into_iter()
                .map(|h| Read {
                    url: h.url.clone(),
                    title: h.title.clone(),
                    site: h.site.clone(),
                    icon: h.icon.clone(),
                    picture: h.picture.clone(),
                    face: match h.fate {
                        Fate::Reading if goes => PageFace::Reading,
                        Fate::Failed => PageFace::Closed,
                        _ => PageFace::Plain,
                    },
                    open: AnswerIntent::Result(f.card, h.key.clone()),
                })
                .collect();
            let end = match (f.read, f.found) {
                (0, 0) if f.working && goes => String::new(),
                (0, 0) => "Nothing found".into(),
                (0, n) => format!("{n} found"),
                (read, n) => format!("{read} of {n} read"),
            };
            let line = WorkLine {
                name: super::parts::capital(&f.query).into(),
                end: end.into(),
                scale: sight.scale,
            };
            groups.push((Some((f.card, line)), read));
        }
        let more = doc.iter().flat_map(|d| &d.sources).filter_map(|source| {
            let url = source.url.as_ref()?;
            let card = source.card?;
            shown.insert(url.as_ref()).then(|| Read {
                url: url.to_string(),
                title: source.title.clone(),
                site: source.site.clone(),
                icon: source.icon.clone(),
                picture: source.picture.clone(),
                face: PageFace::Plain,
                open: match source.live {
                    true => AnswerIntent::OpenSource(card),
                    false => AnswerIntent::OpenRead(card, url.to_string()),
                },
            })
        });
        let more: Vec<Read> = more.collect();
        if !more.is_empty() {
            groups.push((None, more));
        }
        let found = doc.map(|d| (self.plan_of(d), d));
        let says = |url: &str| {
            let (plan, doc) = found.as_ref()?;
            let at = doc
                .sources
                .iter()
                .position(|s| s.url.as_deref() == Some(url))?;
            plan.found.get(&(at as Cite + 1)).cloned()
        };
        let s = sight.scale;
        let mut out = Vec::new();
        for (n, (line, pages)) in groups.into_iter().enumerate() {
            let found: Vec<_> = pages
                .iter()
                .map(|p| says(&p.url).unwrap_or_default())
                .collect();
            let tiles = self.tiles(n, pages, found, width, sight, cx);
            let line = match line {
                Some((card, line)) => self.looked_for(n, card, line, sight, cx),
                None => {
                    let ink = sight.look.ink.secondary;
                    words("Pages it opened itself", text::body(), 1, ink, s).into_any_element()
                }
            };
            out.push(
                div()
                    .flex()
                    .flex_col()
                    .gap(s.of(space::s12()))
                    .child(line)
                    .children(tiles)
                    .into_any_element(),
            );
        }
        out
    }

    /// The words of a search. They lead to everything it found.
    fn looked_for(
        &self,
        n: usize,
        card: CardId,
        line: WorkLine,
        sight: &Sight,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ring = sight.look.focus;
        div()
            .id(("looked-for", n))
            .role(gpui::Role::Button)
            .aria_label(format!("Show everything found for {}", line.name))
            .tab_index(0)
            .cursor_pointer()
            .rounded(sight.scale.of(radius::mark()))
            .focus_visible(move |el| el.border_1().border_color(ring))
            .child(line)
            .on_click(cx.listener(move |_, _, _, cx| {
                cx.stop_propagation();
                cx.emit(AnswerIntent::Search(card))
            }))
            .on_key_down(cx.listener(move |_, e: &gpui::KeyDownEvent, _, cx| {
                if matches!(e.keystroke.key.as_str(), "enter" | "space") {
                    cx.stop_propagation();
                    cx.emit(AnswerIntent::Search(card));
                }
            }))
            .into_any_element()
    }

    fn tiles(
        &mut self,
        group: usize,
        pages: Vec<Read>,
        found: Vec<SharedString>,
        width: f32,
        sight: &Sight,
        cx: &mut Context<Self>,
    ) -> Vec<Div> {
        let (s, look) = (sight.scale, sight.look);
        let across = ((width + BETWEEN) / (TILE + BETWEEN)).floor().max(1.) as usize;
        let wide = (width - BETWEEN * (across as f32 - 1.)) / across as f32;
        let mut tiles = Vec::with_capacity(pages.len());
        for (i, (page, found)) in pages.into_iter().zip(found).enumerate() {
            let came = self.landed.get(&page.url).map_or(1., |at| eased(*at));
            // Only a page that was read is worth looking at.
            let picture = match page.face {
                PageFace::Plain => match self.look_of(&page.url, cx) {
                    Still::None => page.picture.map_or(Still::None, still),
                    look => look,
                },
                _ => Still::None,
            };
            let name: SharedString = format!("{}, {}", page.title, page.site).into();
            let tile = PageTile {
                icon: self.tuned(&page.icon, &look),
                title: page.title,
                site: page.site,
                picture,
                found,
                face: page.face,
                lit: self
                    .hover
                    .and_then(|n| self.doc.as_ref()?.0.source(n)?.url.clone())
                    .is_some_and(|url| url.as_ref() == page.url),
                scale: s,
            };
            let (open, key) = (page.open.clone(), page.open);
            let ring = look.focus;
            tiles.push(
                div()
                    .id(("opened", group << 8 | i))
                    .role(gpui::Role::Link)
                    .aria_label(name)
                    .tab_index(0)
                    .cursor_pointer()
                    .w(s.at(wide))
                    .flex_none()
                    .opacity(came)
                    .rounded(s.of(radius::row()))
                    .focus_visible(move |el| el.border_1().border_color(ring))
                    .child(tile)
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.stop_propagation();
                        cx.emit(open.clone())
                    }))
                    .on_key_down(cx.listener(move |_, e: &gpui::KeyDownEvent, _, cx| {
                        if e.keystroke.key == "enter" {
                            cx.stop_propagation();
                            cx.emit(key.clone());
                        }
                    }))
                    .into_any_element(),
            );
        }
        // Rows of their own: a row that wraps does so elsewhere when zoomed.
        let mut rows = Vec::new();
        let mut tiles = tiles.into_iter().peekable();
        while tiles.peek().is_some() {
            let row: Vec<_> = tiles.by_ref().take(across).collect();
            rows.push(div().flex().items_start().gap(s.at(BETWEEN)).children(row));
        }
        rows
    }

    /// Notes when each page was first opened, so it comes in once and stays.
    pub(super) fn note_landed(&mut self, q: &QuestionCard, still: bool) {
        let now = Instant::now();
        let at = if still {
            now - zephium_ui::tokens::motion::open()
        } else {
            now
        };
        let hits = q.searches.iter().flat_map(|f| &f.hits);
        for (i, hit) in hits.filter(|h| h.fate != Fate::Found).enumerate() {
            // Opened together, they keep the order they were found in.
            self.landed
                .entry(hit.url.clone())
                .or_insert(at + Duration::from_nanos(i as u64));
        }
    }
}
