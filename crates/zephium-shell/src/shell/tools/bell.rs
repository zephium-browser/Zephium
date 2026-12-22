//! What the bell shows: what needs the person, and what came of the rest
//! while they looked elsewhere.

use gpui::{
    div, AnyElement, Context, Div, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement as _, Styled,
};
use zephium_ui::parts::tools::{CardHead, DoingRow};
use zephium_ui::parts::{Lead, RunState, Typed as _};
use zephium_ui::sign::Glyph;
use zephium_ui::tokens::{size, space, text, ActiveLook as _};

use crate::shell::downloads::Got;
use crate::shell::places::{DayNeed, Panel, PlaceIntent};
use crate::shell::Shell;

/// How much of what is over is worth saying.
const MOST: usize = 8;

impl Shell {
    pub(super) fn bell_card(&self, cx: &Context<Self>) -> Div {
        let waits: Vec<_> = self
            .day_needs()
            .into_iter()
            .map(|n| self.told(n, true, cx))
            .collect();
        let over = self.over(cx);
        let nothing = waits.is_empty() && over.is_empty();
        let look = cx.look();
        let part = |name: &'static str, rows: Vec<AnyElement>| {
            (!rows.is_empty()).then(|| {
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .child(
                        div()
                            .px(space::s8())
                            .pb(space::s4())
                            .step(text::caption())
                            .text_color(look.ink.tertiary)
                            .child(self.tr(name)),
                    )
                    .children(rows)
            })
        };
        let list = div()
            .id("bell-list")
            .flex()
            .flex_col()
            .gap(space::s16())
            .flex_1()
            .min_h_0()
            .pt(space::s8())
            .overflow_y_scroll()
            .children(part("Needs you", waits))
            .children(part("While you were away", over));
        let quiet = nothing.then(|| {
            div()
                .px(space::s8())
                .pt(space::s4())
                .step(text::body())
                .text_color(look.ink.tertiary)
                .child(self.tr("Nothing new. Finished work and questions come here."))
        });
        div()
            .flex()
            .flex_col()
            .child(
                CardHead::new(self.tr("Notifications"))
                    .whole(self.on_shell(cx, |s, _, cx| s.show_panel(Some(Panel::Needs), cx))),
            )
            .children(quiet)
            .child(list)
    }

    fn told(&self, need: DayNeed, waits: bool, cx: &Context<Self>) -> AnyElement {
        let look = cx.look();
        let mark = Glyph::new(need.sign)
            .size(size::icon_m())
            .color(look.ink.secondary);
        let row = DoingRow::new(
            SharedString::from(format!("told-{}", need.asks)),
            mark,
            need.asks.clone(),
            need.about.clone(),
        );
        let row = if waits { row.waits(&look) } else { row };
        row.on_press(self.on_shell(cx, move |s, window, cx| s.go_to_need(&need, window, cx)))
            .into_any_element()
    }

    /// Work that ended, pages that changed, files that came.
    fn over(&self, cx: &Context<Self>) -> Vec<AnyElement> {
        let look = cx.look();
        let ended = self.finished().into_iter().map(|task| {
            let id = task.id;
            let outcome = task.outcome.unwrap_or_default();
            let about = if outcome.line.is_empty() {
                task.detail
            } else {
                outcome.line
            };
            let mut row = DoingRow::new(
                zephium_ui::element_id(b"over", u128::from_be_bytes(id.bytes())),
                Lead::Run(RunState::Done).draw(look.ink.secondary, &look),
                task.title,
                about,
            );
            if let Some(when) = outcome.when {
                row = row.end(when);
            }
            row.on_press(self.on_shell(cx, move |s, window, cx| {
                s.place_intent(PlaceIntent::OpenTask(id), window, cx)
            }))
            .into_any_element()
        });
        let changes = self.day_changes();
        let changes = changes.into_iter().map(|c| self.told(c, false, cx));
        let files = self.downloads.iter().filter(|d| d.got == Got::Done);
        let files = files.map(|d| {
            let id = d.id.clone();
            DoingRow::new(
                SharedString::from(format!("file-{}", d.id)),
                Glyph::new(zephium_ui::sign::Sign::Download)
                    .size(size::icon_m())
                    .color(look.ink.secondary),
                d.name.clone(),
                d.site.clone(),
            )
            .on_press(self.on_shell(cx, move |s, _, cx| {
                s.download_intent(
                    crate::shell::downloads::DownloadIntent::Open(id.clone()),
                    cx,
                )
            }))
            .into_any_element()
        });
        ended.chain(changes).chain(files).take(MOST).collect()
    }
}
