//! The foot of an answer: the pages it rests on, and at their end, where a
//! search has its engine, the one who answered, with the way on from here.

use zephium_host::cards::runs::Span;
use zephium_ui::material::{edge_layer, Reach, Relief};
use zephium_ui::parts::found::{lines, PageCard, Shelf, Still, Whose};
use zephium_ui::sign::{Glyph, Sign};
use zephium_ui::tokens::{line, radius, size, Depth};

use super::*;
use crate::shell::creature::{small, State};

/// How wide a page is here, how many stand in a row, and the least and, at
/// work, the most the one who answered takes.
pub(super) const LEAF: f32 = 176.;
const LEAVES: usize = 3;
const OWN: (f32, f32) = (330., 520.);
/// From the edge of its card to what is in it.
const IN: f32 = 16.;
const ROW: f32 = 32.;
/// How many next steps it names.
const NEXT: usize = 2;
/// What an answer asks back is no longer than this.
const ASKS: usize = 3;

/// A page, large while it is read and small at the foot of the answer.
pub(super) struct Leaf {
    pub key: u64,
    pub card: PageCard,
    pub go: Go,
}

pub(super) enum Go {
    Page(Cite),
    Found(AnswerIntent),
    Nowhere,
}

/// Its title, or where it is when that only repeats whose it is.
fn titled(source: &Source) -> SharedString {
    if !source.title.eq_ignore_ascii_case(&source.site) {
        // The site stands over it already.
        let after = |sep: &str| {
            let (site, rest) = source.title.split_once(sep)?;
            let same = site.trim().eq_ignore_ascii_case(&source.site) && !rest.trim().is_empty();
            same.then(|| SharedString::from(rest.trim().to_owned()))
        };
        let rest = [" - ", " – ", " | ", " · ", ": "]
            .into_iter()
            .find_map(after);
        return rest.unwrap_or_else(|| source.title.clone());
    }
    let place = source.url.as_ref().and_then(|url| {
        let (_, rest) = url.split_once("://")?;
        let (_, path) = rest.split_once('/')?;
        let path = path.split(['?', '#']).next()?.trim_matches('/');
        (!path.is_empty()).then(|| path.to_owned().into())
    });
    place.unwrap_or_else(|| source.title.clone())
}

/// What stands for the one who answered.
pub(super) fn own_key() -> u64 {
    key("own")
}

impl AnswerLayer {
    /// A page in a place of this size.
    pub(super) fn leaf(
        &mut self,
        leaf: Leaf,
        (wide, high): (f32, f32),
        sight: &Sight,
        trace: &Trace,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Leaf { key, mut card, go } = leaf;
        card.wide = wide;
        let at = key as usize;
        let cite = match go {
            Go::Page(n) => Some(n),
            _ => None,
        };
        card.shelf.over = self.at == Some(at) || cite.is_some() && self.hover == cite;
        self.reads.went.insert(key);
        let name = format!("{}, {}", card.title, card.whose.name);
        let el = self.opens(at, name, go, sight, trace, cx).child(card);
        let part = self.came(("leaf", key));
        let el = div().opacity(part).child(el);
        self.glide(key, wide, high, el, sight)
    }

    /// A place that leads to a page, pressed or from the keys.
    pub(super) fn opens(
        &mut self,
        at: usize,
        name: String,
        go: Go,
        sight: &Sight,
        trace: &Trace,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<Div> {
        let open: Option<zephium_ui::parts::Handler> = match go {
            Go::Page(n) => {
                let open = trace.open.clone();
                Some(std::rc::Rc::new(move |window, cx| open(n, window, cx)))
            }
            Go::Found(intent) => Some(self.act(cx, move |_, cx| cx.emit(intent.clone()))),
            Go::Nowhere => None,
        };
        let (ring, corner) = (sight.look.focus, sight.scale.of(radius::card()));
        div()
            .id(("leaf", at))
            .size_full()
            .rounded(corner)
            .when_some(open, |el, open| {
                let pressed = open.clone();
                el.role(gpui::Role::Link)
                    .aria_label(name)
                    .cursor_pointer()
                    .tab_index(0)
                    .focus_visible(move |el| el.border(line::focus()).border_color(ring))
                    .on_hover(self.points(at, cx))
                    .on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        open(window, cx);
                    })
                    .on_key_down(move |e: &gpui::KeyDownEvent, window, cx| {
                        if e.keystroke.key == "enter" {
                            cx.stop_propagation();
                            pressed(window, cx);
                        }
                    })
            })
    }

    pub(super) fn foot_of(
        &mut self,
        reading: Option<Vec<Leaf>>,
        on: On,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let s = on.sight.scale;
        let both = on.both();
        let large = std::mem::take(&mut self.large);
        let stood = std::mem::take(&mut self.stood);
        let gathered = matches!(
            on.doc.stands.as_deref(),
            Some(Layout {
                stands: Stands::Waits { .. },
                ..
            })
        );
        // Beside a table the pages are where it is from, and not what it shows.
        let held = matches!(
            on.doc.stands.as_deref(),
            Some(Layout {
                stands: Stands::Choice { .. },
                ..
            })
        );
        let mut leaves = reading.unwrap_or_else(|| {
            let mut pages = self.plan_of(on.doc).leaves.clone();
            // A thing is the way to its own page.
            pages.retain(|n| !stood.contains(n));
            pages.sort_by_key(|n| large.contains(n));
            pages
                .iter()
                .take(LEAVES)
                .filter_map(|n| self.page_leaf(*n, held || large.contains(n), on, cx))
                .collect()
        });
        let room = if both { on.width - OWN.0 } else { on.width };
        let fit = (((room + NEAR) / (LEAF + NEAR)) as usize).clamp(1, waits::LATER);
        let fit = if gathered { fit } else { fit.min(LEAVES) };
        let (fit, leaf) = if both {
            (fit, LEAF)
        } else {
            (2, ((on.width - NEAR) / 2.).floor())
        };
        leaves.truncate(fit);
        let left = on.width - (leaf + NEAR) * leaves.len() as f32;
        // At work it says one line, and spreads once there is a way on. It never
        // ends just short of what stands above it.
        let wide = match (both, &on.doc.next) {
            (true, Some(_)) if left > OWN.1 * 1.25 => OWN.1,
            (true, Some(_)) => left,
            (true, None) => left,
            _ => on.width,
        };
        let own_high = self.own_high(on, wide, window.is_some(), cx);
        let pages = leaves.iter().map(|l| l.card.height(leaf, cx));
        let pages = pages.fold(0., f32::max);
        let high = if both { pages.max(own_high) } else { pages };
        let mut row: Vec<AnyElement> = leaves
            .into_iter()
            .map(|l| self.leaf(l, (leaf, high), on.sight, on.trace, cx))
            .collect();
        let own = match (window, self.followed.clone()) {
            (_, Some(words)) => Some(self.went_on(words, on, cx)),
            (Some(window), None) => Some(self.own(on, window, cx)),
            _ => None,
        };
        if let Some(own) = own {
            let high = if both { high } else { own_high };
            let part = self.came("own");
            row.push(self.glide(own_key(), wide, high, own.opacity(part), on.sight));
        }
        let way = self.way_open(on, cx);
        div()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .when(!both, |el| el.flex_wrap())
                    .gap(s.at(NEAR))
                    .children(row),
            )
            .children(way)
            .into_any_element()
    }

    /// A page in the row. One whose picture stands large already shows what was
    /// found there, like one without a picture.
    fn page_leaf(&mut self, n: Cite, seen: bool, on: On, cx: &mut Context<Self>) -> Option<Leaf> {
        let source = on.doc.source(n)?.clone();
        let words = self.plan_of(on.doc).found.get(&n).cloned();
        // Else what was found while it was read.
        let words = words.or_else(|| {
            let hits = &self.question.as_ref()?.hits;
            let hit = hits
                .iter()
                .find(|h| source.url.as_deref() == Some(h.url.as_str()))?;
            (!hit.found.is_empty()).then(|| hit.found.clone())
        });
        // Where all of it is one place, that was said already.
        let one = match on.doc.stands.as_deref() {
            Some(Layout {
                stands: Stands::Waits { items, .. },
                ..
            }) => waits::place_of(items).is_some_and(|site| site == source.site.as_ref()),
            _ => false,
        };
        // What was taken from it says more than what it calls itself.
        let title = match words {
            Some(_) => SharedString::default(),
            None => titled(&source),
        };
        // Nor does it say the name of its site twice.
        let title = match title == source.site {
            true => SharedString::default(),
            false => title,
        };
        let (title, name) = match one && !title.is_empty() {
            true => (SharedString::default(), title),
            false => (title, source.site.clone()),
        };
        let card = PageCard {
            title,
            picture: match seen {
                true => Still::None,
                false => self.page_look(Some(&source), cx),
            },
            whose: Whose {
                icon: self.tuned(&source.icon, &on.sight.look),
                name,
            },
            note: SharedString::default(),
            words: words.unwrap_or_default(),
            price: SharedString::default(),
            wide: 0.,
            high: None,
            shelf: Shelf::default(),
            scale: on.sight.scale,
        };
        // The page that stood large while it was read is this one.
        let key = match &source.url {
            Some(url) => key(("page", url.as_ref())),
            None => key(("page", n)),
        };
        let go = Go::Page(n);
        Some(Leaf { key, card, go })
    }

    /// What the answer asks back, if it does.
    fn asks_back(on: On) -> Option<Words> {
        let mut asks = on.doc.stands.as_ref()?.asks.clone()?;
        // It stands alone, so nothing in it needs to be louder.
        for span in &mut asks {
            if let Span::Strong(words) = span {
                *span = Span::Plain(std::mem::take(words));
            }
        }
        Some(asks)
    }

    pub(super) fn own_high(&self, on: On, wide: f32, live: bool, cx: &gpui::App) -> f32 {
        let inner = wide - IN * 2. - ROW - f32::from(space::s8());
        let line = f32::from(text::reading().line);
        let said = |words: &str| lines(words, text::reading(), inner, ASKS, cx) as f32 * line + 10.;
        let own = match (&self.followed, &on.doc.next) {
            (Some(words), _) => said(words) + ROW,
            _ if !live => return 0.,
            (None, Some(_)) => ROW,
            (None, None) => {
                let asks = Self::asks_back(on)
                    .map_or(0., |words| said(&zephium_host::cards::runs::spoken(&words)));
                let next = on.doc.next_asks().len().min(NEXT) as f32;
                let foot = if self.has_way(on.doc) { 1. } else { 0. };
                asks + ROW * (1. + next + foot)
            }
        };
        own + IN * 2.
    }

    fn own_card(&self, on: On) -> Div {
        let (s, look) = (on.sight.scale, on.sight.look);
        div()
            .relative()
            .rounded(s.of(radius::card()))
            .bg(look.tone.raised)
            .shadow(look.shadow(Depth::Control))
            .flex()
            .flex_col()
            .justify_between()
            .p(s.at(IN))
    }

    fn own_edge(on: On) -> impl IntoElement {
        let look = on.sight.look;
        let corner = on.sight.scale.of(radius::card());
        edge_layer(corner, look.edge(Relief::Raised, Reach::Control))
    }

    /// The one who answered: what it does while more comes, and then the way
    /// on: a question, what it would do next, and how it came to this.
    fn own(&mut self, on: On, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let (s, look, doc) = (on.sight.scale, on.sight.look, on.doc);
        let state = self.question.as_ref().and_then(|q| self.state(q, on.sight));
        let card = self.own_card(on);
        let card = match (&doc.next, state) {
            (_, Some(state)) => card.child(state),
            (Some(step), None) => card.child(self.doing(step.clone(), on)),
            (None, None) => {
                let (field, acts) = self.asking(doc, on.sight, window, cx);
                // What it asks is answered in the line under it.
                let asks = Self::asks_back(on).map(|words| Prose {
                    id: "asks".into(),
                    runs: self.runs(doc, &words, on.sight),
                    step: text::reading(),
                    ink: look.ink.primary,
                    lines: Some(ASKS),
                    trace: on.trace.clone(),
                    open: self.follows(cx),
                    scale: s,
                });
                let beside = s.at(ROW) + s.of(space::s8());
                let row = |el: AnyElement| {
                    div()
                        .flex()
                        .items_center()
                        .min_h(s.at(ROW))
                        .gap(s.of(space::s8()))
                        .child(el)
                };
                // With nothing to tell of the way, what one does with the
                // answer stands in the line itself.
                let way = self.how(on, cx);
                let (acts, own) = match way.is_some() {
                    true => (acts, Vec::new()),
                    false => (Vec::new(), acts),
                };
                let field = div().flex_1().min_w_0().child(field).into_any_element();
                let (first, second) = match asks {
                    Some(asks) => {
                        let asks = div().flex_1().min_w_0().py(s.at(5.)).child(asks);
                        let asks = row(self.face(State::Asks, on).into_any_element())
                            .items_start()
                            .child(asks);
                        (asks, Some(row(field).children(own).pl(beside)))
                    }
                    None => (
                        row(self.face(State::Rests, on).into_any_element())
                            .child(field)
                            .children(own),
                        None,
                    ),
                };
                let foot = way.map(|way| {
                    div()
                        .flex()
                        .items_center()
                        .h(s.at(ROW))
                        .pl(beside)
                        .gap(s.of(space::s4()))
                        .child(way)
                        .child(div().flex_1())
                        .children(acts)
                });
                let card_id = doc.card;
                card.cursor_text()
                    .on_mouse_down(
                        gpui::MouseButton::Left,
                        cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.focus_further(card_id, window, cx);
                        }),
                    )
                    .child(
                        div().flex().flex_col().child(first).children(second).child(
                            div()
                                .pl(beside - s.of(space::s8()))
                                .flex()
                                .flex_col()
                                .children(self.nexts(on, cx)),
                        ),
                    )
                    .children(foot)
            }
        };
        card.child(Self::own_edge(on))
    }

    /// Where they asked on from an earlier answer, their words stay.
    pub(super) fn went_on(&mut self, words: SharedString, on: On, cx: &mut Context<Self>) -> Div {
        let (s, look) = (on.sight.scale, on.sight.look);
        self.own_card(on)
            .child(
                look::words(words, text::reading(), ASKS, look.ink.primary, s)
                    .px(s.of(space::s4()))
                    .py(s.at(5.)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .h(s.at(ROW))
                    .px(s.of(space::s4()))
                    .children(self.how(on, cx)),
            )
            .child(Self::own_edge(on))
    }

    /// Who is at work, asks or has answered.
    pub(super) fn face(&self, state: State, on: On) -> Div {
        let s = on.sight.scale;
        div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(s.at(ROW))
            .child(small(state, s.of(size::control_s())))
    }

    pub(super) fn doing(&self, step: SharedString, on: On) -> Div {
        let (s, look) = (on.sight.scale, on.sight.look);
        div()
            .flex()
            .items_center()
            .gap(s.of(space::s8()))
            .child(self.face(State::Reads, on))
            .child(look::words(step, text::reading(), 2, look.ink.secondary, s))
    }

    /// What it could do next, each a line that is pressed.
    fn nexts(&self, on: On, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let (s, look, card) = (on.sight.scale, on.sight.look, on.doc.card);
        let asks = on.doc.next_asks().into_iter().take(NEXT).enumerate();
        asks.map(|(i, words)| {
            let ask = words.to_string();
            let hover = look.fill.quiet;
            let (press, key) = (ask.clone(), ask);
            div()
                .id(("next", i))
                .role(gpui::Role::Button)
                .aria_label(words.clone())
                .tab_index(0)
                .cursor_pointer()
                .flex()
                .items_center()
                .gap(s.of(space::s12()))
                .h(s.at(ROW))
                .px(s.of(space::s8()))
                .rounded(s.of(radius::row()))
                .hover(move |el| el.bg(hover))
                .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |_, _, _, cx| {
                    cx.stop_propagation();
                    cx.emit(AnswerIntent::further(card, press.clone()));
                }))
                .on_key_down(cx.listener(move |_, e: &gpui::KeyDownEvent, _, cx| {
                    if matches!(e.keystroke.key.as_str(), "enter" | "space") {
                        cx.stop_propagation();
                        cx.emit(AnswerIntent::further(card, key.clone()));
                    }
                }))
                .child(
                    Glyph::new(Sign::Forward)
                        .size(s.of(size::icon_s()))
                        .color(look.ink.tertiary),
                )
                .child(look::words(words, text::reading(), 1, look.ink.primary, s))
                .into_any_element()
        })
        .collect()
    }

    /// Whether there is something to tell of how it came to this.
    fn has_way(&self, doc: &AnswerView) -> bool {
        let hits = self.question.as_ref().map(|q| q.hits.is_empty());
        hits.is_some_and(|none| !none || doc.pages() > 0)
    }

    pub(super) fn how(&self, on: On, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.has_way(on.doc) {
            return None;
        }
        let (s, look) = (on.sight.scale, on.sight.look);
        let hover = look.ink.primary;
        let open = self.unfolded;
        Some(
            div()
                .id("how-i-got-this")
                .role(gpui::Role::Button)
                .aria_label("How I got this")
                .aria_expanded(open)
                .tab_index(0)
                .flex_none()
                .cursor_pointer()
                .h(s.at(ROW))
                .flex()
                .items_center()
                .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .text_color(look.ink.tertiary)
                .hover(move |el| el.text_color(hover))
                .child(look::words(
                    "How I got this",
                    text::small(),
                    1,
                    if open {
                        look.ink.primary
                    } else {
                        look.ink.tertiary
                    },
                    s,
                ))
                .on_click(cx.listener(|this, _, _, cx| {
                    cx.stop_propagation();
                    this.unfold(!this.unfolded, cx);
                }))
                .on_key_down(cx.listener(|this, e: &gpui::KeyDownEvent, _, cx| {
                    if matches!(e.keystroke.key.as_str(), "enter" | "space") {
                        cx.stop_propagation();
                        this.unfold(!this.unfolded, cx);
                    }
                }))
                .into_any_element(),
        )
    }

    /// Every page it opened and what each gave, under the foot.
    pub(super) fn way_open(&mut self, on: On, cx: &mut Context<Self>) -> Option<AnyElement> {
        let part = self.fold.part();
        if part <= 0. {
            return None;
        }
        let width = on.width.min(super::super::written::MEASURE);
        let body = self.way_body(on.doc, width, part, on.sight, cx);
        Some(
            div()
                .w(on.sight.scale.at(width))
                .child(body)
                .into_any_element(),
        )
    }
}
