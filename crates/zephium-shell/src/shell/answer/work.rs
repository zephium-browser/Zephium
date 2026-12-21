//! Evidence in the order the pages came back.
use super::layer::{eased, AnswerLayer, Sight};
use super::parts::still;
use super::*;
use zephium_ui::parts::answer::{site_mark, words, State};
use zephium_ui::parts::found::{Pane, Still};
use zephium_ui::parts::RunState;
use zephium_ui::tokens::{radius, size, space, text};

impl AnswerLayer {
    /// The answer with the pages that stand open for it.
    pub(super) fn whole(&self) -> Option<Rect> {
        let pages = self
            .question
            .iter()
            .flat_map(|q| q.pages.iter().map(|p| &p.0));
        let cards = pages
            .chain(self.page_turns.keys())
            .filter_map(|id| self.cards.get(id).copied());
        cards.chain(self.paper()).reduce(crate::model::union)
    }

    /// Opens the way to the answer, or folds it into its line.
    pub(super) fn unfold(&mut self, open: bool, cx: &mut Context<Self>) {
        self.unfolded = open;
        self.fold.turn(open, cx.look().reduce_motion);
        cx.notify();
    }

    /// How a run ended that did not come to an answer. What it does while it
    /// works, and what can be done about it, the island says.
    pub(super) fn state(&self, q: &QuestionCard, sight: &Sight) -> Option<State> {
        let (state, says): (RunState, SharedString) = match self.now.as_ref().map(|n| &n.1) {
            None if !q.done => (
                RunState::Stopped,
                "Stopped before the answer was ready".into(),
            ),
            Some(Now::Stopped(_)) => (
                RunState::Stopped,
                "Stopped before the answer was ready".into(),
            ),
            Some(Now::Failed { .. }) => (RunState::Failed, "No answer came of it".into()),
            _ => return None,
        };
        Some(State {
            state,
            now: says,
            kept: q.kept.clone(),
            scale: sight.scale,
        })
    }

    pub(super) fn work(
        &mut self,
        q: &QuestionCard,
        doc: Option<&AnswerView>,
        width: f32,
        sight: &Sight,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let (s, look) = (sight.scale, sight.look);
        let mut out = Vec::new();
        if doc.is_none() {
            let step = match self.now.as_ref().map(|n| &n.1) {
                Some(Now::Working(s)) => Some(s.clone()),
                Some(Now::Starting) => Some("Getting started".into()),
                Some(Now::Stopping) => Some("Stopping".into()),
                Some(Now::NeedsPage(_)) => Some("Waiting for a page to open".into()),
                _ => None,
            };
            if let Some(step) = step {
                out.push(words(step, text::body(), 1, look.ink.secondary, s).into_any_element());
            }
        }
        let mut seen = HashSet::new();
        let mut rows: Vec<_> = q
            .hits
            .iter()
            .filter(|h| h.fate == Fate::Read && seen.insert(h.url.as_str()))
            .collect();
        let mut extra = Vec::new();
        if let Some(doc) = doc {
            let plan = self.plan_of(doc);
            for (i, source) in doc.sources.iter().enumerate() {
                let Some(url) = source.url.as_deref() else {
                    continue;
                };
                if !seen.insert(url) {
                    continue;
                }
                extra.push(Hit {
                    url: url.into(),
                    title: source.title.clone(),
                    site: source.site.clone(),
                    icon: source.icon.clone(),
                    picture: source.picture.clone(),
                    fate: Fate::Read,
                    found: plan
                        .found
                        .get(&(i as Cite + 1))
                        .cloned()
                        .unwrap_or_default(),
                    open: source.card.map(|id| {
                        if source.live {
                            AnswerIntent::OpenSource(id)
                        } else {
                            AnswerIntent::OpenRead(id, url.into())
                        }
                    }),
                });
            }
        }
        rows.extend(extra.iter());
        for (i, page) in rows.iter().enumerate() {
            let came = self.landed.get(&page.url).map_or(1., |at| eased(*at));
            let icon = site_mark(
                self.tuned(&page.icon, &look),
                &page.site,
                size::icon_s().into(),
                &look,
                s,
            );
            let name = div()
                .flex()
                .items_center()
                .gap(s.of(space::s8()))
                .child(icon)
                .child(words(page.title.clone(), text::label(), 1, look.ink.primary, s).min_w_0());
            let mut info = div()
                .min_w_0()
                .flex_1()
                .flex()
                .flex_col()
                .gap(s.of(space::s4()))
                .child(name);
            let line = if page.found.is_empty() {
                page.site.clone()
            } else {
                page.found.clone()
            };
            info = info.child(words(line, text::body(), 2, look.ink.secondary, s));
            let mut row = div()
                .w_full()
                .flex()
                .items_center()
                .gap(s.of(space::s12()))
                .opacity(came)
                .child(info);
            if width > 360. {
                let picture = match self.look_of(&page.url, cx) {
                    picture @ Still::Ready { .. } => picture,
                    _ => page.picture.clone().map_or(Still::None, still),
                };
                if !picture.is_none() {
                    row = row.child(
                        div()
                            .relative()
                            .flex_none()
                            .w(s.at(88.))
                            .h(s.at(56.))
                            .child(Pane {
                                still: picture,
                                corner: radius::row(),
                                scale: s,
                            }),
                    );
                }
            }
            out.push(Self::page_link(row, page, i, sight, cx));
        }
        let failed: Vec<_> = q
            .hits
            .iter()
            .filter(|h| h.fate == Fate::Failed && !seen.contains(h.url.as_str()))
            .collect();
        if !failed.is_empty() {
            let label = match failed.len() {
                1 => "1 page would not open".to_string(),
                n => format!("{n} pages would not open"),
            };
            let toggle = |this: &mut Self, cx: &mut Context<Self>| {
                cx.stop_propagation();
                this.failures = !this.failures;
                cx.notify();
            };
            let ring = look.focus;
            out.push(
                div()
                    .id("closed-pages")
                    .role(gpui::Role::Button)
                    .aria_label(label.clone())
                    .tab_index(0)
                    .cursor_pointer()
                    .focus_visible(move |el| el.border_1().border_color(ring))
                    .child(words(
                        format!("{label}  {}", if self.failures { "−" } else { "+" }),
                        text::small(),
                        1,
                        look.ink.secondary,
                        s,
                    ))
                    .on_click(cx.listener(move |this, _, _, cx| toggle(this, cx)))
                    .on_key_down(cx.listener(move |this, e: &gpui::KeyDownEvent, _, cx| {
                        if matches!(e.keystroke.key.as_str(), "enter" | "space") {
                            toggle(this, cx);
                        }
                    }))
                    .into_any_element(),
            );
            if self.failures {
                let list = failed.iter().enumerate().map(|(i, h)| {
                    let row = words(h.title.clone(), text::small(), 1, look.ink.secondary, s);
                    Self::page_link(row, h, rows.len() + i, sight, cx)
                });
                out.push(
                    div()
                        .flex()
                        .flex_col()
                        .gap(s.of(space::s8()))
                        .children(list)
                        .into_any_element(),
                );
            }
        }
        out
    }

    fn page_link(row: Div, h: &Hit, i: usize, sight: &Sight, cx: &mut Context<Self>) -> AnyElement {
        let Some(open) = h.open.clone() else {
            return row.into_any_element();
        };
        let key = open.clone();
        let ring = sight.look.focus;
        row.id(("opened", i))
            .role(gpui::Role::Link)
            .aria_label(format!("{}, {}", h.title, h.site))
            .tab_index(0)
            .cursor_pointer()
            .rounded(sight.scale.of(radius::row()))
            .focus_visible(move |el| el.border_1().border_color(ring))
            .on_click(cx.listener(move |_, _, _, cx| {
                cx.stop_propagation();
                cx.emit(open.clone());
            }))
            .on_key_down(cx.listener(move |_, e: &gpui::KeyDownEvent, _, cx| {
                if e.keystroke.key == "enter" {
                    cx.stop_propagation();
                    cx.emit(key.clone());
                }
            }))
            .into_any_element()
    }

    /// Notes when each page was first opened, so it comes in once and stays.
    pub(super) fn note_landed(&mut self, q: &QuestionCard, still: bool) {
        let now = Instant::now();
        let at = if still {
            now - zephium_ui::tokens::motion::open()
        } else {
            now
        };
        let hits = q.hits.iter().filter(|h| h.fate == Fate::Read);
        for (i, hit) in hits.enumerate() {
            // Opened together, they keep the order they were found in.
            self.landed
                .entry(hit.url.clone())
                .or_insert(at + Duration::from_nanos(i as u64));
        }
    }
}
