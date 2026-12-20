//! A link set against the final line, including when a paragraph wraps.
use super::*;
use gpui::{AnyElement, IntoElement, StyledText};

pub fn citation(n: Cite, passage: SharedString, trace: &Trace, look: &Look) -> Stateful<Div> {
    let ink = look.ink.primary;
    let fill = look.fill.quiet_hover;
    let name = format!("Source {n}, {passage}").into();
    let mark = div()
        .id(("citation", n as usize))
        .flex_none()
        .size(text::reading().line)
        .flex()
        .items_center()
        .justify_center()
        .step(text::small())
        .text_color(look.ink.tertiary)
        .hover(move |el| el.bg(fill).text_color(ink))
        .tooltip(move |_, cx| {
            super::super::Tooltip::new(passage.clone())
                .wrapped()
                .view(cx)
        })
        .child(n.to_string());
    trace.wire(mark, Some(n), name, radius::mark(), look)
}

pub fn cited_text(words: SharedString, marks: Vec<AnyElement>, look: &Look) -> Div {
    let reading = text::reading();
    let body = div()
        .relative()
        .step(reading)
        .text_color(look.ink.secondary);
    if marks.is_empty() {
        return body.child(words);
    }
    let width = reading.line * marks.len() as f32;
    let links = div().flex().flex_wrap().children(marks);
    if width > reading.line * 3. || words.is_empty() {
        return body.child(words).child(links);
    }
    let end = words.len();
    let text = StyledText::new(words);
    let layout = text.layout().clone();
    // Reserve room for the links. Use the actual shaped line, so a change
    // of font or width never needs a second measure or another frame.
    body.pr(width).child(text).child(
        gpui::canvas(
            move |bounds, window, cx| {
                let at = layout.position_for_index(end)?;
                let mut element = links.w(width).into_any_element();
                element.prepaint_as_root(at, bounds.size.into(), window, cx);
                Some(element)
            },
            |_, links, window, cx| {
                if let Some(mut links) = links {
                    links.paint(window, cx);
                }
            },
        )
        .absolute()
        .inset_0(),
    )
}
