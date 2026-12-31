//! What a coding agent put up on the canvas as parts. It stands right behind
//! the section it was made in, drawn by the hand that draws our own, and says
//! whose it is.

use std::collections::HashSet;
use std::sync::Arc;

use gpui::{AppContext as _, Subscription};
use zephium_canvas::model::rows::Wants;
use zephium_canvas::{Seen, Stands as _};
use zephium_core::product::{self as p, ResourceId};
use zephium_host::cards::runs::{Document, Hand};
use zephium_ui::maker::{Maker, MakerMark};
use zephium_ui::parts::answer::{words, Scale};
use zephium_ui::tokens::{size, space, text};

use super::super::answer::{Blocks, Finds};
use super::super::made::{MadeIntent, MadeView};
use super::*;
use crate::model::{self as m, Origin};

/// From whose it is to what it says.
const OVER: f32 = 36.;

/// The parts of one piece of work.
pub(in crate::shell) struct Parts {
    /// What they are kept as.
    pub card: CardId,
    run: ResourceId,
    who: SharedString,
    maker: Maker,
    view: Entity<MadeView>,
    /// As the run told of them last, which is not told twice.
    heard: Option<Arc<Document>>,
    _hears: [Subscription; 2],
}

impl Parts {
    pub fn wants(&self, cx: &gpui::App) -> Wants {
        let own = self.view.read(cx).wants(cx);
        Wants::new(own.wide, own.high + OVER)
    }

    /// In the room it asked for, which is looked at from this near.
    pub fn drawn(&self, s: Scale, cx: &gpui::App) -> AnyElement {
        let wants = self.wants(cx);
        let look = cx.look();
        let whose = div()
            .h(s.at(OVER))
            .flex()
            .items_start()
            .gap(s.of(space::s6()))
            .child(MakerMark::new(self.maker).size(s.of(size::icon_s())))
            .child(words(
                self.who.clone(),
                text::small(),
                1,
                look.ink.secondary,
                s,
            ));
        div()
            .w(s.at(wants.wide))
            .h(s.at(wants.high))
            .flex()
            .flex_col()
            .child(whose)
            .child(div().flex_1().child(self.view.clone()))
            .into_any_element()
    }

    /// It lets go of its pictures where nobody sees it.
    pub fn seen(&self, zoom: f32, near: bool, cx: &mut gpui::App) {
        let seen = Seen {
            zoom,
            near,
            ..Seen::default()
        };
        self.view.update(cx, |view, cx| view.seen(seen, cx));
    }
}

impl Shell {
    /// Brings the parts behind each piece of work up to what is known now.
    pub(in crate::shell) fn tell_parts(&mut self, cx: &mut Context<Self>) {
        let layer = self.session_layer.read(cx);
        let cards = self.run_cards();
        let made = cards.values().filter_map(|card| {
            let (p::CardKind::Answer(_), p::Origin::Agent(by)) = (&card.kind, card.origin) else {
                return None;
            };
            let p::CardKind::AgentSession(run) = cards.get(&by)?.kind else {
                return None;
            };
            layer.work(by).is_some().then_some((by, card.id, run))
        });
        let made: Vec<_> = made.collect();
        let there: HashSet<CardId> = made.iter().map(|(by, ..)| *by).collect();
        let gone: Vec<_> = layer.parts.keys().copied().collect();
        for by in gone.into_iter().filter(|by| !there.contains(by)) {
            self.session_layer.update(cx, |l, cx| {
                l.parts.remove(&by);
                cx.notify();
            });
            self.settle_rows(cx);
        }
        for (by, card, run) in made {
            let now = self.store.state.runs.entries.get(&run);
            let now = now.filter(|row| row.answer == Some(card));
            let now = now.and_then(|row| row.document.clone());
            let known = self.session_layer.read(cx).parts.get(&by);
            let known = known.filter(|parts| parts.card == card);
            let same = |a: &Option<Arc<Document>>, b| a.as_ref().is_some_and(|a| Arc::ptr_eq(a, b));
            match now {
                Some(doc) if known.is_some_and(|parts| same(&parts.heard, &doc)) => {}
                Some(doc) => self.show_parts((by, card, run), &doc, true, cx),
                None if known.is_none() && self.working.asked.insert(card) => {
                    self.read_parts((by, card, run), cx);
                }
                None => {}
            }
        }
    }

    /// Reads them from what is kept, as after a start.
    fn read_parts(&self, of: (CardId, CardId, ResourceId), cx: &mut Context<Self>) {
        let Some(runs) = self.runs() else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let doc = runs.document(of.1).await;
            let Ok(doc) = doc else { return };
            let _ = this.update(cx, |this, cx| {
                this.show_parts(of, &Arc::new(doc), false, cx);
            });
        })
        .detach();
    }

    fn show_parts(
        &mut self,
        (by, card, run): (CardId, CardId, ResourceId),
        doc: &Arc<Document>,
        heard: bool,
        cx: &mut Context<Self>,
    ) {
        let work = self.session_layer.read(cx).work(by);
        let Some((who, maker)) = work.map(|work| (work.who.clone(), work.maker)) else {
            return;
        };
        let mut shown = self.answer_view(card, doc);
        let Some(blocks) = shown.made.clone() else {
            return;
        };
        for (source, from) in shown.sources.iter_mut().zip(&doc.sources) {
            // What it found itself is by nobody else.
            if from.card == by {
                source.site = who.clone();
            }
        }
        let unknown = shown.sources.iter().filter(|s| s.icon.is_none());
        let unknown = unknown.filter_map(|s| s.url.as_ref().map(ToString::to_string));
        let unknown: Vec<_> = unknown.collect();
        let known = self.session_layer.read(cx).parts.get(&by);
        let known = known.filter(|parts| parts.card == card);
        let is_new = known.is_none();
        let view = match known {
            Some(parts) => parts.view.clone(),
            None => {
                let finds = self.finds();
                cx.new(|cx| {
                    let mut view = MadeView::new(cx);
                    view.set_reader(finds.pictures);
                    view.set_atlas(finds.atlas);
                    view
                })
            }
        };
        let (head, works) = shown.head();
        view.update(cx, |view, cx| {
            let Blocks { made, got, planned } = (*blocks).clone();
            view.announce(planned);
            view.show(head, made, got, shown.sources, works, cx);
        });
        let doc = heard.then(|| doc.clone());
        if is_new {
            let _hears = [
                cx.subscribe(&view, move |this, _, intent: &MadeIntent, cx| {
                    this.on_parts((by, card, run), intent, cx)
                }),
                // It may have become larger, and is drawn with the layer.
                cx.observe(&view, move |this, _, cx| this.parts_grew(by, cx)),
            ];
            let parts = Parts {
                card,
                run,
                who,
                maker,
                view,
                heard: doc,
                _hears,
            };
            self.session_layer.update(cx, |l, cx| {
                l.parts.insert(by, parts);
                cx.notify();
            });
        } else {
            self.session_layer.update(cx, |l, cx| {
                if let Some(parts) = l.parts.get_mut(&by) {
                    parts.heard = doc.or(parts.heard.take());
                }
                cx.notify();
            });
        }
        self.settle_rows(cx);
        self.ask_icons(unknown);
    }

    fn parts_grew(&mut self, by: CardId, cx: &mut Context<Self>) {
        let layer = self.session_layer.read(cx);
        let Some(parts) = layer.parts.get(&by) else {
            return;
        };
        let wants = parts.wants(cx);
        let laid = self
            .rows
            .laid
            .things
            .get(&crate::shell::canvas_id(parts.card));
        let grew = laid.is_none_or(|at| {
            (at.size.x - wants.wide).abs() > 1. || (at.size.y - wants.high).abs() > 1.
        });
        if grew {
            self.settle_rows(cx);
        }
        self.session_layer.update(cx, |_, cx| cx.notify());
    }

    fn on_parts(
        &mut self,
        of: (CardId, CardId, ResourceId),
        intent: &MadeIntent,
        _: &mut Context<Self>,
    ) {
        match intent {
            MadeIntent::Open(url) => self.open_page(url.clone(), Origin::Card(of.1)),
            MadeIntent::Turned { block, turn } => {
                let Some(key) = self.run_key(of.2) else {
                    return;
                };
                let hand = Hand::Turn {
                    block: block.clone(),
                    turn: turn.clone(),
                };
                let ask = m::Ask::Run(zephium_host::cards::runs::RunAsk::Hand(key, hand));
                self.then(ask, move |this, done, _, cx| {
                    // What is kept is what counts, also where it was refused.
                    this.read_parts(of, cx);
                    if done.is_none() {
                        this.notice("That could not be changed", cx);
                    }
                });
            }
        }
    }

    /// Who looks for what parts show.
    pub(in crate::shell) fn finds(&self) -> Finds {
        Finds {
            pictures: self.pages.borrow().search_pictures().map(Arc::new),
            atlas: self.pages.borrow().atlas(),
        }
    }
}
