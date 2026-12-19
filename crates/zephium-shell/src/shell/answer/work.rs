//! The run on the canvas: what was asked with the plan for it, and each line
//! of work with the pages it reads.

use gpui::prelude::FluentBuilder as _;
use zephium_canvas::model::search::PAST;
use zephium_ui::parts::answer::{words, Act, Asked, PageFace, PageTile, WorkLine};
use zephium_ui::parts::found::{Cable, Past, Still};
use zephium_ui::parts::{Handler, RunState};
use zephium_ui::tokens::{radius, space, text};

use super::after::first_line;
use super::layer::{AnswerLayer, Sight};
use super::parts::still;
use super::sheet::LEVEL;
use super::*;

/// How wide what was asked is.
const ASKED: f32 = 360.;
/// Pages shown for a line of work.
const TILES: usize = 3;
const BETWEEN: f32 = 14.;
const TILE: f32 = (FINDINGS_W - BETWEEN * (TILES as f32 - 1.)) / TILES as f32;

impl QuestionCard {
    /// Everything that was done for it, as far as it is known.
    fn extent(&self) -> Rect {
        let asked = Rect::new(self.at.x, self.at.y, ASKED, 320.);
        self.searches
            .iter()
            .map(|f| Rect::new(f.at.x, f.at.y, FINDINGS_W, f.high()))
            .fold(asked, crate::model::union)
    }
}

impl AnswerLayer {
    /// Whether the work is drawn: while it goes on, when it did not end in
    /// an answer, or when the person wants to see it again.
    fn works(&self) -> bool {
        let Some(q) = &self.question else {
            return false;
        };
        !q.done || self.doc.is_none() || self.unfolded
    }

    /// Whether the run goes on. One that stopped reads nothing any more,
    /// whatever was last heard of its pages.
    fn goes(&self) -> bool {
        use Now::*;
        matches!(self.now, Some((_, Starting | Working(_) | Stopping)))
    }

    /// The answer with everything that was done for it.
    pub(super) fn whole(&self) -> Option<Rect> {
        let work = self.question.as_ref().map(QuestionCard::extent);
        let cards = self.question.iter().flat_map(|q| &q.pages);
        let cards = cards.filter_map(|p| self.cards.get(&p.0).copied());
        work.into_iter()
            .chain(cards)
            .chain(self.bounds())
            .reduce(crate::model::union)
    }

    pub(super) fn draw_work(
        &mut self,
        sight: &Sight,
        lines: &mut Vec<(bool, Cable)>,
        kids: &mut Vec<AnyElement>,
        cx: &mut Context<Self>,
    ) {
        let expanded = self.works();
        let Some(q) = self.question.take() else {
            return;
        };
        let level = q.at.y + LEVEL - 6.;
        let goes = self.goes();
        for f in &q.searches {
            if !expanded && f.found == 0 {
                continue;
            }
            if expanded {
                let y = f.at.y + if f.found > 0 { PAST.y / 2. } else { 10. };
                let trunk = f.at.x - 60.;
                let mut points = vec![(q.at.x + ASKED, level)];
                if (y - level).abs() > 1. {
                    points.extend([(trunk, level), (trunk, y)]);
                }
                points.push((f.at.x - 11., y));
                lines.push(sight.cable(&points, goes && f.working));
            }
            self.lead_on(&q, f, expanded, sight, lines);
        }
        let place = Rect::new(q.at.x, q.at.y, ASKED, 340.);
        if expanded && sight.sees(place) {
            let asked = self.asked(&q, sight, cx);
            let asked = sight.place(div(), place).child(asked);
            kids.push(asked.into_any_element());
        }
        // A page two searches found stands with the first.
        let mut shown = std::collections::HashSet::new();
        for f in &q.searches {
            let place = Rect::new(f.at.x, f.at.y, FINDINGS_W, f.high());
            if !expanded {
                let folded = Rect {
                    origin: f.at,
                    size: PAST,
                };
                if f.found > 0 && sight.sees(folded) {
                    kids.push(
                        sight
                            .place(div(), folded)
                            .child(self.folded(f, sight, cx))
                            .into_any_element(),
                    );
                }
                continue;
            }
            let hits = f.hits.iter().filter(|h| !shown.contains(&h.url));
            let hits: Vec<&Hit> = hits.take(TILES).collect();
            shown.extend(hits.iter().map(|h| h.url.clone()));
            if sight.sees(place) {
                let line = self.line(f, hits, sight, cx);
                kids.push(sight.place(div(), place).child(line).into_any_element());
            }
        }
        self.question = Some(q);
    }

    /// From a line of work to the pages of it that are open on the canvas.
    fn lead_on(
        &self,
        q: &QuestionCard,
        f: &Findings,
        expanded: bool,
        sight: &Sight,
        lines: &mut Vec<(bool, Cable)>,
    ) {
        let width = if expanded { FINDINGS_W } else { PAST.x };
        let from = (f.at.x + width + 8., f.at.y + PAST.y / 2.);
        for (card, url) in &q.pages {
            let hit = f.hits.iter().find(|h| Some(&h.url) == url.as_ref());
            let (Some(hit), Some(page)) = (hit, self.cards.get(card)) else {
                continue;
            };
            if page.origin.x < from.0 + 24. {
                continue;
            }
            let y = page.center().y;
            let trunk = (from.0 + page.origin.x) / 2.;
            let points = [from, (trunk, from.1), (trunk, y), (page.origin.x - 8., y)];
            lines.push(sight.cable(&points, self.goes() && hit.fate == Fate::Reading));
        }
    }

    fn run_act(&self, i: RunIntent, cx: &mut Context<Self>) -> Handler {
        let layer = cx.weak_entity();
        std::rc::Rc::new(move |_, cx| {
            let i = i.clone();
            let _ = layer.update(cx, |_, cx| cx.emit(AnswerIntent::Run(i)));
        })
    }

    fn asked(&self, q: &QuestionCard, sight: &Sight, cx: &mut Context<Self>) -> Asked {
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
                let says = "It needs you on a page: sign in or answer what it asks there.";
                (RunState::Waiting, says.into())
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
        Asked {
            question: first_line(&q.words),
            state,
            now: says,
            kept: if live || q.done {
                "".into()
            } else {
                q.kept.clone()
            },
            plan: q.plan.clone(),
            acts,
            scale: sight.scale,
        }
    }

    fn folded(&self, f: &Findings, sight: &Sight, cx: &mut Context<Self>) -> AnyElement {
        let card = f.card;
        let detail = match f.found {
            1 => "1 result".to_owned(),
            n => format!("{n} results"),
        };
        let ring = sight.look.focus;
        div()
            .id(("run-search", card_key(card)))
            .role(gpui::Role::Button)
            .aria_label(format!("{}, {detail}", f.query))
            .tab_index(0)
            .cursor_pointer()
            .w(sight.scale.at(PAST.x))
            .h(sight.scale.at(PAST.y))
            .flex_none()
            .rounded(sight.scale.of(radius::card()))
            .focus_visible(move |el| el.border_1().border_color(ring))
            .child(Past {
                name: f.query.clone(),
                detail: detail.into(),
                picture: Still::None,
                shelf: Default::default(),
                scale: sight.scale,
            })
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if !this.canvas.read(cx).moves_by_hand() {
                        cx.stop_propagation();
                    }
                }),
            )
            .on_click(cx.listener(move |_, _, _, cx| cx.emit(AnswerIntent::Search(card))))
            .on_key_down(cx.listener(move |_, e: &gpui::KeyDownEvent, _, cx| {
                if matches!(e.keystroke.key.as_str(), "enter" | "space") {
                    cx.stop_propagation();
                    cx.emit(AnswerIntent::Search(card));
                }
            }))
            .into_any_element()
    }

    /// One line of work: what it looks for, and the pages it reads for that.
    fn line(
        &mut self,
        f: &Findings,
        hits: Vec<&Hit>,
        sight: &Sight,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (s, look) = (sight.scale, sight.look);
        let found = self
            .doc
            .as_ref()
            .map(|(d, _)| (d.found(), d.sources.clone()));
        let says = |url: &str| {
            let (found, sources) = found.as_ref()?;
            let at = sources.iter().position(|s| s.url.as_deref() == Some(url))?;
            found.get(&(at as Cite + 1)).cloned()
        };
        let (card, goes) = (f.card, self.goes());
        let working = goes && f.working;
        let tiles: Vec<AnyElement> = hits
            .into_iter()
            .enumerate()
            .map(|(i, hit)| {
                // Only a page that is read is worth looking at.
                let picture = match hit.fate {
                    Fate::Reading | Fate::Read => self.hit_look(hit, cx),
                    _ => Still::None,
                };
                let tile = PageTile {
                    title: hit.title.clone(),
                    site: hit.site.clone(),
                    icon: self.tuned(&hit.icon, &look),
                    picture,
                    found: says(&hit.url).unwrap_or_default(),
                    face: match hit.fate {
                        Fate::Found => PageFace::Plain,
                        Fate::Reading if goes => PageFace::Reading,
                        Fate::Reading => PageFace::Plain,
                        Fate::Read => PageFace::Read,
                        Fate::Failed => PageFace::Closed,
                    },
                    lit: false,
                    turning: self.turning,
                    scale: s,
                };
                let (key, other) = (hit.key.clone(), hit.key.clone());
                let ring = look.focus;
                div()
                    .id(("hit", card_key(card) << 3 | i as u64))
                    .role(gpui::Role::Link)
                    .aria_label(hit.title.clone())
                    .tab_index(0)
                    .cursor_pointer()
                    .w(s.at(TILE))
                    .flex_none()
                    .rounded(s.of(radius::row()))
                    .focus_visible(move |el| el.border_1().border_color(ring))
                    .when(hit.fate == Fate::Found && f.read > 0, |el| el.opacity(0.6))
                    .child(tile)
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.emit(AnswerIntent::Result(card, key.clone()))
                    }))
                    .on_key_down(cx.listener(move |_, e: &gpui::KeyDownEvent, _, cx| {
                        if e.keystroke.key == "enter" {
                            cx.stop_propagation();
                            cx.emit(AnswerIntent::Result(card, other.clone()));
                        }
                    }))
                    .into_any_element()
            })
            .collect();
        let end = match (f.read, f.found) {
            (0, 0) if working => String::new(),
            (0, 0) => "Nothing found".to_owned(),
            (0, n) => format!("{n} found"),
            (read, n) => format!("{read} of {n} read"),
        };
        let nothing = f.hits.is_empty() && working;
        div()
            .flex()
            .flex_col()
            .gap(s.of(space::s12()))
            .child(if f.found > 0 {
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(self.folded(f, sight, cx))
                    .child(words(end, text::small(), 1, look.ink.tertiary, s))
                    .into_any_element()
            } else {
                WorkLine {
                    name: capital_first(&f.query),
                    state: if working {
                        RunState::Working(self.turning)
                    } else {
                        RunState::Done
                    },
                    end: end.into(),
                    scale: s,
                }
                .into_any_element()
            })
            .when(nothing, |el| {
                el.child(words(
                    "Looking for pages",
                    text::body(),
                    1,
                    look.ink.tertiary,
                    s,
                ))
            })
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(s.at(BETWEEN))
                    .children(tiles),
            )
            .into_any_element()
    }

    /// What a found page looks like: as it is open, or as it presents itself.
    fn hit_look(&mut self, hit: &Hit, cx: &mut Context<Self>) -> Still {
        let look = self.look_of(&hit.url, cx);
        match (&look, &hit.picture) {
            (Still::None, Some(picture)) => still(picture.clone()),
            _ => look,
        }
    }
}

fn capital_first(words: &str) -> SharedString {
    super::parts::capital(words).into()
}

fn card_key(card: CardId) -> u64 {
    let bytes = card.bytes();
    bytes[8..].iter().fold(0, |all, b| all << 8 | u64::from(*b))
}
