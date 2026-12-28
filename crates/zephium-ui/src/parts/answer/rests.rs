//! The pages an answer rests on, in one quiet line. Each says whose it is, and
//! under the pointer what was taken from it. Those there is no room for are
//! only their marks.

use gpui::StatefulInteractiveElement as _;
use gpui::{div, App, Div, InteractiveElement, ParentElement, SharedString, Styled};

use super::{site_mark, source_name, wide, words, Origin, Scale, Trace};
use crate::parts::Tooltip;
use crate::tokens::{radius, space, text, Look};

pub struct Rested {
    pub page: Origin,
    /// What was taken from it.
    pub took: SharedString,
}

const MARK: f32 = 14.;
/// So many stand there at the most.
const MOST: usize = 14;

/// How many of these names fit in the room, when the others are their marks.
fn named(names: &[f32], room: f32) -> usize {
    let own = MARK + f32::from(space::s6());
    let (name, mark) = (own + f32::from(space::s16()), own);
    (0..=names.len())
        .rev()
        .find(|n| {
            let said: f32 = names[..*n].iter().map(|wide| wide + name).sum();
            said + (names.len() - n) as f32 * mark <= room
        })
        .unwrap_or(0)
}

pub fn rests(
    mut pages: Vec<Rested>,
    room: f32,
    trace: &Trace,
    look: &Look,
    scale: Scale,
    cx: &App,
) -> Div {
    pages.truncate(MOST);
    let step = text::small();
    let wide: Vec<f32> = pages.iter().map(|p| wide(&p.page.site, step, cx)).collect();
    let fit = named(&wide, room);
    div()
        .flex()
        .items_center()
        .children(pages.into_iter().enumerate().map(|(i, rested)| {
            let Rested { page, took } = rested;
            let says = i < fit;
            let ink = match trace.is(Some(page.source)) {
                true => look.ink.primary,
                false => look.ink.tertiary,
            };
            let tip = match (took.is_empty(), says) {
                (false, _) => took,
                (true, _) => page.site.clone(),
            };
            let end = match says {
                true => space::s16(),
                false => space::s6(),
            };
            let el = div()
                .id(("rests", (page.source as usize) << 8 | i))
                .flex()
                .items_center()
                .gap(scale.of(space::s6()))
                .tooltip(move |_, cx| Tooltip::new(tip.clone()).view(cx))
                .child(site_mark(page.icon, &page.site, MARK, look, scale))
                .children(says.then(|| words(page.site.clone(), step, 1, ink, scale)));
            let name = source_name(&page.site, &page.page);
            let corner = scale.of(radius::mark());
            let el = trace.wire(el, Some(page.source), name, corner, look);
            div().flex_none().pr(scale.of(end)).child(el)
        }))
}

#[test]
fn those_without_room_are_only_their_marks() {
    assert_eq!(named(&[60., 60., 60.], 400.), 3);
    assert_eq!(named(&[60., 60., 60.], 230.), 2);
    assert_eq!(named(&[60., 60., 60.], 40.), 0);
    assert_eq!(named(&[], 40.), 0);
}
