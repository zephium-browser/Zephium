//! Edge drops and divider geometry use the same split tree. Its leaf ids are
//! local geometry keys only, never native view handles.
use super::beside::{gap, Beside};
use crate::{
    model::{CardId, CardKind},
    shell::{head, Place, Shell},
};
use gpui::{point, px, size, Bounds, Context, Pixels, Point, Window};
use zephium_core::{
    geometry::Rect,
    ids::ItemId,
    split::{self, Axis, Pane},
};
use zephium_ui::tokens::size as sizes;

fn key(id: CardId) -> ItemId {
    u128::from_be_bytes(id.bytes()).into()
}
fn card(id: ItemId) -> CardId {
    u128::from_be_bytes(id.bytes()).into()
}
pub(super) fn area(width: Pixels, height: Pixels) -> Rect {
    let bar = head::bar();
    Rect::new(0., bar.into(), width.into(), (height - bar).into())
}
pub(super) fn bounds(r: Rect) -> Bounds<Pixels> {
    Bounds::new(
        point(px(r.x as f32), px(r.y as f32)),
        size(px(r.width as f32), px(r.height as f32)),
    )
}
impl Beside {
    pub(super) fn tree(&self, first: CardId) -> Pane {
        self.layout.clone().unwrap_or_else(|| {
            let mut p = Pane::leaf(key(first));
            p.split(key(first), key(self.card), Axis::Row, false);
            p.set_ratio(&[], self.part.into());
            p
        })
    }
    pub(super) fn cards(&self) -> Vec<CardId> {
        self.layout.as_ref().map_or_else(
            || vec![self.card],
            |p| p.tabs().into_iter().map(card).collect(),
        )
    }
    pub(super) fn focus(&mut self, first: CardId, id: CardId) {
        self.there = id != first;
        if self.there {
            self.card = id;
        }
    }
    pub(super) fn rooms(&self, cw: Pixels, ch: Pixels) -> Option<Vec<(CardId, Bounds<Pixels>)>> {
        let tree = self.layout.as_ref()?;
        Some(
            split::layout(tree, area(cw, ch), gap().into())
                .into_iter()
                .map(|(id, r)| (card(id), bounds(r)))
                .collect(),
        )
    }
}
impl Shell {
    pub(in crate::shell) fn tiled(&self) -> bool {
        self.front
            .beside
            .as_ref()
            .is_some_and(|b| b.layout.is_some())
    }
    pub(in crate::shell) fn beside_cards(&self) -> Vec<CardId> {
        self.front
            .beside
            .as_ref()
            .map_or_else(Vec::new, Beside::cards)
    }
    fn proposed_split(&self, id: CardId, at: Point<Pixels>) -> Option<(Pane, Rect)> {
        let Place::Open(first) = self.place else {
            return None;
        };
        if self.places.open.is_some()
            || self.front.talk.is_some()
            || self.open_page_id().is_none()
            || !matches!(self.card(id)?.kind, CardKind::Page(_))
            || self.store.state.canvas.bindings.anonymous.contains(&id)
        {
            return None;
        }
        let mut tree = self
            .front
            .beside
            .as_ref()
            .map_or_else(|| Pane::leaf(key(first)), |b| b.tree(first));
        if tree.contains(key(id)) || tree.tabs().len() >= 4 {
            return None;
        }
        let well = self.well();
        let region = area(well.size.width, well.size.height);
        let at = at - well.origin;
        let target = split::drop_target(&tree, region, gap().into(), at.x.into(), at.y.into())?;
        tree.split(
            target.tab,
            key(id),
            target.edge.axis(),
            target.edge.before(),
        );
        Some((tree, target.zone))
    }
    pub(in crate::shell) fn split_hint(
        &self,
        id: CardId,
        at: Point<Pixels>,
    ) -> Option<Bounds<Pixels>> {
        Some(bounds(self.proposed_split(id, at)?.1) + self.well().origin)
    }
    pub(in crate::shell) fn drop_pane(
        &mut self,
        id: CardId,
        at: Point<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some((tree, _)) = self.proposed_split(id, at) else {
            return false;
        };
        self.put_beside(id, w, cx);
        if let Some(b) = &mut self.front.beside {
            b.layout = Some(tree);
        }
        true
    }
    pub(super) fn remove_pane(&mut self, id: CardId, w: &mut Window, cx: &mut Context<Self>) {
        let Some(b) = self.front.beside.take() else {
            return;
        };
        let Some(mut tree) = b.layout.and_then(|tree| tree.remove(key(id))) else {
            return;
        };
        for tab in tree.tabs() {
            if self.card(card(tab)).is_none() {
                let Some(next) = tree.remove(tab) else { return };
                tree = next;
            }
        }
        let ids = tree.tabs();
        let first = self
            .place
            .card()
            .filter(|v| ids.contains(&key(*v)))
            .unwrap_or_else(|| card(ids[0]));
        if self.place.card() != Some(first) {
            self.show_page(first, w, cx);
        }
        if let Some(other) = ids.iter().copied().map(card).find(|c| *c != first) {
            self.put_beside(other, w, cx);
            if let Some(b) = &mut self.front.beside {
                b.layout = Some(tree);
            }
        } else {
            self.return_focus(w, cx);
        }
    }
    #[cfg(feature = "measure")]
    pub(in crate::shell) fn measure_split(
        &mut self,
        ratio: Option<f64>,
        cx: &mut Context<Self>,
    ) -> bool {
        let well = self.well();
        let Some(first) = self.place.card() else {
            return false;
        };
        let Some(b) = self.front.beside.as_mut() else {
            return false;
        };
        let rect = area(well.size.width, well.size.height);
        let Some(d) = split::dividers(&b.tree(first), rect, gap().into())
            .into_iter()
            .next()
        else {
            return false;
        };
        b.held = ratio.map(|_| 0);
        if let Some(value) = ratio {
            self.size_pane(&d, value, cx);
        }
        cx.notify();
        true
    }

    pub(super) fn size_pane(&mut self, d: &split::Divider, ratio: f64, cx: &mut Context<Self>) {
        let Some(b) = &mut self.front.beside else {
            return;
        };
        let (space, least) = match d.axis {
            Axis::Row => (d.rect.width, sizes::find()),
            Axis::Col => (d.rect.height, sizes::control_l() * 3.),
        };
        let min = (f64::from(least) / (space - f64::from(gap())).max(1.)).min(0.5);
        let ratio = ratio.clamp(min, 1. - min);
        if let Some(tree) = &mut b.layout {
            tree.set_ratio(&d.path, ratio)
        } else {
            b.part = ratio as f32;
        }
        cx.notify();
    }
}
