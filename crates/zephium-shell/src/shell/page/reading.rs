//! The page as plain reading, and what it is written in. Both are the page's
//! words, set by us: nothing in them can be pressed.

use std::sync::Arc;

use gpui::{
    div, uniform_list, AnyElement, Bounds, ClipboardItem, Context, InteractiveElement, IntoElement,
    ParentElement, Pixels, StatefulInteractiveElement as _, Styled,
};
use zephium_host::page_tools::{PagePassage, PageRole, Reading};
use zephium_ui::parts::{Button, ButtonSize, Typed as _};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{size, space, text, ActiveLook as _};

use super::PageAsk;
use crate::shell::Shell;

/// How many letters of a line of source stand in one row. A longer line goes
/// on in the next, so nothing of it is out of sight.
const LINE: usize = 150;

/// A line of source: its number, or none where it goes on, and where its
/// letters are.
type Row = (Option<u32>, std::ops::Range<usize>);

#[derive(Default)]
pub(super) struct Read {
    /// The source cut into rows, kept for as long as it is shown.
    source: Option<(Arc<str>, Arc<[Row]>)>,
    scroll: gpui::ScrollHandle,
}

fn rows_of(html: &str) -> Vec<Row> {
    let mut rows = Vec::new();
    let mut at = 0;
    for (n, line) in html.split_inclusive('\n').enumerate() {
        let words = line.trim_end_matches(['\n', '\r']);
        let mut number = Some(n as u32 + 1);
        let mut from = 0;
        loop {
            let rest = &words[from..];
            let cut = rest.char_indices().nth(LINE).map_or(rest.len(), |(i, _)| i);
            rows.push((number.take(), at + from..at + from + cut));
            from += cut;
            if from >= words.len() {
                break;
            }
        }
        at += line.len();
    }
    rows
}

/// The passages worth reading: the main ones, or all where none is marked.
fn main_ones(all: &[PagePassage]) -> Vec<&PagePassage> {
    let main: Vec<_> = all.iter().filter(|p| p.region == 0).collect();
    if main.is_empty() {
        all.iter().collect()
    } else {
        main
    }
}

impl Shell {
    fn turns_reading(&mut self, ask: PageAsk, cx: &mut Context<Self>) {
        let open = self.front.tools.reading.is_some();
        self.follow_page(cx);
        self.ask_page(if open { PageAsk::CloseReading } else { ask }, cx);
    }
    pub(in crate::shell) fn read_page(&mut self, cx: &mut Context<Self>) {
        if self.store.link.private {
            return self.notice("The reader stays out of private pages.", cx);
        }
        self.turns_reading(PageAsk::Reader, cx)
    }
    pub(in crate::shell) fn read_source(&mut self, cx: &mut Context<Self>) {
        self.turns_reading(PageAsk::Source, cx)
    }

    /// Back to the page itself. True when something else was shown.
    pub(in crate::shell) fn end_reading(&mut self, cx: &mut Context<Self>) -> bool {
        let reads = self.open_page_id().is_some() && self.front.tools.reading.is_some();
        let ends = reads && self.ask_page(PageAsk::CloseReading, cx);
        if ends {
            // It is away on the press. The next Escape is for what lay under it.
            std::sync::Arc::make_mut(&mut self.front.tools).reading = None;
        }
        ends
    }

    pub(in crate::shell) fn render_reading(
        &mut self,
        room: Bounds<Pixels>,
        cx: &mut Context<Self>,
    ) -> Option<(AnyElement, Bounds<Pixels>)> {
        let id = self.open_page_id()?;
        let look = cx.look();
        let reading = self.front.tools.reading.clone()?;
        let back = Button::new("reading-back", "Back to the page")
            .size(ButtonSize::Small)
            .on_press(self.on_shell(cx, |this, _, cx| {
                this.end_reading(cx);
            }));
        let body = match reading {
            Reading::Loading => return None,
            Reading::Reader(all) => {
                let title = self.card(id).map(|c| c.title.clone()).unwrap_or_default();
                let site = self.page_address(id);
                let site = site
                    .and_then(|u| crate::media::site(&u))
                    .unwrap_or_default();
                self.reader(&all, title, site, back.into_any_element(), cx)
            }
            Reading::Source { html, truncated } => {
                self.source(html, truncated, back.into_any_element(), cx)
            }
        };
        let el = div()
            .id("reading")
            .absolute()
            .left(room.left())
            .top(room.top())
            .w(room.size.width)
            .h(room.size.height)
            .occlude()
            .overflow_hidden()
            .bg(look.tone.well)
            .text_color(look.ink.primary)
            .child(body)
            .into_any_element();
        Some((el, room))
    }

    fn reader(
        &self,
        all: &[PagePassage],
        title: String,
        site: String,
        back: AnyElement,
        cx: &Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let mut passages = main_ones(all);
        // The page's own title is above already.
        if let Some(first) = passages.first()
            && matches!(first.role, PageRole::Heading(_))
            && title.contains(first.text.trim())
        {
            passages.remove(0);
        }
        let words: usize = passages
            .iter()
            .map(|p| p.text.split_whitespace().count())
            .sum();
        let minutes = (words / 230).max(1);
        let long = format!("{site} · {minutes} min to read");
        let lines = passages.into_iter().map(|p| {
            let el = div().child(p.text.clone());
            match p.role {
                PageRole::Heading(1 | 2) => el
                    .pt(space::s24())
                    .step(text::heading())
                    .text_color(look.ink.primary),
                PageRole::Heading(_) => el
                    .pt(space::s12())
                    .step(text::title())
                    .text_color(look.ink.primary),
                PageRole::ListItem => div()
                    .flex()
                    .gap(space::s12())
                    .step(text::lead())
                    .child(div().flex_none().text_color(look.ink.tertiary).child("•"))
                    .child(div().flex_1().min_w_0().child(p.text.clone())),
                PageRole::Cell => el.step(text::reading()).text_color(look.ink.secondary),
                _ => el.step(text::lead()),
            }
        });
        div()
            .id("reader")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.front.read.scroll)
            .child(
                div()
                    .w(size::reading())
                    .max_w(gpui::relative(0.88))
                    .mx_auto()
                    .pt(space::s32() + space::s24())
                    .pb(space::s32() * 3.)
                    .flex()
                    .flex_col()
                    .gap(space::s16())
                    .child(div().flex().child(back))
                    .child(div().step(text::display()).child(title))
                    .child(
                        div()
                            .step(text::reading())
                            .text_color(look.ink.tertiary)
                            .pb(space::s12())
                            .child(long),
                    )
                    .children(lines),
            )
            .into_any_element()
    }

    fn source(
        &mut self,
        html: Arc<str>,
        truncated: bool,
        back: AnyElement,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let kept = &mut self.front.read.source;
        if kept.as_ref().is_none_or(|(of, _)| !Arc::ptr_eq(of, &html)) {
            *kept = Some((html.clone(), rows_of(&html).into()));
        }
        let rows = kept.as_ref().map(|k| k.1.clone()).unwrap_or_default();
        let look = cx.look();
        let many = rows.iter().filter(|r| r.0.is_some()).count();
        let about = if truncated {
            format!("The first {many} lines")
        } else if many == 1 {
            "1 line".into()
        } else {
            format!("{many} lines")
        };
        let copies = html.clone();
        let copy = Button::new("source-copy", "Copy all")
            .sign(Sign::Copy)
            .size(ButtonSize::Small)
            .on_press(self.on_shell(cx, move |this, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(copies.to_string()));
                this.say(Sign::Copy, "Source copied", None, cx);
            }));
        let count = rows.len();
        let high = text::small().line;
        let list = uniform_list("source", count, move |range, _, cx| {
            let look = cx.look();
            range
                .map(|n| {
                    let (number, at) = rows[n].clone();
                    div()
                        .flex()
                        .h(high)
                        .step(text::small())
                        .font_family(zephium_ui::look::text::mono())
                        .whitespace_nowrap()
                        .child(
                            div()
                                .w(size::app())
                                .flex_none()
                                .pr(space::s16())
                                .text_right()
                                .text_color(look.ink.tertiary)
                                .children(number.map(|n| n.to_string())),
                        )
                        .child(
                            div()
                                .text_color(look.ink.primary)
                                .child(html.get(at).unwrap_or_default().to_owned()),
                        )
                })
                .collect()
        });
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(space::s8())
                    .px(space::s16())
                    .py(space::s12())
                    .child(back)
                    .child(
                        div()
                            .flex_1()
                            .pl(space::s4())
                            .step(text::small())
                            .text_color(look.ink.tertiary)
                            .child(about),
                    )
                    .child(copy),
            )
            .child(list.flex_1().min_h_0().pb(space::s16()))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_line_of_source_goes_on_and_loses_nothing() {
        let long = "ä".repeat(LINE * 2 + 3);
        let html = format!("<html>\r\n{long}\n\n</html>");
        let rows = rows_of(&html);
        let numbers: Vec<_> = rows.iter().map(|r| r.0).collect();
        assert_eq!(numbers, [Some(1), Some(2), None, None, Some(3), Some(4)]);
        let words: String = rows.iter().map(|r| &html[r.1.clone()]).collect();
        assert_eq!(words, format!("<html>{long}</html>"));
    }
}
