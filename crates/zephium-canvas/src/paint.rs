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

struct Prepared {
    frame: CardFrame,
    view: Option<AnyElement>,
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

fn text_size(base: f32, zoom: f32, moving: bool) -> f32 {
    let size = (base * zoom).clamp(6., 128.);
    if moving {
        (size / 2.).round() * 2.
    } else {
        size
    }
}

impl Canvas {
    fn prepare(
        &mut self,
        area: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Prepared> {
        self.viewport = rect(area);
        self.tick(window, cx);
        if self.settle_moves() {
            window.request_animation_frame();
        }
        let clip = area.intersect(&window.content_mask().bounds);
        let zoom = self.camera.zoom();
        let world = Rect {
            origin: self.camera.world(rect(clip).origin, self.viewport),
            size: rect(clip).size.scaled(zoom.recip()),
        };
        let mut visible = self.culling.update(&self.scene.cards, world, zoom);
        let opened = self.entered();
        if let Some(id) = opened {
            visible.retain(|v| *v != id && self.progress < 1.);
            visible.push(id);
            self.culling.near.insert(id);
        }
        if visible != self.visible {
            self.visible.clone_from(&visible);
            cx.emit(Visible(visible.clone()));
        }
        self.views.retain(|id, _| self.culling.near.contains(id));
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
        let mut pages = Vec::new();
        let mut prepared = Vec::with_capacity(visible.len());
        for id in visible {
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
            let text = (detail != Detail::Far).then(|| {
                text_size(
                    self.style.text_size,
                    scale,
                    self.travel.is_some() || self.settle.is_some(),
                )
            });
            let frame = CardFrame {
                id,
                bounds: projected,
                detail,
                scale,
                text_size: text,
                selected: self.selection.ids.contains(&id),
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
                        order: prepared.len(),
                    });
                }
            }
            let view = if detail == Detail::Full || window.is_a11y_active() {
                let view = (detail == Detail::Full).then(|| {
                    self.views
                        .entry(id)
                        .or_insert_with(|| self.cards.full(id, window, cx))
                        .clone()
                });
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
            prepared.push(Prepared { frame, view });
        }
        self.cards.pages(&pages, window, cx);
        prepared
    }

    fn paint(
        &self,
        area: Bounds<Pixels>,
        prepared: Vec<Prepared>,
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
                let r = project(self.shown_shape(shape));
                if r.overlaps(self.viewport) {
                    window.paint_quad(quad(
                        bounds(r),
                        px(shape.radius * self.camera.zoom()),
                        shape.color,
                        0.,
                        shape.color,
                        Default::default(),
                    ));
                    if let Some((text, color)) = &shape.label
                        && r.size.x > 120.
                    {
                        label(text, color, r, self.camera.zoom(), window, cx);
                    }
                }
            }
            for &(a, b) in &self.scene.connections {
                if let (Some(a), Some(b)) = (self.scene.cards.rect(a), self.scene.cards.rect(b)) {
                    let (a, b) = (project(a).center(), project(b).center());
                    if Rect::between(a, b)
                        .expand(Point::new(1., 1.))
                        .overlaps(self.viewport)
                    {
                        line(a, b, self.style.connection, window);
                    }
                }
            }
        }
        for Prepared { frame, view } in prepared {
            let b = bounds(frame.bounds);
            window.with_content_mask(Some(ContentMask { bounds: b }), |window| {
                self.cards.paint(&frame, window, cx);
                if let Some(mut view) = view {
                    view.paint(window, cx);
                }
            });
            if frame.opening == 0. && (frame.selected || self.selection.focus == Some(frame.id)) {
                let r = self.style.radius * frame.scale;
                let ring = if frame.selected { 1.5 } else { 1. };
                if frame.selected {
                    // A soft halo of the selection colour around the ring.
                    window.paint_quad(quad(
                        bounds(frame.bounds.expand(Point::new(ring + 4., ring + 4.))),
                        px(r + ring + 4.),
                        gpui::transparent_black(),
                        px(3.5),
                        self.style.selection.opacity(0.16),
                        Default::default(),
                    ));
                }
                window.paint_quad(quad(
                    bounds(frame.bounds.expand(Point::new(ring + 1., ring + 1.))),
                    px(r + ring + 1.),
                    gpui::transparent_black(),
                    px(ring),
                    self.style
                        .selection
                        .opacity(if frame.selected { 0.9 } else { 0.45 }),
                    Default::default(),
                ));
                if frame.selected && self.selection.ids.len() == 1 {
                    let end = frame.bounds.end();
                    let knob = Rect::new(end.x - 4., end.y - 4., 8., 8.);
                    window.paint_quad(quad(
                        bounds(knob),
                        px(4.),
                        gpui::white(),
                        px(1.5),
                        self.style.selection,
                        Default::default(),
                    ));
                }
            }
        }
        if let Some(gesture) = &self.gesture {
            match &gesture.kind {
                input::Kind::Marquee(_) => window.paint_quad(quad(
                    bounds(Rect::between(gesture.start, gesture.at)),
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
    /// Dots every 24 world pixels, thinned by powers of two as the view zooms out.
    fn paint_grid(&self, area: Bounds<Pixels>, color: Hsla, window: &mut Window) {
        let zoom = self.camera.zoom();
        let mut step = 24.;
        while step * zoom < 14. {
            step *= 2.;
        }
        let world = self.camera.visible(self.viewport);
        let side = (1.6 * zoom.sqrt()).clamp(1., 2.4);
        let start_x = (world.origin.x / step).floor() as i64;
        let start_y = (world.origin.y / step).floor() as i64;
        let end_x = (world.end().x / step).ceil() as i64;
        let end_y = (world.end().y / step).ceil() as i64;
        if (end_x - start_x) * (end_y - start_y) > 20_000 {
            return;
        }
        for gy in start_y..=end_y {
            for gx in start_x..=end_x {
                let p = self.camera.screen(
                    Point::new(gx as f32 * step, gy as f32 * step),
                    self.viewport,
                );
                let dot = Bounds::new(
                    point(px(p.x - side / 2.), px(p.y - side / 2.)),
                    size(px(side), px(side)),
                );
                if area.intersects(&dot) {
                    window.paint_quad(quad(dot, px(side), color, 0., color, Default::default()));
                }
            }
        }
    }
}

impl Render for Canvas {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let prepare = cx.weak_entity();
        let paint = prepare.clone();
        let label = self
            .selection
            .focus
            .map(|id| self.cards.label(id))
            .unwrap_or_else(|| self.style.label.clone());
        div()
            .id("workspace-canvas")
            .size_full()
            .overflow_hidden()
            .track_focus(&self.focus)
            .role(Role::ListBox)
            .aria_label(self.style.label.clone())
            .aria_value(label)
            .on_scroll(cx.listener(Self::scroll))
            .on_pinch(cx.listener(Self::pinch))
            .on_mouse_down(gpui::MouseButton::Left, cx.listener(Self::down))
            .on_mouse_down(gpui::MouseButton::Middle, cx.listener(Self::down))
            .on_key_down(cx.listener(Self::key))
            .on_key_up(cx.listener(|this, event: &gpui::KeyUpEvent, _, _| {
                if event.keystroke.key == "space" {
                    this.space = false;
                }
            }))
            .child(
                canvas(
                    move |area, window, cx| {
                        prepare
                            .update(cx, |this, cx| this.prepare(area, window, cx))
                            .ok()
                    },
                    move |area, prepared, window, cx| {
                        if let Some(cards) = prepared {
                            let _ =
                                paint.update(cx, |this, cx| this.paint(area, cards, window, cx));
                        }
                    },
                )
                .size_full(),
            )
    }
}

/// A group's name above its tray, the same size at every zoom, cut to the
/// tray's width.
fn label(
    text: &gpui::SharedString,
    color: &Hsla,
    r: Rect,
    zoom: f32,
    window: &mut Window,
    cx: &mut gpui::App,
) {
    let mut f = window.text_style().font();
    f.weight = gpui::FontWeight::SEMIBOLD;
    // The name keeps to the room between groups as the view draws back.
    let k = zoom.clamp(0.55, 1.);
    let size = px(13.5 * k.sqrt());
    let runs = [gpui::TextRun {
        len: text.len(),
        font: f.clone(),
        color: *color,
        background_color: None,
        underline: None,
        strikethrough: None,
    }];
    let room = px((r.size.x - 16.).max(0.));
    let mut wrapper = cx.text_system().line_wrapper(f, size);
    let (cut, runs) =
        wrapper.truncate_line(text.clone(), room, "…", &runs, gpui::TruncateFrom::End);
    let shaped = window.text_system().shape_line(cut, size, &runs, None);
    let at = gpui::point(px(r.origin.x + 10.), px(r.origin.y - 8. - 19. * k));
    let _ = shaped.paint(at, px(16.), gpui::TextAlign::Left, None, window, cx);
}
