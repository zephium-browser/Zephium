//! Drawing the shell: sidebar, content, top bar, field and switcher.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    canvas, div, px, AnyElement, Context, ExternalPaths, InteractiveElement, IntoElement,
    ModifiersChangedEvent, MouseButton, ParentElement, Render, StatefulInteractiveElement, Styled,
    Window,
};
use zephium_ui::parts::{ground, Menu};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{self, size, ActiveLook as _};

use super::actions::*;
use super::captions::captions;
use super::menu::Subject;
use super::side::keys;
use super::{head, Chrome, Command, Place, Shell};
use crate::model::{Ask, CardId, CardKind, Origin, ResourceId};

/// Below this width the sidebar steps aside for the canvas.
const NARROW: f32 = 880.;

impl Shell {
    pub(super) fn opening_page(
        &self,
        window: &Window,
    ) -> Option<(CardId, gpui::Bounds<gpui::Pixels>)> {
        let id = self.place.card()?;
        if !matches!(self.card(id)?.kind, CardKind::Page(_)) {
            return None;
        }
        let mut at = self.settled_well();
        if self.front.beside.is_some() {
            at.size.width = self.first_settled(at.size.width);
        }
        Some((id, super::board::open_pane(at, window)))
    }

    /// Everything in the window, from the back to the front.
    fn parts(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        self.follow_tools(cx);
        let now = cx.background_executor().now();
        // The sidebar and the canvas's own side are one movement.
        let mut moving = self.tools.kept.step(now);
        moving |= self.tools.out.step(now);
        moving |= self.tools.aside.step(now);
        moving |= self.tools.step_width(now);
        for spring in [&mut self.dock, &mut self.top] {
            moving |= spring.step(now);
        }
        let reduce = self.reduce();
        moving |= self.island.step(now, reduce);
        if moving {
            let side = self.side.layer.entity_id();
            window.on_next_frame(move |_, cx| cx.notify(side));
            window.request_animation_frame();
        }
        self.tools.corner = self.corner(window);
        #[cfg(windows)]
        {
            self.tools.fullscreen = window.is_fullscreen();
        }
        let look = cx.look();
        let whole = window.viewport_size();
        let vw = f32::from(whole.width);
        let size = (vw, f32::from(whole.height));
        let resized = std::mem::replace(&mut self.size, size) != size;
        // A narrow window gives the canvas the room; the sidebar comes back
        // when the window widens, unless the person moved it themselves.
        let narrow = whole.width < px(NARROW) + self.asks_width();
        if narrow != self.narrow {
            self.narrow = narrow;
            if narrow && self.keeps_card() {
                self.keep_card(false, cx);
                self.side_aside = true;
            } else if !narrow && self.side_aside {
                self.keep_card(true, cx);
                self.side_aside = false;
            }
            window.request_animation_frame();
        }
        let room = self.room();
        if self.search.read(cx).room != room {
            let shell = cx.weak_entity();
            cx.defer(move |cx| {
                let _ = shell.update(cx, |this, cx| {
                    for stander in &this.searches {
                        stander.layer.update(cx, |l, cx| l.set_room(room, cx));
                    }
                    this.rest_again(true, cx);
                });
            });
        }
        self.hold_sides(resized, cx);
        let well = self.well();
        let (cw, ch) = (f32::from(well.size.width), f32::from(well.size.height));
        let settled_well = self.settled_well();
        let (seen, cut) = (self.seen(), self.cut_corners());
        {
            let mut b = self.board.borrow_mut();
            b.seen.at = seen;
            b.seen.cut = [cut.0.is_some(), cut.1.is_some()];
            b.doc_width = f32::from(settled_well.size.width).max(320.);
            b.center = well.center();
        }
        let bar = f32::from(head::bar());
        self.follow_sides(window, cx);
        if self.move_sides(cx.background_executor().now()) {
            window.request_animation_frame();
        }
        self.follow_page(cx);
        self.find_spot();
        self.keep_aside(window, cx);
        let drawn = self.render_field(well, self.beside(), window, cx);
        let mut overlays = Vec::new();
        let head = self.render_head(well, (drawn.covers, drawn.closed), cx);
        let caption = (self.chrome == Chrome::Windows).then(|| captions(window, cx));
        let switcher = self.render_switcher(well.size.width, window, cx);
        let placed = self.places.open.is_some();
        let question = (self.top.value() > 0.99 && !placed)
            .then(|| self.render_question(cw, bar, cx))
            .flatten()
            .map(|(el, b)| {
                overlays.push(b);
                el
            });
        let grab = self.render_grab(cw, ch, bar, cx).map(|(el, cuts)| {
            overlays.extend(cuts);
            el
        });
        let recorder = self
            .render_recorder(cw, if self.place == Place::Canvas { 0. } else { bar }, cx)
            .map(|(el, b)| {
                overlays.push(b);
                el
            });
        let mut tools = self.canvas_tools(well.size, cx);
        let capsule = self.render_capsule(well.size, self.seen_in_well(), &mut tools, window, cx);
        self.capsule.bounds = capsule.as_ref().map(|(_, b)| *b + well.origin);
        // What has grown out of the tools is one with them.
        let has_grown = tools.is_none() && self.island.at.get().is_some();
        let alone = self.island.at.get().map(|at| at + well.origin);
        self.island_bounds = if has_grown {
            self.capsule.bounds
        } else {
            alone
        };
        let island = tools.map(|(el, b)| {
            overlays.push(b);
            self.draw_tools((el, b), cx)
        });
        let capsule = capsule.map(|(el, b)| {
            overlays.push(b);
            el
        });
        let review = self.render_review(cw, ch, window, cx).map(|(el, b)| {
            overlays.push(b);
            el
        });
        let foot = self.island_bounds.map(|b| well.bottom() - b.top());
        let notices = self.render_notices(cw, ch, foot, cx).map(|(el, b)| {
            overlays.push(b);
            el
        });
        let settled = self.top.value() > 0.99 && !placed;
        let sides = if placed {
            Vec::new()
        } else {
            self.sides(cw, ch)
        };
        {
            let mut board = self.board.borrow_mut();
            let was = (board.beside, board.first_laid);
            let tiles: Vec<_> = sides
                .iter()
                .filter(|_| self.tiled())
                .map(|(id, at)| super::board::Beside {
                    id: *id,
                    at: *at + well.origin,
                    seen: (*at + well.origin).intersect(&well),
                })
                .collect();
            // The page of an agent whose work is open in full.
            let staged = self.session_layer.read(cx).staged();
            let staged = staged.filter(|_| self.place == Place::Canvas && !placed);
            if let Some((id, _)) = staged {
                self.tell_stage(id, cx);
            }
            // One that failed gives its place to what is said about that.
            let fails = |id| self.page_state(id).is_some_and(|p| p.failed);
            let staged = staged.filter(|(id, _)| !fails(*id));
            board.staged = staged.is_some();
            let tiles = match staged {
                Some((id, at)) => vec![super::board::Beside { id, at, seen: at }],
                None => tiles,
            };
            let slides = self.tools.kept.moving() || self.tools.aside.moving();
            // Elsewhere a page keeps its layout until everything lies still.
            let ahead: Vec<_> = if slides && cfg!(target_os = "macos") {
                let last = self.sides(settled_well.size.width.into(), ch).into_iter();
                last.map(|(id, at)| (id, at + settled_well.origin))
                    .collect()
            } else {
                Vec::new()
            };
            let resizing = slides && ahead.is_empty()
                || self.front.beside.as_ref().is_some_and(|b| b.held.is_some());
            let ended = {
                let mut pages = self.pages.borrow_mut();
                pages.room = self.widest_well();
                let was = std::mem::replace(&mut pages.resizing, resizing)
                    || !std::mem::replace(&mut pages.ahead, ahead).is_empty();
                was && !resizing && !slides
            };
            let changed = ended || tiles != board.tiles;
            board.tiles = tiles;
            board.beside =
                sides
                    .get(1)
                    .filter(|_| !self.tiled())
                    .map(|(id, at)| super::board::Beside {
                        id: *id,
                        at: *at + well.origin,
                        seen: (*at + well.origin).intersect(&well),
                    });
            board.first_laid = self.first_laid(well.size.width);
            board.opening = match self.place {
                Place::Opening(_) => self.opening_page(window),
                Place::Open(_) if board.first_laid.is_some() => self.opening_page(window),
                _ => None,
            };
            if board.first_laid.is_none() && (changed || was != (board.beside, None)) {
                // The canvas paints both pages, and at rest is drawn again
                // only when it is told. On the way its size changes.
                let canvas = self.canvas.clone();
                cx.defer(move |cx| canvas.update(cx, |_, cx| cx.notify()));
            }
        }
        self.tell_begins(cx);
        // Work that is open in full covers every page but its own.
        if self.place == Place::Canvas
            && let Some(talk) = self.whole_talk(well.size.width, cx)
        {
            let page = self.board.borrow().staged;
            let bar = head::bar() + size::control_l() + tokens::space::s12();
            let part = if page {
                gpui::Bounds::new(Default::default(), gpui::size(talk, well.size.height))
            } else {
                gpui::Bounds::new(Default::default(), well.size)
            };
            let above = gpui::Bounds::new(Default::default(), gpui::size(well.size.width, bar));
            overlays.push(part);
            overlays.push(above);
        }
        let mut stopped: Vec<_> = Vec::new();
        let mut replaced = Vec::new();
        for (id, room) in sides.iter().copied().filter(|_| settled) {
            if let Some(screen) = self.render_stopped(id, room, cx) {
                stopped.push(screen);
                replaced.push(id);
            }
        }
        {
            let mut board = self.board.borrow_mut();
            if board.stopped != replaced {
                board.stopped = replaced;
                let canvas = self.canvas.clone();
                cx.defer(move |cx| canvas.update(cx, |_, cx| cx.notify()));
                // The window had the keyboard for a page that is there again.
                if self.focus.is_focused(window) && self.switcher.is_none() {
                    cx.defer_in(window, Self::return_focus);
                }
                // And takes it from a page whose place is taken. One given the
                // keyboard since the last frame is not missed when it goes.
                let pages = self.pages.borrow();
                let mut taken = board.stopped.iter().copied();
                if let Some(id) = taken.find(|id| pages.has_keyboard(*id, window, cx)) {
                    cx.defer_in(window, move |s, w, cx| {
                        s.pages.borrow_mut().blur(id, &s.focus, w, cx)
                    });
                }
            }
        }
        if settled {
            let room = self.front_room(cw, ch);
            stopped.extend(self.render_reading(room, cx));
            stopped.extend(self.render_find(room, cx));
            if let Some((el, covers)) = self.render_divider(cw, ch, cx) {
                overlays.extend(covers);
                stopped.push((el, Default::default()));
            }
        }
        stopped.extend(self.render_alone(well.size, cx));
        let stopped: Vec<_> = stopped
            .into_iter()
            .map(|(el, b)| {
                if !b.is_empty() {
                    overlays.push(b);
                }
                el
            })
            .collect();
        let said = self
            .hiding_bar(cw, ch, cx)
            .or_else(|| self.render_said_over(cw, ch, cx))
            .map(|(el, b)| {
                overlays.push(b);
                el
            });
        let panel = self.render_panel(cw, ch, window, cx).map(|(el, b)| {
            overlays.push(b);
            el
        });
        // By the time the side draws, the canvas has already reported focus.
        if self.tools.out.part() > 0.
            && let Some(place) = self.tools.tool.whole()
        {
            self.arrive_once(place, window, cx);
        }
        let account = self.account_sheet(cx);
        if account.is_some() || self.carrying_page() {
            overlays.push(gpui::Bounds::new(Default::default(), well.size))
        }
        let downloads = self.render_downloads(ch, window, cx).map(|(el, b)| {
            overlays.push(b);
            // What the field opens over it takes its place for as long.
            let card = drawn
                .card
                .filter(|(at, _)| at.intersects(&(b + well.origin)));
            let part = card.map_or(0., |(_, shown)| shown);
            div().absolute().size_full().opacity(1. - part).child(el)
        });
        let permission = self.render_outside(cw, ch, cx).map(|(el, b)| {
            overlays.push(b);
            el
        });

        // What lies over the canvas is placed in it; the field and the menu
        // are placed in the window.
        let mut overlays: Vec<_> = overlays.into_iter().map(|b| b + well.origin).collect();
        self.field_bounds = drawn.covers;
        overlays.push(drawn.covers.extend(gpui::Edges {
            bottom: tokens::space::s24(),
            ..Default::default()
        }));
        let aside = self.render_aside(whole, window, cx);
        self.page_overlays = overlays;

        // Everything in the canvas counts from its corner, and ends where a
        // side begins.
        let place = || {
            div()
                .absolute()
                .left(well.left() - seen.left())
                .top_0()
                .w(well.size.width)
                .h(well.size.height)
        };
        let within = |content: AnyElement| {
            div()
                .absolute()
                .left(seen.left())
                .top(seen.top())
                .w(seen.size.width)
                .h(seen.size.height)
                .rounded(tokens::radius::well())
                .overflow_hidden()
                .child(content)
                .into_any_element()
        };
        self.follow_sky(window, cx);
        let empty = (1. - self.dock.value()).clamp(0., 1.);
        let today = self.is_today();
        let private = self.store.link.private;
        let beside = self.beside_card(cx);
        let offers = ((empty > 0.01 || self.paper_rises())
            && (!today || private || self.is_first_day(cx) || self.sky_part() > 0.)
            && self.place == Place::Canvas
            && !self.shows_searches(cx))
        .then(|| {
            // The words are gone before they lie over what has come. They step
            // back while the field is open over them.
            let gone = self.dock.target() > 0.5;
            let empty = if gone {
                (empty * 2. - 1.).max(0.)
            } else {
                empty
            };
            let strong = empty * (1. - 0.75 * self.field_part());
            if private {
                self.render_private(well, strong, cx)
            } else {
                self.render_offers(well, strong, window, cx)
            }
        });
        #[cfg(test)]
        let drawn_form =
            super::pictures::form::layer(cx).or_else(|| super::pictures::blocks::layer(cx));
        #[cfg(not(test))]
        let drawn_form: Option<AnyElement> = None;
        let offers = offers.filter(|_| drawn_form.is_none());
        self.follow_pulls(window, cx);
        let pulls = self.pulls.over;
        let content = place()
            .id("content")
            .when(pulls, |el| {
                el.border(tokens::space::s2()).border_color(look.ink.secondary)
            })
            .when(self.speaks_to_session(), |el| {
                el.capture_any_mouse_down(cx.listener(|this, e: &gpui::MouseDownEvent, w, cx| {
                    this.press_beside(e, w, cx)
                }))
            })
            .drag_over::<zephium_ui::parts::sidebar::Carry>({
                let ink = look.ink.secondary;
                let active = self.place == Place::Canvas && !placed;
                move |style, d, _, _| {
                    if active && matches!(d, zephium_ui::parts::sidebar::Carry::Row { .. }) {
                        style.border(tokens::space::s2()).border_color(ink)
                    } else {
                        style
                    }
                }
            })
            .drag_over::<ExternalPaths>({
                let ink = look.ink.secondary;
                move |style, _, _, _| style.border(tokens::space::s2()).border_color(ink)
            })
            .drag_over::<gpui::SharedString>({
                let ink = look.ink.secondary;
                move |style, _, _, _| style.border(tokens::space::s2()).border_color(ink)
            })
            .on_drop(cx.listener(Self::drop_row))
            .on_drop(cx.listener(|s, text: &gpui::SharedString, w, cx| {
                s.drop_text(text, w.mouse_position(), w, cx)
            }))
            .on_drop(
                cx.listener(|s, text: &String, w, cx| s.drop_text(text, w.mouse_position(), w, cx)),
            )
            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                let at = window.mouse_position();
                this.drop_files(paths.paths().to_vec(), at, window, cx);
            }))
            .children(self.beside_ground(cx))
            .child(if matches!(self.place, Place::Open(id) if self.has_no_place(id)) {
                div().size_full().rounded(tokens::radius::well()).bg(look.tone.well)
                    .child(self.page_surfaces(sides, false)).into_any_element()
            } else {
                div()
                    .id("canvas-layer")
                    .when(
                        placed
                            || matches!(self.place, Place::Open(id) if self.store.state.canvas.bindings.pages.contains(&id))
                            || self.place.card().is_some_and(|id| self.pages.borrow().presented(id)),
                        |layer| {
                            layer
                                .role(gpui::Role::Group)
                                .a11y_synthetic_children(|tree| {
                                    tree.parent_node().set_hidden();
                                })
                        },
                    )
                    .key_context("Canvas")
                    .size_full()
                    .capture_key_down(cx.listener(|this, e: &gpui::KeyDownEvent, window, cx| {
                        let plain = !e.keystroke.modifiers.modified();
                        // A page used where it lies keeps the keys it leaves.
                        if plain
                            && !this.account_open()
                            && this.board.borrow().in_use.is_none()
                            && this.place == Place::Canvas
                            && this.dock.target() < 0.5
                            && if this.has_days(cx) {
                                this.walk_days(&e.keystroke.key, cx)
                            } else {
                                this.walk_offers(&e.keystroke.key, window, cx)
                            }
                        {
                            cx.stop_propagation();
                        }
                    }))
                    .on_key_down(cx.listener(|this, e: &gpui::KeyDownEvent, window, cx| {
                        if matches!(e.keystroke.key.as_str(), "backspace" | "delete")
                            && this.board.borrow().in_use.is_none()
                            && !this.account_open()
                            && this.place == Place::Canvas
                        {
                            this.close_card(window, cx);
                        }
                    }))
                    .child(
                        div()
                            .h_full()
                            .w(self.first_width(well.size.width))
                            .child(self.canvas.clone().cached(gpui::StyleRefinement::default().size_full())),
                    )
                    .when(beside > 0., |el| {
                        let mut layers = div().absolute().inset_0().opacity(beside);
                        let fill = || gpui::StyleRefinement::default().absolute().size_full();
                        if !self.aged.read(cx).is_empty() {
                            layers = layers.child(self.aged.clone().cached(fill()));
                        }
                        if !self.offering.read(cx).is_empty() {
                            layers = layers.child(self.offering.clone().cached(fill()));
                        }
                        for stander in self.searches.iter().filter(|s| s.layer.read(cx).is_shown()) {
                            // Bottom-anchored controls need the part above the island.
                            // The map still uses the canvas camera and full world bounds.
                            let reserve=if self.island_bounds.is_some(){zephium_ui::parts::island::Island::foot()+tokens::space::s8()}else{px(0.)};
                            layers = layers.child(div().absolute().left_0().right_0().top_0().bottom(reserve).child(stander.layer.clone().cached(fill())));
                        }
                        if !self.flow_layer.read(cx).is_empty() {
                            layers = layers.child(self.flow_layer.clone().cached(fill()));
                        }
                        for answer in self.answer_layers().filter(|l| !l.read(cx).is_empty()) {
                            layers = layers.child(answer.clone().cached(fill()));
                        }
                        if !self.session_layer.read(cx).is_empty() {
                            layers = layers.child(self.session_layer.clone().cached(fill()));
                        }
                        if !self.around.read(cx).is_empty() {
                            layers = layers.child(self.around.clone().cached(fill()));
                        }
                        if self.place == Place::Canvas {
                            layers = layers.child(self.edge.clone().cached(fill()));
                        }
                        if self.hand.read(cx).is_seen() {
                            layers = layers.child(self.hand.clone().cached(fill()));
                        }
                        if self.whole.read(cx).is_seen() {
                            layers = layers.child(self.whole.clone().cached(fill()));
                        }
                        el.child(layers)
                    })
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|this, e: &gpui::MouseDownEvent, window, cx| {
                            this.open_menu(Subject::Canvas, e.position, window, cx);
                        }),
                    )
                    .into_any_element()
            })
            .children(offers)
            .children(panel)
            .children(stopped)
            .children(drawn_form)
            .child(head);
        // The tools of the canvas come with its first card, where the papers
        // have made room.
        let comes = if self.dock.target() > 0.5 && !today {
            let gone = super::blank::GONE;
            let part = self.paper_part().unwrap_or(self.dock.value());
            ((part - gone) / (1. - gone)).clamp(0., 1.)
        } else {
            1.
        };
        let island = island.map(|el| {
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .when(comes < 1., |layer| layer.opacity(comes))
                .child(el)
        });
        let over = place()
            .children(island)
            .children(capsule)
            .children(switcher)
            .children(question)
            .children(grab)
            .children(recorder)
            .children(review)
            .children(notices)
            .children(said)
            .children(permission)
            .children(account);

        // A real window has its own corners.
        let mut parts = vec![ground::material(px(0.), &look).into_any_element()];
        parts.push(within(content.into_any_element()));
        parts.push(ground::turning(seen).into_any_element());
        parts.extend(downloads.map(|el| within(place().child(el).into_any_element())));
        parts.push(drawn.outline.into_any_element());
        parts.push(drawn.field.into_any_element());
        parts.push(head::rim(self.chrome).into_any_element());
        parts.push(within(over.into_any_element()));
        parts.extend(aside);
        parts.extend(caption);
        parts.extend(self.render_face(whole.width, cx));
        parts
    }
}

pub(super) struct WindowLayer(pub(super) gpui::WeakEntity<Shell>);

impl Render for WindowLayer {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The cached layer depends on shell notifications as well as its own.
        let _ = self.0.read_with(cx, |_, _| ());
        let parts = self
            .0
            .update(cx, |s, cx| s.parts(w, cx))
            .unwrap_or_default();
        div().relative().size_full().children(parts)
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(any(test, feature = "measure"))]
        crate::shell::bench::SHELL.with(|n| n.set(n.get() + 1));
        self.account_time(window);
        self.capture_changes(cx);
        self.follow_layers(window, cx);
        self.follow_bell(window, cx);
        self.tell_extensions();
        let access = self
            .access_sheet(window, cx)
            .or_else(|| self.store_sheet(window, cx));
        let mut parts = match self.follow_screen(window, cx) {
            Some(id) => {
                #[cfg(windows)]
                {
                    self.field.frame = None;
                }
                self.render_screen(id, window, cx)
            }
            None => {
                let style = gpui::StyleRefinement::default().absolute().size_full();
                let mut parts = vec![
                    self.window_layer
                        .clone()
                        .cached(style.clone())
                        .into_any_element(),
                    self.side.layer.clone().cached(style).into_any_element(),
                ];
                parts.extend(
                    self.render_menu(window, cx)
                        .map(IntoElement::into_any_element),
                );
                let start = self.render_start(window, cx);
                let watch = self.render_watch(window.viewport_size().width, cx);
                let starting = access.is_some() || start.is_some() || watch.is_some();
                parts.extend(start.map(IntoElement::into_any_element));
                parts.extend(watch);
                let owner = cx.weak_entity();
                // Native pages must yield to the sidebar, menus and other overlays,
                // even when the canvas was reused for this frame.
                parts.push(
                    canvas(
                        |_, _, _| (),
                        move |bounds, _, _, cx| {
                            let _ = owner.read_with(cx, |s, _| {
                                let mut overlays = s.page_overlays.clone();
                                if starting {
                                    overlays.push(bounds);
                                }
                                overlays.extend(zephium_ui::parts::flyouts());
                                s.pages.borrow_mut().overlays(&overlays);
                            });
                        },
                    )
                    .absolute()
                    .inset_0()
                    .size_full()
                    .into_any_element(),
                );
                parts
            }
        };
        parts.extend(access);
        let shell = div()
            .id("shell")
            .key_context("Shell")
            .on_action(cx.listener(|this, _: &TalkPage, w, cx| this.toggle_talk(w, cx)))
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &Talk, w, cx| this.voice_down(w, cx)))
            .capture_key_up(
                cx.listener(|this, e: &gpui::KeyUpEvent, _, cx| {
                    this.voice_up(&e.keystroke.key, cx)
                }),
            )
            .size_full()
            .relative()
            .font_family(tokens::text::family())
            .text_color(cx.look().ink.primary)
            .on_action(
                cx.listener(|this, _: &FocusField, w, cx| this.command(Command::Field, w, cx)),
            )
            .on_action(cx.listener(|this, _: &NewPage, w, cx| this.command(Command::New, w, cx)))
            .on_action(
                cx.listener(|this, _: &CloseCard, w, cx| this.command(Command::Close, w, cx)),
            )
            .on_action(
                cx.listener(|this, _: &ToggleSidebar, w, cx| this.command(Command::Sidebar, w, cx)),
            )
            .on_action(cx.listener(|this, _: &NextRecent, w, cx| this.cycle_recent(1, w, cx)))
            .on_action(cx.listener(|this, _: &PreviousRecent, w, cx| this.cycle_recent(-1, w, cx)))
            .on_action(
                cx.listener(|this, _: &Downloads, w, cx| this.command(Command::Downloads, w, cx)),
            )
            .on_action(cx.listener(|this, _: &Reload, w, cx| this.command(Command::Reload, w, cx)))
            // Their keys are the canvas's own while no page is in front.
            .on_action(cx.listener(|this, _: &GoBack, w, cx| {
                if this.open_page_id().is_none() {
                    // From a day the way back is the day before.
                    if !this.turn_day(true, w, cx) {
                        cx.propagate();
                    }
                    return;
                }
                this.command(Command::Back, w, cx);
            }))
            .on_action(cx.listener(|this, _: &GoForward, w, cx| {
                if this.open_page_id().is_none() {
                    if !this.turn_day(false, w, cx) {
                        cx.propagate();
                    }
                    return;
                }
                this.command(Command::Forward, w, cx);
            }))
            .on_action(cx.listener(|this, _: &Escape, w, cx| this.command(Command::Escape, w, cx)))
            .on_action(cx.listener(|this, _: &GroupSelected, _, cx| {
                let selection = &this.canvas.read(cx).selection.ids;
                if this.place == Place::Canvas && selection.len() > 1 {
                    this.group(this.canvas_selection(cx));
                }
            }))
            .on_action(cx.listener(|this, _: &Undo, w, cx| this.undo(w, cx)))
            .on_action(cx.listener(|this, _: &Redo, _, _| this.redo()))
            .map(|el| super::places::keys::wire(el, cx))
            .on_action(|_: &Minimize, w, _| w.minimize_window())
            .on_action(cx.listener(|this, _: &FullScreen, w, cx| {
                // The window comes back with the page that has the screen.
                if !this.leave_screen(cx) {
                    w.toggle_fullscreen();
                }
            }))
            .on_action(cx.listener(|this, _: &gpui_component::input::Copy, _, cx| {
                if !this.copy_said(cx) {
                    cx.propagate()
                }
            }))
            .on_action(
                cx.listener(|this, _: &gpui_component::input::SelectAll, _, cx| {
                    if !this.choose_all(cx) {
                        cx.propagate()
                    }
                }),
            )
            .on_action(cx.listener(|this, _: &ShowAll, _, cx| this.zoom_keys(None, cx)))
            .on_action(cx.listener(|this, _: &ZoomIn, _, cx| this.zoom_keys(Some(true), cx)))
            .on_action(cx.listener(|this, _: &ZoomOut, _, cx| this.zoom_keys(Some(false), cx)))
            .on_key_down(cx.listener(|this, e: &gpui::KeyDownEvent, window, cx| {
                let key = e.keystroke.key.as_str();
                if this.extension_key(key, cx)
                    || this.store_key(key, cx)
                    || this.switcher.is_some() && this.switch_key(e, window, cx)
                    || !this.outside.is_empty()
                    || this.places.open.is_none()
                        && !this.starting()
                        && (!this.field.focused(window, cx)
                            && (this.flow_key(key, cx)
                                || key == "enter" && this.accept_question(cx))
                            || this.canvas_key(&e.keystroke, window, cx))
                {
                    cx.stop_propagation();
                }
            }))
            .capture_key_down(cx.listener(|this, _: &gpui::KeyDownEvent, _, _| {
                this.typing.taken = true;
            }))
            .capture_key_up(cx.listener(|this, _: &gpui::KeyUpEvent, _, _| {
                this.typing.taken = false;
            }))
            .on_modifiers_changed(cx.listener(|this, e: &ModifiersChangedEvent, window, cx| {
                this.voice_modifiers(e.modifiers, cx);
                this.hold_everywhere(&e.modifiers, cx);
                if this.switcher.is_some() && !e.modifiers.control {
                    this.commit_switcher(window, cx);
                }
            }));
        #[cfg(all(target_os = "macos", debug_assertions, feature = "check-app"))]
        let shell = shell.child(
            canvas(
                |_, _, _| (),
                |_, _, window, _| zephium_page_surface::trace_press(window),
            )
            .absolute(),
        );
        shell
            .children(parts)
            .child(self.catches_typing(cx))
            .child(self.heard.announcer.region())
    }
}

impl Shell {
    /// Takes the words along that are marked in an answer.
    fn copy_said(&mut self, cx: &mut Context<Self>) -> bool {
        let beside = self.dialogue.read(cx).marks.words();
        let beside = beside.filter(|_| self.aside_out());
        let sessions = self.session_layer.read(cx);
        let session = sessions.whole.as_ref().and_then(|_| sessions.marks.words());
        let marked = beside.or(session);
        let Some(words) = marked.or_else(|| self.answer_layer.read(cx).marked(cx)) else {
            return false;
        };
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(words));
        true
    }

    /// The run that made all of these, once it is done with its work.
    fn made_by(&self, all: &[CardId]) -> Option<ResourceId> {
        let of = |id: &CardId| {
            let Origin::Agent(session) = self.card(*id)?.origin else {
                return None;
            };
            match self.run_cards().get(&session)?.kind {
                CardKind::AgentSession(run) => Some(run),
                _ => None,
            }
        };
        let run = of(all.first()?)?;
        let works = self.job_of(run).is_some_and(|job| {
            use super::work::At;
            matches!(job.at, At::Working | At::Asks)
        });
        (!works && all.iter().all(|id| of(id) == Some(run))).then_some(run)
    }

    /// What can be done on the canvas, or with what is chosen on it.
    pub(super) fn canvas_menu(&self, selected: &[CardId], cx: &mut Context<Self>) -> Option<Menu> {
        if self.place != Place::Canvas {
            return None;
        }
        let (first, many) = (selected.first().copied(), selected.len());
        let mut with = Vec::new();
        if self.answer_layer.read(cx).marked(cx).is_some() {
            let copy = self.item("copy", "Copy", cx, |this, _, cx| {
                this.copy_said(cx);
            });
            with.push(copy.sign(Sign::Copy).keys(keys("C")));
        }
        if many == 1
            && let Some(id) = first
        {
            let open = self.item("open", "Open", cx, move |this, window, cx| {
                this.open_card(id, window, cx)
            });
            with.push(
                open.sign(Sign::Open)
                    .keys(if cfg!(windows) { "Enter" } else { "↩" }),
            );
            if self.watchable(id).is_some() {
                with.push(
                    self.item("watch", "Watch this", cx, move |s, w, cx| {
                        s.watch_card(id, "this changes", None, w, cx)
                    })
                    .sign(Sign::Show),
                );
            }
        }
        let pages: Vec<_> = selected
            .iter()
            .copied()
            .filter(|id| matches!(self.card(*id).map(|c| &c.kind), Some(CardKind::Page(_))))
            .collect();
        if let ([a, b], 2) = (pages.as_slice(), many) {
            let (a, b) = (*a, *b);
            let both = self.item("both", "Open side by side", cx, move |this, window, cx| {
                this.open_both(a, b, window, cx)
            });
            with.push(both.sign(Sign::Split));
        }
        // Everything that can go along goes, or it is not offered.
        if many > 0 && selected.iter().all(|id| !self.given_card(*id).is_empty()) {
            for (i, to) in self.working.installed.iter().take(3).enumerate() {
                let (maker, who) = super::sessions::known(to);
                let to = to.clone();
                let press = self.on_shell(cx, move |s, w, cx| {
                    let handed = super::sessions::Handed {
                        to: to.clone(),
                        words: String::new(),
                        this: true,
                    };
                    s.give_over(handed, w, cx)
                });
                with.push(
                    zephium_ui::parts::MenuItem::new(("give", i), format!("Give to {who}"))
                        .lead(zephium_ui::maker::MakerMark::new(maker).size(size::icon_s()))
                        .on_press(press),
                );
            }
        }
        if let Some(run) = self.made_by(selected) {
            let back = self.item(
                "take-back",
                "Take back what it did",
                cx,
                move |this, _, _| {
                    this.enqueue(Ask::TakeBackRun(run));
                },
            );
            with.push(back.sign(Sign::Return));
        }
        if many > 1 {
            let group = self.item("group", "Group", cx, |this, _, cx| {
                let selection: Vec<_> = this.canvas_selection(cx);
                this.group(selection);
            });
            with.push(group.sign(Sign::Folder).keys(keys("G")));
        }
        if many > 0 {
            let close = pages.len() == many;
            let name = if close { "Close" } else { "Remove" };
            let remove = self
                .item("remove", name, cx, |this, window, cx| {
                    this.close_card(window, cx)
                })
                .keys(if cfg!(windows) { "Delete" } else { "⌫" });
            with.push(if close {
                remove.sign(Sign::Close)
            } else {
                remove.sign(Sign::Delete).danger()
            });
        }
        let note = self.item("note", "New note", cx, |this, _, _| {
            this.new_note(String::new())
        });
        let all = self.item("all", "Show everything", cx, |this, _, cx| {
            this.show_all(cx)
        });
        let mut here = vec![
            note.sign(Sign::Note),
            all.sign(Sign::Whole).keys(self.shortcut("zoom.reset")),
        ];
        if !self.store.link.private {
            let earlier = self.item("earlier", "As it was before", cx, |this, _, _| {
                this.look_back(None);
            });
            here.push(earlier.sign(Sign::Clock));
        }
        let menu = Menu::new("canvas-menu", size::menu_wide());
        Some(if with.is_empty() {
            menu.group(here)
        } else {
            menu.group(with).group(here)
        })
    }
}

pub(super) fn pretty_url(url: &str) -> Option<String> {
    let u = url::Url::parse(url).ok()?;
    let host = u.host_str()?;
    let host = host.strip_prefix("www.").unwrap_or(host);
    let path = u.path().trim_end_matches('/');
    Some(format!("{host}{path}"))
}
