use super::*;
use gpui::{DispatchPhase, MouseMoveEvent, MouseUpEvent, Point};
use std::time::Instant;
use zephium_ui::{
    motion,
    parts::{
        sidebar::{Carry, Target},
        Typed as _,
    },
    tokens::{radius, space, text, ActiveLook as _, Depth},
};

pub(super) struct Drag {
    pub from: Carry,
    pub lifted: bool,
    pub over: Option<Target>,
    start: Point<Pixels>,
    at: Point<Pixels>,
    since: Instant,
    workspace: Option<WorkspaceId>,
    pub(super) space: Option<m::SpaceId>,
    scroll: Point<Pixels>,
    cards: Vec<CardId>,
    dwell: Option<gpui::Task<()>>,
    ready: bool,
}

impl Shell {
    pub(super) fn pickup(&mut self, from: Carry, at: Point<Pixels>) {
        self.side.drag = Some(Drag {
            from,
            lifted: false,
            over: None,
            start: at,
            at,
            since: Instant::now(),
            workspace: self.workspace(),
            space: None,
            scroll: self.side.list.offset(),
            cards: vec![],
            dwell: None,
            ready: false,
        });
    }

    pub(in crate::shell) fn cancel_side_drag(&mut self, cx: &mut Context<Self>) -> bool {
        if self.side.resize.take().is_some() {
            cx.notify();
            return true;
        }
        if let Some(drag) = self.side.drag.take() {
            self.side.list.set_offset(drag.scroll);
            cx.notify();
            return true;
        }
        false
    }

    pub(super) fn cancel_key(&mut self, e: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        if e.keystroke.key == "escape" && self.cancel_side_drag(cx) {
            cx.stop_propagation();
            return true;
        }
        false
    }

    pub(in crate::shell) fn carrying_page(&self) -> bool {
        self.side
            .drag
            .as_ref()
            .is_some_and(|d| d.lifted && matches!(d.from, Carry::Row { page: true, .. }))
    }

    fn move_drag(&mut self, e: &MouseMoveEvent, cx: &mut Context<Self>) {
        let at = e.position;
        if e.pressed_button != Some(MouseButton::Left) {
            if self.side.drag.is_some() {
                self.cancel_side_drag(cx);
            }
            return;
        }
        let from_canvas = self.side.drag.is_none();
        if from_canvas
            && at.x < self.side_width()
            && self.place == Place::Canvas
            && let Some(id) = self.canvas.update(cx, |canvas, cx| canvas.take_drag(cx))
        {
            let page = self
                .card(id.into())
                .is_some_and(|c| matches!(c.kind, CardKind::Page(_)));
            self.pickup(Carry::Row { id, page }, at);
        }
        let Some(mut drag) = self.side.drag.take() else {
            return;
        };
        if !drag.lifted {
            if !from_canvas && (at - drag.start).magnitude() < f64::from(f32::from(space::s4())) {
                self.side.drag = Some(drag);
                return;
            }
            if let Carry::Row { id, .. } = drag.from {
                let id = id.into();
                let mut ids = self.canvas_selection(cx);
                if !ids.contains(&id) {
                    ids = vec![id]
                }
                let rows = &self.store.state.canvas.outline;
                ids.sort_by_key(|id| rows.iter().position(|v| v == id));
                drag.cards = ids;
            }
            drag.lifted = true;
            if matches!(drag.from, Carry::Row { page: true, .. }) {
                cx.notify();
            }
        }
        let target = self
            .side
            .targets
            .at(at)
            .filter(|to| to.accepts(drag.from))
            .filter(|to| match to {
                Target::Space(space) => {
                    drag.space.is_some()
                        || m::SpaceId::from(*space) != self.store.state.places.space
                }
                Target::After(id) => !drag.cards.contains(&CardId::from(*id)),
                _ => true,
            });
        if target != drag.over {
            drag.over = target;
            drag.ready = false;
            drag.since = cx.background_executor().now();
            drag.dwell = None;
            if matches!(target, Some(Target::Workspace(..) | Target::Space(_))) {
                let since = drag.since;
                drag.dwell = Some(cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(motion::PEEK_DELAY).await;
                    let _ = this.update(cx, |s, cx| {
                        if let Some(d) = s.side.drag.as_mut().filter(|d| d.since == since) {
                            d.ready = true;
                            if let Some(Target::Space(id)) = d.over {
                                let id = id.into();
                                d.space = (id != s.store.state.places.space).then_some(id);
                                s.side.list.set_offset(point(px(0.), px(0.)));
                            }
                            gpui::App::notify(cx, s.side.layer.entity_id());
                        }
                    });
                }));
            }
        }
        drag.at = at;
        self.side.drag = Some(drag);
        gpui::App::notify(cx, self.side.layer.entity_id());
    }

    fn let_go_side(&mut self, at: Point<Pixels>, w: &mut Window, cx: &mut Context<Self>) {
        let Some(drag) = self.side.drag.take() else {
            return;
        };
        if !drag.lifted {
            return;
        }
        cx.stop_propagation();
        cx.notify();
        if drag.workspace != self.workspace() {
            return;
        }
        if drag.space.is_some() {
            self.side.list.set_offset(drag.scroll);
        }
        // A captured mouse-up can arrive beyond the window.
        let size = w.viewport_size();
        if at.x < px(0.) || at.y < px(0.) || at.x >= size.width || at.y >= size.height {
            self.side.list.set_offset(drag.scroll);
            return;
        }
        let outside = at.x > self.side_width();
        if outside
            && let [id] = drag.cards.as_slice()
            && self.drop_pane(*id, at, w, cx)
        {
            return;
        }
        let on_canvas = outside
            && self.well().contains(&at)
            && self.place == Place::Canvas
            && self.places.open.is_none();
        if outside && let Carry::App(id) = drag.from {
            if on_canvas
                && !self.field_bounds.contains(&at)
                && !self.island_bounds.is_some_and(|b| b.contains(&at))
                && let Some(workspace) = drag.workspace
            {
                self.side.floating = false;
                let bounds = self.drop_bounds(at, true, cx);
                self.enqueue(m::Ask::App(zephium_core::product::AppAction::Keep(
                    id.into(),
                    workspace,
                    Some(bounds),
                )));
                self.focus_canvas(w, cx);
            } else {
                self.side.list.set_offset(drag.scroll);
            }
            return;
        }
        if outside {
            self.side.floating = false;
        }
        if on_canvas {
            if let Carry::Row { id, .. } = drag.from
                && let Some(card) = self.card(id.into())
            {
                let world = self.drop_world(at, cx);
                let dx = (world.x - f32::from(card.bounds.width) / 2.).round() as i32;
                let dx = dx.saturating_sub(card.bounds.x);
                let dy = (world.y - f32::from(card.bounds.height) / 2.).round() as i32;
                let dy = dy.saturating_sub(card.bounds.y);
                let edits = drag
                    .cards
                    .into_iter()
                    .filter_map(|id| {
                        let mut b = self.card(id)?.bounds;
                        b.x = b.x.saturating_add(dx);
                        b.y = b.y.saturating_add(dy);
                        Some((id, b))
                    })
                    .collect();
                self.enqueue(m::Ask::Place(edits));
                self.focus_canvas(w, cx);
            }
            return;
        }
        if let Some(target) = self.side.targets.at(at).filter(|t| t.accepts(drag.from)) {
            if matches!(target,Target::Space(space) if m::SpaceId::from(space)==self.store.state.places.space)
            {
                return;
            }
            if let Some(space) = drag.space
                && let Target::Workspace(id, _) = target
            {
                if let Some(ask) = self
                    .side
                    .swipe
                    .pages
                    .get(&space)
                    .and_then(|page| page.drop_into(drag.cards, id.into()))
                {
                    self.side.dropped = true;
                    self.side.focus.focus(w, cx);
                    self.enqueue(ask);
                }
            } else {
                self.drop_cards(drag.from, target, drag.cards, w, cx);
            }
        }
    }

    pub(super) fn track_pointer(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        use super::layout::{MAX_WIDTH, MIN_WIDTH};
        let owner = cx.weak_entity();
        let held = self.side.drag.is_some() || self.side.resize.is_some();
        let targets = self.side.targets.clone();
        gpui::canvas(
            move |_, _, _| targets.clear(),
            move |bounds, _, window, _| {
                // A touchpad reports the lift at the current pointer position.
                let swipe = owner.clone();
                window.on_mouse_event(move |e: &gpui::ScrollEvent, phase, w, cx| {
                    if phase == DispatchPhase::Capture
                        && matches!(
                            e.touch_phase,
                            gpui::TouchPhase::Ended | gpui::TouchPhase::Cancelled
                        )
                        && !bounds.contains(&e.position)
                    {
                        let _ = swipe.update(cx, |s, cx| s.swipe_space(e, w, cx));
                    }
                });
                let moving = owner.clone();
                window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture
                        && (held || e.pressed_button == Some(MouseButton::Left))
                    {
                        let _ = moving.update(cx, |s, cx| {
                            if s.side.resize.is_some() {
                                s.side.resize = (e.pressed_button == Some(MouseButton::Left))
                                    .then(|| e.position.x.clamp(px(MIN_WIDTH), px(MAX_WIDTH)));
                                cx.notify();
                            } else {
                                s.move_drag(e, cx);
                            }
                        });
                    }
                });
                window.on_mouse_event(move |e: &MouseUpEvent, phase, w, cx| {
                    if phase == DispatchPhase::Capture && e.button == MouseButton::Left {
                        let _ = owner.update(cx, |s, cx| {
                            if s.side.resize.take().is_some() {
                                if e.position.x < px(MIN_WIDTH) - space::s12() {
                                    s.toggle_sidebar(cx);
                                } else {
                                    s.set_width(e.position.x.clamp(px(MIN_WIDTH), px(MAX_WIDTH)));
                                }
                                cx.notify();
                            } else {
                                s.let_go_side(e.position, w, cx);
                            }
                        });
                    }
                });
            },
        )
        .absolute()
        .inset_0()
        .size_full()
    }

    pub(super) fn carrying(
        &mut self,
        model: &mut SidebarModel,
        window: &mut Window,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let drag = self.side.drag.as_ref().filter(|d| d.lifted)?;
        if let Some(preview) = drag.space.and_then(|id| self.space_preview(id)) {
            model.rows = preview.rows;
            model.space = preview.space;
            model.current = None;
        }
        if drag.ready
            && drag.space.is_none()
            && matches!(drag.from, Carry::Row { .. })
            && let Some(Target::Workspace(id, _)) = drag.over
            && let Some(row) = model
                .rows
                .iter_mut()
                .find(|row| row.key == RowKey::Workspace(id))
        {
            if self.workspace() != Some(id.into())
                && let Some(preview) = self.preview(id.into())
            {
                row.inside = preview
                    .outline
                    .iter()
                    .take(outline::SHORT)
                    .filter_map(|id| preview.cards.iter().find(|card| card.id == *id))
                    .enumerate()
                    .map(|(i, card)| {
                        let mut child = self.card_row(card);
                        child.key = RowKey::Item(OutlineKey::Slot(i as u8 + 3));
                        child
                    })
                    .collect();
            }
            if !row.inside.is_empty() {
                row.arrow = Some(true);
            }
        }
        let list = &self.side.list;
        let bounds = list.bounds();
        if bounds.contains(&drag.at) {
            let offset = list.offset();
            let step = size::sidebar_row();
            let speed = ((bounds.top() + step - drag.at.y).max(px(0.))
                - (drag.at.y - bounds.bottom() + step).max(px(0.)))
                / 3.;
            let y = (offset.y + speed).clamp(-list.max_offset().y, px(0.));
            if y != offset.y {
                list.set_offset(point(px(0.), y));
                window.request_animation_frame();
            }
        }
        let outside = drag.at.x > self.side_width();
        let look = cx.look();
        let (name, lead) = match drag.from {
            Carry::Row { id, .. } => {
                let row = self.card_row(self.card(id.into())?);
                (row.name, row.lead)
            }
            Carry::Workspace(id) => {
                let row = model
                    .rows
                    .iter_mut()
                    .find(|r| r.key == RowKey::Workspace(id))?;
                if row.arrow.is_some() {
                    row.arrow = Some(false)
                }
                (row.name.clone(), row.lead.clone())
            }
            Carry::App(id) => {
                let app = model.apps.iter().find(|a| a.key == id)?;
                let lead = match &app.icon {
                    AppIcon::Picture { light, dark } => {
                        Lead::Picture(if look.is_dark() { dark } else { light }.clone())
                    }
                    AppIcon::Sign(sign) => Lead::Sign(*sign),
                    AppIcon::Letter(name) => Lead::Letter(name.clone()),
                };
                (app.name.clone(), lead)
            }
            Carry::Task(_) => return None,
        };
        let count = drag.cards.len();
        let mut piece = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(space::s8())
            .px(space::s12())
            .h(size::sidebar_row())
            .max_w(size::sidebar())
            .step(text::label())
            .text_color(look.ink.primary)
            .child(lead.draw(look.ink.secondary, &look))
            .child(div().min_w_0().one_line().child(name))
            .children((count > 1).then(|| {
                zephium_ui::parts::Badge::new(count.to_string(), zephium_ui::parts::Tone::Plain)
            }));
        let mut position = drag.at + point(space::s8(), space::s8());
        if outside
            && self.place == Place::Canvas
            && self.places.open.is_none()
            && let Carry::Row { id, .. } = drag.from
            && let Some(card) = self.card(id.into())
            && self
                .board
                .borrow()
                .faces
                .get(&card.id)
                .is_some_and(|face| !matches!(face.kind, crate::shell::board::Kind::Task(..)))
        {
            let board = self.board.clone();
            let id = card.id;
            let width = px(f32::from(card.bounds.width));
            let height = px(f32::from(card.bounds.height));
            let scale = self
                .canvas
                .read(cx)
                .camera()
                .zoom()
                .min(size::peek() / width.max(height));
            position = drag.at - point(width * (scale / 2.), height * (scale / 2.));
            piece = div()
                .relative()
                .w(width * scale)
                .h(height * scale)
                .child(
                    gpui::canvas(
                        |_, _, _| (),
                        move |at, _, w, cx| board.borrow().lifted(id, at, scale, w, cx),
                    )
                    .size_full(),
                )
                .children((count > 1).then(|| {
                    div()
                        .absolute()
                        .right_0()
                        .top_0()
                        .child(zephium_ui::parts::Badge::new(
                            count.to_string(),
                            zephium_ui::parts::Tone::Plain,
                        ))
                }));
        }
        let mut held = div().relative();
        if count > 1 {
            held = held.child(
                div()
                    .absolute()
                    .inset_0()
                    .top(space::s4())
                    .left(space::s4())
                    .rounded(radius::groove())
                    .bg(look.tone.raised)
                    .shadow(look.shadow(Depth::Overlay)),
            );
        }
        let held = held.child(
            piece
                .rounded(radius::groove())
                .bg(look.tone.overlay)
                .shadow(look.shadow(Depth::Overlay)),
        );
        let mut overlay = div().absolute().inset_0();
        if outside
            && let [id] = drag.cards.as_slice()
            && let Some(r) = self.split_hint(*id, drag.at)
        {
            overlay = overlay.child(
                div()
                    .absolute()
                    .left(r.left())
                    .top(r.top())
                    .w(r.size.width)
                    .h(r.size.height)
                    .rounded(radius::well())
                    .bg(look.fill.quiet_on),
            );
        }
        if drag.ready {
            match drag.over {
                Some(Target::Workspace(id, _))
                    if !matches!(drag.from, Carry::Row { .. })
                        && drag.space.is_none()
                        && self.workspace() != Some(id.into()) =>
                {
                    overlay = overlay.child(
                        gpui::anchored()
                            .snap_to_window()
                            .position(point(self.side_width(), drag.at.y))
                            .child(quick_look(&self.peek(id.into()), cx)),
                    );
                }
                _ => {}
            }
        }
        Some(
            gpui::deferred(
                overlay.child(
                    gpui::anchored()
                        .snap_to_window()
                        .position(position)
                        .child(held),
                ),
            )
            .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use m::CanvasBounds as _;

    #[test]
    fn tile_drops_copy_only_onto_the_canvas() -> anyhow::Result<()> {
        crate::shell::bench::run(|b| {
            b.settle(|_| true, |s| s.island_bounds.is_some())?;
            let apps = b.read(|s| s.store.state.places.apps.clone());
            let tile = &apps[1];
            let world = b.update(|s, w, cx| {
                let well = s.well();
                let field = s.field_bounds.center();
                let island = s.island_bounds.unwrap().center();
                let outside = point(w.viewport_size().width, well.center().y);
                let spot = well.center() + point(size::row(), size::row());
                for at in [outside, field, island, spot] {
                    s.pickup(
                        Carry::App(u128::from_be_bytes(tile.id.bytes())),
                        point(px(0.), px(0.)),
                    );
                    s.move_drag(
                        &MouseMoveEvent {
                            position: at,
                            pressed_button: Some(MouseButton::Left),
                            ..Default::default()
                        },
                        cx,
                    );
                    assert!(s.side.drag.as_ref().unwrap().lifted);
                    s.let_go_side(at, w, cx);
                }
                s.drop_world(spot, cx)
            })?;
            b.settle(
                |s| s.store.state.places.apps == apps,
                |s| !s.cards().is_empty(),
            )?;
            b.read(|s| {
                assert_eq!(s.cards().len(), 1);
                let card = &s.cards()[0];
                assert!(matches!(card.kind, CardKind::Page(_)));
                assert_eq!(s.store.address(card.id), Some(tile.url.as_str()));
                let delta = card.bounds.rect().center() - world;
                assert!(delta.x.abs() <= 1. && delta.y.abs() <= 1.);
            });
            b.update(Shell::undo)?;
            b.settle(
                |s| s.store.state.places.apps == apps,
                |s| s.cards().is_empty(),
            )
        })
    }

    #[test]
    fn delete_and_menu_restore_the_tile_in_place_on_undo() -> anyhow::Result<()> {
        crate::shell::bench::run(|b| {
            b.settle(|_| true, |s| s.side.laid_out)?;
            let apps = b.read(|s| s.store.state.places.apps.clone());
            let mut remaining = apps.clone();
            let tile = remaining.remove(1);
            for menu in [false, true] {
                b.update(|s, w, cx| {
                    if menu {
                        s.open_menu(Subject::App(tile.id), s.well().center(), w, cx);
                    } else {
                        s.side.focus.focus(w, cx);
                        // Sidebar, profile, space, new workspace, then two tiles.
                        for _ in 0..6 {
                            w.focus_next(cx);
                        }
                    }
                })?;
                let keys: &[&str] = if menu { &["end", "enter"] } else { &["delete"] };
                for key in keys {
                    let key = gpui::Keystroke::parse(key)?;
                    b.cx.update_window(b.window, |_, w, cx| {
                        w.draw(cx).clear(cx);
                        w.dispatch_keystroke(key, cx)
                    })?;
                }
                b.settle(|_| true, |s| s.store.state.places.apps.len() < apps.len())?;
                assert_eq!(b.read(|s| s.store.state.places.apps.clone()), remaining);
                b.update(Shell::undo)?;
                b.settle(|_| true, |s| s.store.state.places.apps == apps)?;
            }
            Ok(())
        })
    }
}
