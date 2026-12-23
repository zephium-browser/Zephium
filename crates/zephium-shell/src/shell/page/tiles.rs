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
/// In how many columns so many pages stand. Each is wide enough to be read.
fn columns(wide: Pixels, pages: usize) -> usize {
    let least = sizes::find() * 1.25 + gap();
    let fit = ((wide + gap()) / least) as usize;
    fit.clamp(2, pages.max(2))
}

/// The pages in rows, as they are read: the last ones stand under the others
/// where there is no room beside them.
fn grid(pages: &[CardId], columns: usize) -> Option<Pane> {
    let below = pages.len().saturating_sub(columns);
    let column = |at: usize| {
        let under = (at + below).checked_sub(columns);
        let under = under.and_then(|n| pages.get(columns + n));
        let both = pages.get(at).into_iter().chain(under);
        evenly(both.map(|page| Pane::leaf(key(*page))).collect(), Axis::Col)
    };
    evenly((0..columns).filter_map(column).collect(), Axis::Row)
}

/// All of them along one axis, each with the same share.
fn evenly(panes: Vec<Pane>, axis: Axis) -> Option<Pane> {
    let mut panes = panes.into_iter().rev();
    let mut all = panes.next()?;
    for (n, pane) in panes.enumerate() {
        all = Pane::Branch {
            axis,
            ratio: 1. / (n as f64 + 2.),
            a: Box::new(pane),
            b: Box::new(all),
        };
    }
    Some(all)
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
    /// Opens all of these beside each other, the first where the person is.
    pub(in crate::shell) fn open_all(
        &mut self,
        pages: &[CardId],
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (first, second, rest) = match pages {
            [] => return,
            [one] => return self.open_card(*one, w, cx),
            [first, second, rest @ ..] => (*first, *second, rest),
        };
        self.open_both(first, second, w, cx);
        if rest.is_empty() {
            return;
        }
        for page in rest {
            self.touch(*page);
        }
        let columns = columns(self.well().size.width, pages.len());
        if let Some(beside) = &mut self.front.beside {
            beside.layout = grid(pages, columns);
        }
        cx.notify();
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_opened_together_stand_in_the_order_they_were_chosen() {
        let pages: Vec<_> = (0..4).map(|_| CardId::generate()).collect();
        let at = |wide: f32, n: usize| {
            let columns = columns(px(wide), n);
            let tree = grid(&pages[..n], columns).expect("pages");
            let rooms = split::layout(&tree, area(px(wide), px(wide / 2.)), gap().into());
            let left = |page: &CardId| {
                let room = rooms.iter().find(|(id, _)| *id == key(*page));
                let r = room.expect("a place").1;
                ((r.x / 10.).round() as i32, r.y > 200.)
            };
            pages[..n].iter().map(left).collect::<Vec<_>>()
        };
        // Three in a row where each can be read, and the last one under the
        // second where not.
        let wide = at(1600., 3);
        assert!(wide[0].0 < wide[1].0 && wide[1].0 < wide[2].0);
        assert!(wide.iter().all(|(_, below)| !below));
        let slim = at(1100., 3);
        assert_eq!((slim[1].0, slim[1].1), (slim[2].0, false));
        assert!(slim[2].1);
        // Four in two rows, read from the left.
        let four = at(1100., 4);
        assert_eq!((four[0].0, four[1].0), (four[2].0, four[3].0));
        assert!(!four[1].1 && four[2].1 && four[3].1);
    }
}
