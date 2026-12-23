//! What an empty workspace offers in the middle of its canvas: where you are
//! and a few good starts. Today has its own sheet, see `shell::day`.

use gpui::{
    div, relative, AnyElement, Bounds, Context, Div, InteractiveElement, IntoElement,
    ParentElement, Pixels, SharedString, StatefulInteractiveElement, Styled, Window,
};
use zephium_ui::parts::field::Found;
use zephium_ui::parts::{ListRow, Typed as _};
use zephium_ui::sign::{Glyph, Sign};
use zephium_ui::tokens::{size, space, text, ActiveLook as _};

use crate::shell::{side, Shell};

/// One offer of an empty workspace.
#[derive(Clone, Debug, PartialEq)]
struct Start {
    kind: StartKind,
    text: SharedString,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum StartKind {
    Ask,
    Search,
    Open,
    Note,
}

impl StartKind {
    fn about(self) -> (Sign, gpui::SharedString) {
        match self {
            Self::Ask => (Sign::Agent, crate::shell::creature::ask()),
            Self::Search => (Sign::Search, "Search the web".into()),
            Self::Open => (Sign::Page, "Open the site".into()),
            Self::Note => (Sign::Note, "Write a note".into()),
        }
    }
}

fn slot(inner: impl IntoElement) -> Div {
    div()
        .flex()
        .flex_none()
        .justify_center()
        .w(size::control_s())
        .child(inner)
}

impl Shell {
    /// The name of the open workspace, when it has one of its own.
    fn own_name(&self) -> Option<String> {
        side::chosen(&self.store.state.canvas.workspace.name).map(str::to_owned)
    }

    /// Everything it offers, in the order the arrow keys walk it.
    fn offers(&self) -> [Start; 3] {
        let start = |kind, text: String| Start {
            kind,
            text: text.into(),
        };
        match self.own_name() {
            Some(name) => [
                start(StartKind::Search, name.clone()),
                start(StartKind::Ask, format!("What should I know about {name}?")),
                start(StartKind::Note, format!("Notes on {name}")),
            ],
            None => [
                start(StartKind::Ask, "Best espresso machine under $300?".into()),
                start(StartKind::Search, "Weekend in Lisbon in March".into()),
                start(StartKind::Open, "wikipedia.org".into()),
            ],
        }
    }

    fn take_offer(&mut self, start: Start, window: &mut Window, cx: &mut Context<Self>) {
        self.field.tile = None;
        if start.kind == StartKind::Note {
            self.new_note(start.text.to_string());
        } else {
            self.type_in_field(&start.text, window, cx);
        }
    }

    /// The arrow keys on an empty canvas walk what it offers and Return takes
    /// it. Says whether the key was for that.
    pub(in crate::shell) fn walk_offers(
        &mut self,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let offers = self.offers();
        let last = offers.len().saturating_sub(1);
        let next = match (key, self.field.tile) {
            ("down" | "right", None) => Some(0),
            ("down" | "right", Some(i)) => Some((i + 1).min(last)),
            ("up" | "left" | "escape", Some(0)) | ("escape", Some(_)) => None,
            ("up" | "left", Some(i)) => Some(i - 1),
            ("enter", Some(i)) => {
                if let Some(offer) = offers.get(i).cloned() {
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

    /// The offers under one slip. Their marks stand under the heading; only
    /// the slip reaches past them.
    fn offer_rows(&self, cx: &mut Context<Self>) -> Div {
        let rows = self.offers().into_iter().enumerate().map(|(i, start)| {
            let (sign, what) = start.kind.about();
            let shell = cx.weak_entity();
            ListRow::new(("start", i), start.text.clone())
                .lead(slot(Glyph::new(sign)))
                .detail(what)
                .on_press(move |window, cx| {
                    let _ = shell.update(cx, |this, cx| this.take_offer(start.clone(), window, cx));
                })
        });
        let shell = cx.weak_entity();
        let rows = Found::new(
            "starts",
            rows.collect(),
            self.field.tile.unwrap_or(usize::MAX),
            self.field.by_keys,
        )
        .on_over(move |row, _, cx| {
            let _ = shell.update(cx, |this, cx| {
                this.field.tile = Some(row);
                this.field.by_keys = false;
                cx.notify();
            });
        });
        let mark = (size::control_s() - size::icon_m()) / 2.;
        div().mx(-space::s8() - mark).child(rows)
    }

    /// The middle of an empty canvas, `fade` strong. It lines up with the
    /// open field over it.
    pub(in crate::shell) fn render_offers(
        &self,
        well: Bounds<Pixels>,
        fade: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let wide = size::field_open().min(well.size.width - space::s32() * 2.);
        let private = self.store.link.private;
        let title = match self.own_name() {
            Some(name) => name,
            None if private => "Private window".into(),
            None => "New workspace".into(),
        };
        let about = if private {
            "What you open here is forgotten when the window closes. Files you save stay."
        } else {
            "Open a page, search the web or ask a question."
        };
        let body = div()
            .id("offers")
            .flex()
            .flex_col()
            .w(wide)
            .on_hover(cx.listener(|this, over: &bool, _, cx| {
                // What the keys chose stays, wherever the pointer is.
                if !over && !this.field.by_keys && this.field.tile.take().is_some() {
                    cx.notify();
                }
            }))
            .child(
                div()
                    .one_line()
                    .step(text::heading())
                    .text_color(look.ink.primary)
                    .child(title),
            )
            .child(
                div()
                    .mt(space::s4())
                    .step(text::body())
                    .text_color(look.ink.tertiary)
                    .child(about),
            )
            .child(div().mt(space::s24()).child(self.offer_rows(cx)));
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .flex()
            .justify_center()
            .child(div().pt(relative(0.16)).opacity(fade).child(body))
            .into_any_element()
    }
}

pub use zephium_host::contract::civil;
