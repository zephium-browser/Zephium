//! The first day and an empty workspace share the same starting actions.
use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, AnyElement, Bounds, Context, Div, InteractiveElement, IntoElement, MouseButton,
    ParentElement, Pixels, Role, StatefulInteractiveElement, Styled, Window,
};
use zephium_ui::material::{focus_ring, Lit as _, Reach, Relief};
use zephium_ui::parts::Typed as _;
use zephium_ui::sign::{Glyph, Sign};
use zephium_ui::tokens::{radius, size, space, text, ActiveLook as _, Depth, Look};

use crate::shell::{places::words::say_whole_day, side, Shell};

#[derive(Clone, Copy)]
enum Start {
    Search,
    Ask,
    Note,
}

const STARTS: [Start; 3] = [Start::Search, Start::Ask, Start::Note];

impl Shell {
    fn take_offer(&mut self, start: Start, window: &mut Window, cx: &mut Context<Self>) {
        self.field.tile = None;
        let name = side::chosen(&self.store.state.canvas.workspace.name)
            .filter(|_| !self.is_today())
            .map(str::to_owned);
        if matches!(start, Start::Note) {
            self.new_note(name.map_or_else(String::new, |s| format!("Notes on {s}")));
            return;
        }
        self.new_field(window, cx);
        let ask = matches!(start, Start::Ask);
        self.field.agent = Some(ask);
        if !ask {
            self.field.attached.clear();
        }
        if let Some(name) = name.filter(|_| self.field.input.read(cx).value().is_empty()) {
            let words = if ask {
                format!("What should I know about {name}?")
            } else {
                name
            };
            self.write_in_field(&words, window, cx);
        } else {
            self.suggest(cx);
        }
    }

    pub(in crate::shell) fn walk_offers(
        &mut self,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let next = match (key, self.field.tile) {
            ("down" | "right", None) => Some(0),
            ("down" | "right", Some(i)) => Some((i + 1).min(STARTS.len() - 1)),
            ("up" | "left" | "escape", Some(0)) | ("escape", Some(_)) => None,
            ("up" | "left", Some(i)) => Some(i - 1),
            ("enter", Some(i)) => {
                if let Some(&offer) = STARTS.get(i) {
                    self.take_offer(offer, window, cx);
                }
                return true;
            }
            _ => return false,
        };
        self.field.tile = next;
        self.field.by_keys = true;
        cx.notify();
        true
    }

    fn week(&self, look: &Look) -> Div {
        let today = self.today();
        let names = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
        div()
            .flex()
            .justify_between()
            .children(names.into_iter().enumerate().map(|(i, name)| {
                let date = today.add_days(i as i32 - i32::from(today.weekday()));
                let current = date == Some(today);
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(space::s6())
                    .child(
                        div()
                            .step(text::label())
                            .text_color(if current {
                                look.link
                            } else {
                                look.ink.secondary
                            })
                            .child(name),
                    )
                    .child(
                        div()
                            .size(size::control_m())
                            .flex()
                            .items_center()
                            .justify_center()
                            .step(text::title())
                            .figures()
                            .text_color(look.ink.primary)
                            .when(current, |el| {
                                el.rounded_full()
                                    .bg(look.main.top)
                                    .text_color(look.ink.on_ink)
                            })
                            .children(date.map(|date| date.day().to_string())),
                    )
            }))
    }

    fn starts(&self, stack: bool, cx: &mut Context<Self>) -> Div {
        let look = cx.look();
        let corner = radius::card();
        div()
            .flex()
            .when(stack, |el| el.flex_col())
            .gap(space::s8())
            .children(STARTS.into_iter().enumerate().map(|(i, start)| {
                let (sign, name) = match start {
                    Start::Ask => (Sign::Agent, "Ask a question"),
                    Start::Search => (Sign::Search, "Search the web"),
                    Start::Note => (Sign::Note, "Write a note"),
                };
                let hover = look.fill.slip;
                div()
                    .id(("start", i))
                    .role(Role::Button)
                    .aria_label(name)
                    .relative()
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(space::s8())
                    .when(!stack, |el| el.flex_1())
                    .py(if stack { space::s12() } else { space::s16() })
                    .bg(look.tone.raised)
                    .shadow(look.shadow(Depth::Control))
                    .lit(corner, look.edge(Relief::Raised, Reach::Panel))
                    .cursor_pointer()
                    .hover(move |el| el.bg(hover))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |s, _, w, cx| s.take_offer(start, w, cx)))
                    .child(Glyph::new(sign).color(look.ink.secondary))
                    .child(
                        div()
                            .one_line()
                            .step(text::title())
                            .text_color(look.ink.primary)
                            .child(name),
                    )
                    .when(self.field.tile == Some(i), |el| {
                        el.child(focus_ring(corner, &look))
                    })
            }))
    }

    pub(in crate::shell) fn render_offers(
        &self,
        well: Bounds<Pixels>,
        fade: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let wide = size::field_open().min(well.size.width - space::s16() * 2.);
        let stack = wide < size::field_closed();
        let day = self.is_today();
        let date = say_whole_day(self.today());
        let title = if day {
            date.clone()
        } else {
            side::chosen(&self.store.state.canvas.workspace.name)
                .unwrap_or("New workspace")
                .to_owned()
        };
        let short = well.size.height < size::control_l() * 12.;
        let body = div()
            .w(wide)
            .flex()
            .flex_col()
            .gap(if short { space::s16() } else { space::s32() })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(space::s8())
                    .child(
                        div()
                            .step(text::label())
                            .text_color(look.ink.secondary)
                            .child(if day { "Today".to_owned() } else { date }),
                    )
                    .child(
                        div()
                            .max_w_full()
                            .text_center()
                            .lines(2)
                            .step(if stack || short {
                                text::heading()
                            } else {
                                text::display()
                            })
                            .text_color(look.ink.primary)
                            .child(title),
                    ),
            )
            .when(!short && wide >= size::control_l() * 7., |el| {
                el.child(self.week(&look))
            })
            .child(self.starts(stack, cx));
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .pb(if short {
                        space::s4()
                    } else {
                        size::field_bar()
                    })
                    .opacity(fade)
                    .child(body),
            )
            .into_any_element()
    }
}

pub use zephium_host::contract::civil;
