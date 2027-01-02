use super::*;
use gpui::{
    canvas, div, fill, point, prelude::*, px, quad, size, AnyElement, Bounds, ContentMask,
    PathBuilder, Pixels, Render, Role, StyleRefinement,
};

pub(super) fn logical(p: gpui::Point<Pixels>) -> Point {
    Point::new(p.x.into(), p.y.into())
}
fn pixels(p: Point) -> gpui::Point<Pixels> {
    point(px(p.x), px(p.y))
}
fn bounds(r: Rect) -> Bounds<Pixels> {
    Bounds::new(pixels(r.origin), size(px(r.size.x), px(r.size.y)))
}
fn rect(b: Bounds<Pixels>) -> Rect {
    Rect {
        origin: logical(b.origin),
        size: Point::new(b.size.width.into(), b.size.height.into()),
    }
}

pub(super) struct Prepared {
    frame: CardFrame,
    view: Option<AnyElement>,
    over: Option<AnyElement>,
    /// Lies over its page and has the pointer in its place.
    guard: Option<AnyElement>,
}

fn join(a: Rect, b: Rect) -> Rect {
    let (x, y) = (a.origin.x.min(b.origin.x), a.origin.y.min(b.origin.y));
    let (right, bottom) = (a.end().x.max(b.end().x), a.end().y.max(b.end().y));
    Rect::new(x, y, right - x, bottom - y)
}

fn line(a: Point, b: Point, color: Hsla, window: &mut Window) {
    if a.x == b.x || a.y == b.y {
        let span = Rect::between(a, b);
        let margin = if a.x == b.x {
            Point::new(0.75, 0.)
        } else {
            Point::new(0., 0.75)
        };
        window.paint_quad(fill(bounds(span.expand(margin)), color));
        return;
    }
    let mut path = PathBuilder::stroke(px(1.5));
    path.move_to(pixels(a));
    path.line_to(pixels(b));
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

fn text_size(base: f32, zoom: f32) -> f32 {
    ((base * zoom).clamp(6., 128.) * 32.).round() / 32.
}

impl Canvas {
    fn prepare(
        &mut self,
        area: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Prepared> {
        self.viewport = rect(area);
        self.publish(cx);
        // Both are asked, so both forget what has come to rest.
        let (slides, lifts) = (self.settle_moves(), self.settle_lifts());
        if slides || lifts {
            window.request_animation_frame();
        }
        let clip = area.intersect(&window.content_mask().bounds);
        let zoom = self.camera.zoom();
        let world = Rect {
            origin: self.camera.world(rect(clip).origin, self.viewport),
            size: rect(clip).size.scaled(zoom.recip()),
        };
        let opened = self.entered();
        let visible = self.culling.update(&self.scene.cards, world, zoom);
        let mut changed = false;
        if let Some(id) = opened {
            let ids = visible
                .iter()
                .copied()
                .filter(|v| *v != id && self.progress < 1.)
                .chain([id]);
            if ids.clone().ne(self.visible.iter().copied()) {
                self.visible.clear();
                self.visible.extend(ids);
                changed = true;
            }
            self.culling.near.insert(id);
        } else if visible != self.visible {
            self.visible.clear();
            self.visible.extend_from_slice(visible);
            changed = true;
        }
        if changed {
            cx.emit(Visible(self.visible.clone()));
        }
        let visible = &self.visible;
        self.views.retain(|id, _| self.culling.near.contains(id));
        self.from = model::rows::Distance::at(zoom, self.from);
        for (id, held) in &mut self.things {
            if !self.culling.near.contains(id) {
                held.away(cx);
            }
        }
        let detail = |id| {
            if Some(id) == opened {
                Detail::Full
            } else {
                self.culling.detail
            }
        };
        let request = |&id: &Id| Some((self.cards.image(id)?, detail(id)));
        let mut requests: Vec<_> = visible.iter().filter_map(request).collect();
        let visible_count = requests.len();
        if self.progress < 1. {
            let onscreen: std::collections::HashSet<_> =
                requests.iter().map(|(image, _)| image.key).collect();
            requests.extend(
                self.culling
                    .near
                    .iter()
                    .filter_map(request)
                    .filter(|(image, _)| !onscreen.contains(&image.key)),
            );
        }
        self.images.sync(requests, visible_count, cx);
        let mut pages = std::mem::take(&mut self.placements);
        let mut prepared = std::mem::take(&mut self.prepared);
        prepared.reserve(visible.len());
        self.stills.clear();
        // What is in the hand goes over everything it is carried across.
        let held: Vec<Id> = match self.lifts.is_empty() {
            true => Vec::new(),
            false => {
                let held = visible.iter().filter(|id| self.lifts.contains_key(id));
                held.copied().collect()
            }
        };
        let rest = visible.iter().copied().filter(|id| !held.contains(id));
        for id in rest.chain(held.iter().copied()) {
            let Some(card) = self.shown(id) else {
                continue;
            };
            let mut projected = self.camera.project(card, self.viewport);
            let mut scale = zoom;
            if Some(id) == opened {
                projected.origin = projected.origin.lerp(self.viewport.origin, self.progress);
                projected.size = projected.size.lerp(self.viewport.size, self.progress);
                scale = zoom + (1. - zoom) * self.progress;
            }
            if !projected.overlaps(rect(clip)) {
                continue;
            }
            let detail = detail(id);
            let text = (detail != Detail::Far).then(|| text_size(self.style.text_size, scale));
            let frame = CardFrame {
                id,
                bounds: projected,
                detail,
                scale,
                text_size: text,
                pixel: 1. / window.scale_factor(),
                selected: self.selection.ids.contains(&id),
                focused: self.selection.focus == Some(id),
                over: self.over.is_some_and(|(over, _)| over == id),
                lift: self.lift(id),
                entered: Some(id) == opened && self.progress == 1.,
                opening: if Some(id) == opened {
                    self.progress
                } else {
                    0.
                },
                image: self
                    .cards
                    .image(id)
                    .and_then(|image| self.images.get(image.key, detail)),
            };
            let b = bounds(projected);
            if let Some(slot) = self.cards.page(&frame)
                && slot.valid()
            {
                let visible = rect(bounds(slot).intersect(&b).intersect(&clip));
                if visible.size.x > 0. && visible.size.y > 0. {
                    pages.push(PagePlacement {
                        id,
                        bounds: slot,
                        clip: visible,
                        scale,
                        display_scale: window.scale_factor(),
                        moving: self.travel.is_some() || self.manipulating(),
                        destination: self.travel.map(|travel| {
                            let camera = travel.to().camera;
                            (camera.project(card, self.viewport), camera.zoom())
                        }),
                        order: prepared.len(),
                    });
                }
            } else if self.travel.is_none()
                && let Some(slot) = self.cards.still(&frame)
            {
                self.stills.push((id, slot));
            }
            let own = self.things.get_mut(&id).map(|held| {
                let seen = stands::Seen {
                    from: self.from,
                    zoom: scale,
                    near: true,
                    chosen: frame.selected,
                };
                held.view(seen, cx)
            });
            let view = if own.is_some() {
                own.filter(|_| self.from != model::rows::Distance::Cover)
            } else if detail != Detail::Full {
                None
            } else if let Some(view) = self.views.get(&id) {
                Some(view.clone())
            } else {
                let view = self.cards.full(id, window, cx);
                if let Some(v) = &view {
                    self.views.insert(id, v.clone());
                }
                view
            };
            let view = if view.is_some() || window.is_a11y_active() {
                let mut element = div()
                    .id({
                        let mut key = [0; 20];
                        key[..4].copy_from_slice(b"card");
                        key[4..].copy_from_slice(&id.to_be_bytes());
                        gpui::ElementId::OpaqueId(key)
                    })
                    .role(Role::ListBoxOption)
                    .aria_label(self.cards.label(id))
                    .aria_selected(frame.selected)
                    .when(self.selection.focus == Some(id), |e| {
                        e.aria_active_descendant()
                    })
                    .w(b.size.width)
                    .h(b.size.height)
                    .text_size(px(text.unwrap_or(self.style.text_size)))
                    .when_some(view, |element, view| {
                        element.child(view.cached(StyleRefinement::default().size_full()))
                    })
                    .into_any_element();
                window.with_content_mask(Some(ContentMask { bounds: b }), |window| {
                    element.prepaint_as_root(b.origin, b.size.into(), window, cx);
                });
                Some(element)
            } else {
                None
            };
            let over = self.cards.over(&frame, cx).map(|mut over| {
                over.prepaint_as_root(b.origin, b.size.into(), window, cx);
                over
            });
            prepared.push(Prepared {
                frame,
                view,
                over,
                guard: None,
            });
        }
        self.cards.pages(&pages, self.manipulating(), window, cx);
        if self.opened.is_none() {
            for page in &pages {
                let at = bounds(page.clip);
                let rests = !page.moving && !self.moves_by_hand();
                let mut guard = if rests && self.cards.interactive(page.id) {
                    self.page_input(page.id, cx)
                } else {
                    self.guard(rests.then_some((page.id, page.bounds)), cx)
                };
                guard.prepaint_as_root(at.origin, at.size.into(), window, cx);
                prepared[page.order].guard = Some(guard);
            }
        }
        pages.clear();
        self.placements = pages;
        prepared
    }

    fn paint(
        &mut self,
        area: Bounds<Pixels>,
        mut prepared: Vec<Prepared>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let origin = self.camera.screen(Point::new(0., 0.), self.viewport);
        let zoom = self.camera.zoom();
        let own = !self.cards.ground(area, origin, zoom, window, cx);
        if own {
            window.paint_quad(fill(area, self.style.ground));
        }
        let project = |r| self.camera.project(r, self.viewport);
        if let Some(color) = self.style.grid.filter(|_| own) {
            self.paint_grid(area, color, window);
        }
        if self.progress < 1. {
            for shape in &self.scene.shapes {
                let at = project(self.shown_shape(shape));
                self.cards.group(shape, at, zoom, window, cx);
            }
            let end = |id: Id| {
                let other = || self.scene.others.iter().find(|(other, _)| *other == id);
                self.shown(id).or_else(|| Some(other()?.1))
            };
            for &(a, b) in &self.scene.connections {
                if let (Some(a), Some(b)) = (end(a), end(b)) {
                    let (a, b) = (project(a), project(b));
                    if join(a, b).overlaps(self.viewport) {
                        self.cards.link(a, b, window, cx);
                    }
                }
            }
        }
        for Prepared {
            frame,
            view,
            over,
            guard,
        } in prepared.drain(..)
        {
            let b = bounds(frame.bounds);
            self.cards.paint(&frame, window, cx);
            if let Some(mut view) = view {
                window.with_content_mask(Some(ContentMask { bounds: b }), |window| {
                    view.paint(window, cx);
                });
            }
            for mut layer in guard.into_iter().chain(over) {
                layer.paint(window, cx);
            }
        }
        // Keep only the allocation. Elements belong to this frame.
        self.prepared = prepared;
        if let Some(gesture) = &self.gesture {
            match &gesture.kind {
                input::Kind::Marquee(_) => window.paint_quad(quad(
                    bounds(Rect::between(
                        self.camera.screen(gesture.from, self.viewport),
                        gesture.at,
                    )),
                    px(3.),
                    self.style.selection.opacity(0.08),
                    px(1.),
                    self.style.selection.opacity(0.6),
                    Default::default(),
                )),
                input::Kind::Connect(id) => {
                    if let Some(r) = self.scene.cards.rect(*id) {
                        line(
                            project(r).center(),
                            gesture.at,
                            self.style.selection,
                            window,
                        );
                    }
                }
                _ => {}
            }
        }
        self.capture(window, cx);
    }
}

impl Canvas {
    // Native surfaces skip bubbling. Observe the press in capture and leave
    // it to the native view unless it completes an entry double click.
    // Once inside, further double clicks belong to text selection.
    fn page_input(&self, id: Id, cx: &mut Context<Self>) -> AnyElement {
        div()
            .size_full()
            .capture_any_mouse_down(cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
                if e.button != gpui::MouseButton::Left {
                    this.first_press = None;
                    return;
                }
                if e.click_count == 2 && this.first_press.take() == Some(id) {
                    cx.stop_propagation();
                    cx.emit(Intent::Open(id));
                } else if !this.cards.in_use(id) {
                    this.first_press = Some(id);
                    this.selection.select(id, false);
                    this.touched = true;
                    cx.emit(Intent::UsePage(id));
                    cx.notify();
                } else {
                    this.first_press = None;
                }
            }))
            // A pinch over a page on the canvas is the canvas's.
            .on_pinch(cx.listener(Self::pinch))
            .relative()
            .child(self.before_page(id, cx))
            .into_any_element()
    }

    /// Hears of the wheel and the pointer over a page before the page does,
    /// which has them for itself otherwise. A page is scrolled once somebody
    /// has clicked into it. Before, the canvas goes on under the fingers,
    /// whatever comes to lie there.
    fn before_page(&self, id: Id, cx: &mut Context<Self>) -> impl IntoElement {
        let (wheel, pointer) = (cx.weak_entity(), cx.weak_entity());
        gpui::canvas(
            |at, window, _| window.insert_hitbox(at, gpui::HitboxBehavior::Normal),
            move |_, hitbox, window, _| {
                let over = hitbox.clone();
                window.on_mouse_event(move |e: &gpui::ScrollEvent, phase, window, cx| {
                    if phase != gpui::DispatchPhase::Capture || !over.should_handle_scroll(window) {
                        return;
                    }
                    let _ = wheel.update(cx, |this, cx| {
                        if this.fingers || !this.cards.in_use(id) {
                            this.scroll(e, window, cx);
                            return;
                        }
                        // The page's own. Nothing behind it takes it.
                        this.passes = true;
                        this.cards.passes_wheel();
                        cx.defer_in(window, |this, _, _| this.passes = false);
                    });
                });
                window.on_mouse_event(move |e: &gpui::MouseMoveEvent, phase, window, cx| {
                    if phase == gpui::DispatchPhase::Capture && hitbox.is_hovered(window) {
                        let _ = pointer.update(cx, |this, cx| this.point(e, window, cx));
                    }
                });
            },
        )
        .absolute()
        .inset_0()
        .size_full()
    }

    fn guard(&self, page: Option<(Id, Rect)>, cx: &mut Context<Self>) -> AnyElement {
        div()
            .id("guard")
            .size_full()
            .occlude()
            .on_scroll(cx.listener(Self::scroll))
            .on_pinch(cx.listener(Self::pinch))
            .on_mouse_move(cx.listener(Self::point))
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(move |this, e, window, cx| {
                    this.down(e, window, cx);
                    if let Some((id, page)) = page {
                        this.press_page(id, page, e);
                    }
                }),
            )
            .on_mouse_down(gpui::MouseButton::Middle, cx.listener(Self::down))
            .when_some(self.hand_shape(), |el, shape| el.cursor(shape))
            .into_any_element()
    }

    /// How the pointer looks while the canvas is moved by hand.
    fn hand_shape(&self) -> Option<gpui::CursorStyle> {
        match &self.gesture {
            Some(gesture) if matches!(gesture.kind, input::Kind::Pan(_)) => {
                Some(gpui::CursorStyle::ClosedHand)
            }
            _ => self.moves_by_hand().then_some(gpui::CursorStyle::OpenHand),
        }
    }

    /// Dots every 24 world pixels, thinned by powers of two as the view zooms out.
    fn paint_grid(&self, area: Bounds<Pixels>, color: Hsla, window: &mut Window) {
        let zoom = self.camera.zoom();
        let mut step = 24.;
        while step * zoom < 14. {
            step *= 2.;
        }
        let origin = self.camera.screen(Point::default(), self.viewport) - self.viewport.origin;
        let pitch = step * zoom;
        let scale = window.scale_factor();
        let phase = [origin.x, origin.y].map(|p| p.rem_euclid(2. * pitch) * scale);
        let radius = (1.6 * zoom.sqrt()).clamp(1., 2.4) * scale / 2.;
        let detail = ((pitch - 14.) / 10.).clamp(0., 1.);
        window.paint_quad(fill(
            area,
            gpui::pattern_dots(color, pitch * scale, radius, phase, detail),
        ));
    }
}

impl Render for Canvas {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if (self.travel.is_some() || self.pushing()) && !self.tick_pending {
            self.tick_pending = true;
            let canvas = cx.weak_entity();
            window.on_next_frame(move |_, cx| {
                let _ = canvas.update(cx, |this, cx| {
                    this.tick_pending = false;
                    this.push_on(cx);
                    if this.travel.is_some() {
                        this.tick(cx);
                        cx.notify();
                    }
                });
            });
        }
        let prepare = cx.weak_entity();
        let paint = prepare.clone();
        let label = self
            .selection
            .focus
            .map(|id| self.cards.label(id))
            .unwrap_or_else(|| self.style.label.clone());
        div()
            .quantize_glyphs()
            .id("workspace-canvas")
            .size_full()
            .track_focus(&self.focus)
            .role(Role::ListBox)
            .aria_label(self.style.label.clone())
            .aria_value(label)
            .on_scroll(cx.listener(|this, e, window, cx| {
                if !this.passes {
                    this.scroll(e, window, cx);
                }
            }))
            .on_pinch(cx.listener(Self::pinch))
            .on_mouse_move(cx.listener(Self::point))
            .on_hover(cx.listener(Self::leave))
            .when(self.over.is_some_and(|(_, corner)| corner), |el| {
                el.cursor(gpui::CursorStyle::ResizeUpLeftDownRight)
            })
            .when_some(self.hand_shape(), |el, shape| el.cursor(shape))
            .on_mouse_down(gpui::MouseButton::Left, cx.listener(Self::down))
            .on_mouse_down(gpui::MouseButton::Middle, cx.listener(Self::down))
            .on_key_down(cx.listener(Self::key))
            .on_key_up(cx.listener(|this, event: &gpui::KeyUpEvent, _, cx| {
                if event.keystroke.key == "space" && this.space {
                    this.space = false;
                    cx.notify();
                }
            }))
            .child(
                canvas(
                    move |area, window, cx| {
                        prepare
                            .update(cx, |this, cx| {
                                let clip = Some(ContentMask { bounds: area });
                                let cards = window.with_content_mask(clip, |window| {
                                    this.prepare(area, window, cx)
                                });
                                let mut beside = this.cards.beside();
                                for layer in &mut beside {
                                    let space = window.viewport_size().into();
                                    layer.prepaint_as_root(
                                        gpui::Point::default(),
                                        space,
                                        window,
                                        cx,
                                    );
                                }
                                (cards, beside)
                            })
                            .ok()
                    },
                    move |area, prepared, window, cx| {
                        if let Some((cards, beside)) = prepared {
                            let _ = paint.update(cx, |this, cx| {
                                let clip = Some(ContentMask { bounds: area });
                                window.with_content_mask(clip, |window| {
                                    this.paint(area, cards, window, cx)
                                });
                                for mut layer in beside {
                                    layer.paint(window, cx);
                                }
                            });
                        }
                    },
                )
                .size_full(),
            )
    }
}
