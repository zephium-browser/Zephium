use super::*;
use std::time::Duration;
use zephium_core::{navigation::web_address, ports::engine::NavigationRequestId};
use zephium_page_surface::Placement;

impl Browser {
    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.dispatcher.is_none() || !self.address.read(cx).focus.is_focused(window) {
            return;
        }
        match event.keystroke.key.as_str() {
            "enter" => {
                self.request = self.request.saturating_add(1);
                let url = web_address(&self.address.read(cx).text);
                if let Some(url) = url
                    && self.engine.navigate(
                        self.pages[0].id,
                        url.as_str(),
                        NavigationRequestId(self.request),
                    )
                {
                    self.error = None;
                    self.pages[0].surface.focus(window, cx);
                } else {
                    self.error = Some("Enter a web address");
                }
            }
            "escape" => self.pages[0].surface.focus(window, cx),
            "tab" => self.pages[usize::from(self.lab && event.keystroke.modifiers.shift)]
                .surface
                .tab_into(event.keystroke.modifiers.shift, window, cx),
            _ => return,
        }
        cx.notify();
    }

    fn pages(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let size = window.viewport_size();
        let width = f32::from(size.width) as f64;
        let height = f32::from(size.height) as f64;
        let clip = Rect::new(0., 0., width, height);
        let full = if self.lab {
            window.pixel_snap_f64((width - 48.) * 0.65)
        } else {
            width - 32.
        };
        let mut layer = div().absolute().size_full();
        let mut elements = vec![];
        for (i, page) in self.pages.iter_mut().enumerate() {
            let (left, w, h, scale) = if i == 0 {
                (16., full, height - 122., 1.)
            } else {
                (
                    full + 32.,
                    width - full - 48.,
                    window.pixel_snap_f64((height - 122.) * 0.72),
                    0.5,
                )
            };
            let placement = Placement {
                bounds: Rect::new(left, 84., w, h),
                laid: None,
                clip,
                within: None,
                room: None,
                under: None,
                radius: 16.,
                round: Default::default(),
                scale,
                order: i as i32,
            };
            let surface = &mut page.surface;
            if self.ready && self.closing.is_none() {
                let placed = if window.is_visible() {
                    surface
                        .place(placement, window)
                        .and_then(|_| surface.show())
                } else {
                    surface.hide()
                };
                if placed.is_err() {
                    self.error = Some("Page layout refused");
                    continue;
                }
                elements.extend(surface.element());
            }
            #[cfg(target_os = "windows")]
            if i == 1 {
                layer = layer.child(
                    div()
                        .absolute()
                        .left(px(left as f32))
                        .top(px((94. + h) as f32))
                        .w(px(w as f32))
                        .text_xs()
                        .text_color(rgb(0x515e72))
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child("WINDOWS CHECKS")
                        .child("1   Type with an IME in both pages")
                        .child("2   Play a public protected-video test")
                        .child("3   Resize and right-click each page")
                        .child("4   Drag a file onto a drop target")
                        .child("5   Move across different display scales"),
                );
            }
            let label = if surface.is_child_window() {
                "Child window"
            } else if i == 0 {
                "100%"
            } else {
                "50%"
            };
            let mut row = div()
                .absolute()
                .left(px(left as f32 + 4.))
                .top(px(56.))
                .w(px(w as f32 - 8.))
                .text_xs()
                .text_color(rgb(0x515e72))
                .truncate()
                .child(format!("{label}    {}    {}", page.url, page.title));
            if let Some(pending) = &page.pending {
                let weak = cx.weak_entity();
                let address = if i == 0 {
                    self.address.read(cx).displayed(window)
                } else {
                    &page.url
                };
                row = row.children(pending.marker(
                    page.id,
                    address,
                    page.revision,
                    move |frame, window, cx| {
                        let _ = weak.update(cx, |this, cx| {
                            if this.dispatcher.is_none() {
                                return;
                            }
                            let Some(page) = this.pages.get_mut(i) else {
                                return;
                            };
                            let address = if i == 0 {
                                this.address.read(cx).displayed(window)
                            } else {
                                &page.url
                            };
                            let Some(navigation) = page.pending.as_mut().and_then(|pending| {
                                pending.acknowledge(frame, page.id, address, page.revision)
                            }) else {
                                return;
                            };
                            page.pending = None;
                            if this.engine.present_navigation(page.id, navigation)
                                != NativeDispatch::Scheduled
                            {
                                this.error = Some("Page reveal refused");
                                cx.notify();
                            }
                        });
                    },
                ));
            }
            layer = layer.child(row);
        }
        elements.sort_by_key(|(order, _)| *order);
        layer.children(elements.into_iter().map(|(_, el)| el))
    }

    fn overlays(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = if cx.reduce_motion() {
            1.
        } else {
            (self.changed.elapsed().as_secs_f32() / 0.24).min(1.)
        };
        if t < 1. {
            window.request_animation_frame();
        }
        let f = 1. - (1. - t).powi(3);
        let shown = if self.panel { f } else { 1. - f };
        let left = 28. - 224. * (1. - shown);
        let height = f32::from(window.viewport_size().height);
        let panel = Rect::new(left as f64, 176., 196., (height - 252.) as f64);
        let popover = Rect::new(252., 102., 218., 100.);
        let tip = Rect::new(284., 220., 166., 28.);
        for page in &self.pages {
            page.surface.overlays(&[panel, popover, tip]);
        }
        let position = |r: Rect| {
            div()
                .absolute()
                .left(px(r.x as f32))
                .top(px(r.y as f32))
                .w(px(r.width as f32))
                .h(px(r.height as f32))
        };
        let card = |r| {
            position(r)
                .flex()
                .flex_col()
                .gap_2()
                .rounded_xl()
                .bg(rgb(0xffffff))
                .border_1()
                .border_color(rgb(0xe1e4ec))
                .shadow_lg()
                .p_4()
                .occlude()
        };
        deferred(
            div()
                .absolute()
                .size_full()
                .when(shown > 0., |root| {
                    root.child(
                        card(panel)
                            .child(div().text_xs().text_color(rgb(0x687683)).child("WORKSPACE"))
                            .child(div().p_2().rounded_md().bg(rgb(0xeaf0ff)).child("Today"))
                            .child(div().p_2().child("Reading list"))
                            .child(div().p_2().child("Research"))
                            .child(div().flex_1())
                            .child("Private session"),
                    )
                })
                .child(
                    card(popover)
                        .id("details")
                        .role(Role::Dialog)
                        .aria_label("Page details")
                        .child("Live page")
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(0x647185))
                                .child("This popover blocks clicks to the page underneath."),
                        ),
                )
                .child(
                    position(tip)
                        .rounded_md()
                        .px_3()
                        .py_1()
                        .text_xs()
                        .bg(rgb(0x243047))
                        .text_color(rgb(0xffffff))
                        .occlude()
                        .id("tip")
                        .role(Role::Tooltip)
                        .child(if cfg!(target_os = "macos") {
                            "Toggle panel  ·  ⌘ B"
                        } else {
                            "Toggle panel  ·  Ctrl B"
                        }),
                ),
        )
    }
}

struct Meter {
    _timer: Task<()>,
}

impl Meter {
    fn new(cx: &mut Context<Self>) -> Self {
        Self {
            _timer: cx.spawn(async |weak, cx| loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                if weak.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }),
        }
    }
}

impl Render for Meter {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let draw = window
            .frame_duration_snapshot()
            .draw_duration_histogram
            .value_at_quantile(0.95) as f64
            / 1e6;
        let memory = platform::resident_mib().map_or_else(|| "—".into(), |m| format!("{m} MiB"));
        div()
            .text_xs()
            .text_color(rgb(0x5e677c))
            .child(format!("Frame draw p95  {draw:.2} ms      Host  {memory}"))
    }
}

impl Render for Browser {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut root = div()
            .size_full()
            .relative()
            .overflow_hidden()
            .bg(rgb(0xf4f5f8))
            .text_sm()
            .text_color(rgb(0x202c42))
            .on_action(cx.listener(|this, _: &FocusAddress, w, cx| this.edit(w, cx)))
            .on_action(cx.listener(|this, _: &TogglePanel, _, cx| this.toggle(cx)))
            .on_key_down(cx.listener(Self::key))
            .child(self.pages(window, cx))
            .child(
                div()
                    .absolute()
                    .top_3()
                    .left(px(if cfg!(target_os = "macos") { 96. } else { 16. }))
                    .right(px(if cfg!(target_os = "windows") {
                        156.
                    } else {
                        16.
                    }))
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .id("drag")
                            .window_control_area(WindowControlArea::Drag)
                            .flex()
                            .items_center()
                            .h(px(36.))
                            .w(px(100.))
                            .child("Zephium"),
                    )
                    .child(self.address.clone())
                    .when(self.lab, |row| {
                        row.child(
                            div()
                                .id("panel")
                                .role(Role::Button)
                                .aria_label("Toggle panel")
                                .cursor_pointer()
                                .rounded_lg()
                                .bg(rgb(0x273b63))
                                .text_color(rgb(0xffffff))
                                .px_3()
                                .py_2()
                                .on_click(cx.listener(|this, _, _, cx| this.toggle(cx)))
                                .child("Panel"),
                        )
                    }),
            )
            .child(
                div()
                    .absolute()
                    .bottom_2()
                    .left_5()
                    .text_xs()
                    .child(self.error.unwrap_or("Private session")),
            );
        if self.lab {
            let meter = window.use_state(cx, |_, cx| Meter::new(cx));
            root = root
                .child(div().absolute().right_5().bottom_2().child(meter))
                .child(self.overlays(window, cx));
        }
        root
    }
}
