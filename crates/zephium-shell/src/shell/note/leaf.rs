//! A note as it is read on the canvas: the same lines as in the note beside it,
//! as near as the canvas is.

use std::ops::Range;
use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, AnyElement, Context, Div, FontWeight, HighlightStyle, InteractiveElement as _,
    IntoElement as _, ParentElement as _, RenderImage, Styled, StyledImage as _,
};
use zephium_core::product::CardId;
use zephium_host::product::words::{self, Kind, Words};
use zephium_ui::parts::answer::{site_mark, Scale};
use zephium_ui::parts::inline::RopeExt as _;
use zephium_ui::parts::{Check, Checked, Typed as _};
use zephium_ui::sign::{Glyph, Sign};
use zephium_ui::tokens::{line, radius, size, space, text, ActiveLook as _, Near};

use super::{note_step, NoteView};

/// A picture kept in the words of a note.
pub(super) struct Kept {
    data: String,
    image: Option<Arc<RenderImage>>,
    reads: Option<gpui::Task<()>>,
}

/// Pictures lie in a note as very long words. Who writes sees their place.
pub(super) fn fold(text: &str, kept: &mut Vec<Kept>) -> Option<String> {
    let mut out = None;
    let mut rest = text;
    while let Some((before, after)) = rest.split_once("](data:image/") {
        let Some((data, after)) = after.split_once(')') else {
            break;
        };
        kept.push(Kept {
            data: format!("data:image/{data}"),
            image: None,
            reads: None,
        });
        let out: &mut String = out.get_or_insert_default();
        out.push_str(before);
        out.push_str(&format!("](picture:{})", kept.len()));
        rest = after;
    }
    out.map(|out| out + rest)
}

pub(super) fn unfold(mut text: String, kept: &[Kept]) -> String {
    for (i, picture) in kept.iter().enumerate() {
        let place = format!("](picture:{})", i + 1);
        if text.contains(&place) {
            text = text.replace(&place, &format!("]({})", picture.data));
        }
    }
    text
}

/// The marks the next line of a list begins with. `None` where the line is no
/// list, and nothing where the list is over.
pub(super) fn goes_on(line: &str) -> Option<String> {
    let lead = words::lead(line);
    if line[lead.mark.len()..].trim().is_empty() {
        return matches!(lead.kind, Kind::Bullet | Kind::Number(_) | Kind::Check(_))
            .then(String::new);
    }
    match lead.kind {
        Kind::Bullet => Some(lead.mark.to_owned()),
        Kind::Check(_) => Some(lead.mark.replace(['x', 'X'], " ")),
        Kind::Number(n) => {
            let number = n.to_string();
            Some(lead.mark.replacen(&number, &(n + 1).to_string(), 1))
        }
        _ => None,
    }
}

impl NoteView {
    /// The lines of it, as many as can be seen.
    pub(super) fn leaf(&mut self, near: Near, cx: &mut Context<Self>) -> AnyElement {
        let body = self.state.read(cx).text().clone();
        let head = self.head.as_ref().map(|h| h.read(cx).value());
        let (rows, most) = if self.whole { (256, 64) } else { (16, 4) };
        // A column wraps between lines. Only its first one is inside the card,
        // so a part of a last line never stands at the edge.
        let mut leaf = div()
            .size_full()
            .flex()
            .flex_wrap()
            .flex_col()
            .overflow_hidden()
            .gap(near.of(space::s2()));
        if let Some(head) = head.filter(|head| !head.trim().is_empty()) {
            let step = near.step(text::heading());
            leaf = leaf.child(
                div()
                    .w_full()
                    .flex_none()
                    .lines(2)
                    .step(step)
                    .pb(near.of(space::s8()))
                    .child(head),
            );
        }
        let mut code = false;
        for row in 0..body.lines_len().min(rows) {
            let source = body.slice_line(row);
            let source: String = source.chars().take(128 * most).collect();
            if words::fence(&source) {
                code = !code;
                leaf = leaf.child(div().flex_none().h(near.of(space::s4())));
                continue;
            }
            leaf = leaf.child(if code {
                div()
                    .w_full()
                    .flex_none()
                    .step(near.step(text::small()))
                    .font_family(zephium_ui::look::text::mono())
                    .lines(most)
                    .child(source)
                    .into_any_element()
            } else {
                self.leaf_line(row, &source, near, most, cx)
            });
        }
        leaf.into_any_element()
    }

    fn leaf_line(
        &mut self,
        row: usize,
        source: &str,
        near: Near,
        most: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let whole = || div().w_full().flex_none();
        if source.trim().is_empty() {
            return whole().h(near.of(space::s4())).into_any_element();
        }
        if source.trim_end() == "---" {
            return whole()
                .my(near.of(space::s8()))
                .h(line::edge())
                .bg(look.ink.faint)
                .into_any_element();
        }
        if let Some(cells) = words::cells(source) {
            if words::rule(source) {
                return div().into_any_element();
            }
            let cells = cells.into_iter().map(|cell| {
                let words = Words::read(&source[cell], |_| None);
                div().flex_1().min_w_0().lines(1).child(said(&words, &look))
            });
            return whole()
                .flex()
                .gap(near.of(space::s8()))
                .py(near.of(space::s4()))
                .border_b_1()
                .border_color(look.ink.faint)
                .step(near.step(text::body()))
                .children(cells)
                .into_any_element();
        }
        let mark = words::lead(source);
        let words = Words::read(&source[mark.mark.len()..], |url| self.name_of(url));
        let picture = words.runs().find(|(_, form)| form.picture);
        let picture = picture.and_then(|(_, form)| form.link.as_ref());
        if let Some(link) = picture {
            // As wide as the words, and a high one is cut to a wide place,
            // which it has before it is read.
            let picture = self.picture_of(&link.to, cx);
            let shape = picture.as_deref().map_or(1.6, crate::media::aspect);
            let mut place = whole()
                .relative()
                .my(near.of(space::s4()))
                .rounded(near.of(radius::row()))
                .overflow_hidden()
                .bg(look.fill.quiet);
            place.style().aspect_ratio = Some(shape.max(1.3));
            return place
                .children(picture.map(|picture| {
                    gpui::img(picture)
                        .absolute()
                        .inset_0()
                        .size_full()
                        .rounded(near.of(radius::row()))
                        .object_fit(gpui::ObjectFit::Cover)
                }))
                .into_any_element();
        }
        if mark.kind == Kind::Text
            && let Some(to) = lone_link(&words)
            && let Some(row) = self.leaf_link(&to, words.text(), near, cx)
        {
            return row;
        }
        let step = near.step(note_step(source));
        let said = said(&words, &look);
        let text = div().flex_1().min_w_0().lines(most).child(said);
        let before = |el: Div| {
            el.flex_none()
                .min_w(near.of(size::icon_m()))
                .h(step.line)
                .flex()
                .items_center()
        };
        let list = |mark: &words::Lead| {
            whole()
                .flex()
                .gap(near.of(space::s8()))
                .pl(near.of(size::icon_l()) * mark.deep as f32)
                .step(step)
        };
        match mark.kind {
            Kind::Text | Kind::Head(_) => whole()
                .step(step)
                .when(matches!(mark.kind, Kind::Head(_)), |el| {
                    el.pt(near.of(space::s6()))
                })
                .child(text)
                .into_any_element(),
            Kind::Quote => whole()
                .step(step)
                .pl(near.of(space::s12()))
                .border_l_2()
                .border_color(look.ink.faint)
                .text_color(look.ink.secondary)
                .child(text)
                .into_any_element(),
            Kind::Bullet => list(&mark)
                .child(
                    before(div()).justify_center().child(
                        div()
                            .size(near.of(space::s4()))
                            .rounded_full()
                            .bg(look.ink.tertiary),
                    ),
                )
                .child(text)
                .into_any_element(),
            Kind::Number(n) => list(&mark)
                .child(
                    before(div())
                        .text_color(look.ink.secondary)
                        .child(format!("{n}.")),
                )
                .child(text)
                .into_any_element(),
            Kind::Check(done) => {
                // A task ticks where tasks are: here it would only say so.
                let task = words.runs().any(|(_, form)| {
                    let to = form.link.as_ref().map(|link| link.to.as_str());
                    to.is_some_and(|to| to.starts_with("task:"))
                });
                let this = cx.weak_entity();
                let state = if done { Checked::Yes } else { Checked::No };
                let mut check = Check::new(("tick", row), words.text().to_owned(), state)
                    .bare()
                    .in_list()
                    .near(near);
                if !task {
                    check = check.on_change(move |done, window, cx| {
                        let _ = this.update(cx, |this, cx| this.tick(row, done, window, cx));
                    });
                }
                // The canvas takes no card along that was pressed here.
                let check = div()
                    .when(!task, |el| {
                        el.on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    })
                    .child(check);
                list(&mark)
                    .child(before(div()).child(check))
                    .child(text.when(done, |el| el.text_color(look.ink.tertiary)))
                    .into_any_element()
            }
        }
    }

    /// A page or a task with a line of its own.
    fn leaf_link(
        &self,
        to: &str,
        name: &str,
        near: Near,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let look = cx.look();
        let side = near.of(size::icon_l());
        let sign = |sign| {
            Glyph::new(sign)
                .size(near.of(size::icon_m()))
                .color(look.ink.tertiary)
                .into_any_element()
        };
        let board = self.board.upgrade()?;
        let board = board.try_borrow().ok()?;
        let (front, name, under) =
            match to.split_once(':')? {
                ("page", id) => {
                    let id = CardId::parse(id)?;
                    let face = board.faces.get(&id)?;
                    let front = match board.icon(id, None) {
                        Some(icon) => site_mark(Some(icon), f32::from(side), &look, Scale(1.))
                            .into_any_element(),
                        None => sign(Sign::Page),
                    };
                    (front, face.title.to_string(), None)
                }
                ("http" | "https", _) => {
                    let site = crate::media::site(to);
                    let icon = site.as_deref().and_then(|site| board.site_icon(site));
                    let front = match icon {
                        Some(icon) => site_mark(Some(icon), f32::from(side), &look, Scale(1.))
                            .into_any_element(),
                        None => sign(Sign::Page),
                    };
                    let site = crate::media::site_name(to);
                    (front, name.to_owned(), site.filter(|site| site != name))
                }
                ("task", _) => (sign(Sign::Done), name.to_owned(), None),
                _ => return None,
            };
        Some(
            div()
                .w_full()
                .flex_none()
                .my(near.of(space::s4()))
                .h(near.of(size::table_row()))
                .px(near.of(space::s12()))
                .flex()
                .items_center()
                .gap(near.of(space::s8()))
                .bg(look.fill.quiet)
                .rounded(near.of(radius::row()))
                .child(front)
                .child(
                    div()
                        .min_w_0()
                        .one_line()
                        .step(near.step(text::label()))
                        .child(name),
                )
                .children(under.map(|site| {
                    div()
                        .flex_none()
                        .step(near.step(text::small()))
                        .text_color(look.ink.tertiary)
                        .child(site)
                }))
                .into_any_element(),
        )
    }

    /// What a page is called on the board it lies on.
    fn name_of(&self, url: &str) -> Option<String> {
        let id = CardId::parse(url.strip_prefix("page:")?)?;
        let board = self.board.upgrade()?;
        let board = board.try_borrow().ok()?;
        let title = &board.faces.get(&id)?.title;
        (!title.is_empty()).then(|| title.to_string())
    }

    fn picture_of(&mut self, to: &str, cx: &mut Context<Self>) -> Option<Arc<RenderImage>> {
        match to.split_once(':')? {
            ("image", id) => {
                let board = self.board.upgrade()?;
                let board = board.try_borrow().ok()?;
                board.media.picture(CardId::parse(id)?)
            }
            ("picture", n) => {
                let n = n.parse::<usize>().ok()?.checked_sub(1)?;
                let kept = self.kept.get_mut(n)?;
                if kept.image.is_none() && kept.reads.is_none() {
                    let data = kept.data.clone();
                    let read = cx.background_executor().spawn(async move {
                        use base64::Engine as _;
                        let (_, data) = data.split_once(";base64,")?;
                        let bytes = base64::engine::general_purpose::STANDARD
                            .decode(data)
                            .ok()?;
                        crate::media::decode(&bytes, 1024).map(Arc::new)
                    });
                    kept.reads = Some(cx.spawn(async move |this, cx| {
                        let image = read.await;
                        let _ = this.update(cx, |this, cx| {
                            if let Some(kept) = this.kept.get_mut(n) {
                                kept.image = image;
                                cx.notify();
                            }
                        });
                    }));
                }
                kept.image.clone()
            }
            _ => None,
        }
    }

    /// Gives back what its pictures hold.
    pub(super) fn let_go(&mut self, cx: &mut gpui::App) {
        for kept in self.kept.drain(..) {
            if let Some(image) = kept.image {
                cx.drop_image(image, None);
            }
        }
    }
}

/// Where a line leads that is nothing but a link.
fn lone_link(words: &Words) -> Option<String> {
    let mut runs = words.runs();
    let (_, form) = runs.next()?;
    let link = form.link.as_ref()?;
    runs.next().is_none().then(|| link.to.clone())
}

/// Words with their bold, their code and their links.
fn said(words: &Words, look: &zephium_ui::tokens::Look) -> gpui::StyledText {
    let faces = words
        .runs()
        .filter(|(_, form)| **form != Default::default())
        .map(|(run, form)| -> (Range<usize>, HighlightStyle) {
            let style = HighlightStyle {
                font_weight: form.bold.then_some(FontWeight::BOLD),
                font_style: form.italic.then_some(gpui::FontStyle::Italic),
                background_color: form.code.then_some(look.fill.quiet),
                strikethrough: form.strike.then_some(gpui::StrikethroughStyle {
                    thickness: line::edge(),
                    color: None,
                }),
                underline: form.link.is_some().then_some(gpui::UnderlineStyle {
                    thickness: line::edge(),
                    color: Some(look.ink.tertiary),
                    ..Default::default()
                }),
                ..Default::default()
            };
            (run, style)
        })
        .collect::<Vec<_>>();
    gpui::StyledText::new(words.text().to_owned()).with_highlights(faces)
}

#[test]
fn a_picture_keeps_its_place_and_its_data() {
    let text = "One\n![Sky](data:image/png;base64,QUJD)\nTwo ![](data:image/jpeg;base64,REVG)";
    let mut kept = Vec::new();
    let short = fold(text, &mut kept).unwrap();
    assert_eq!(short, "One\n![Sky](picture:1)\nTwo ![](picture:2)");
    assert_eq!(unfold(short, &kept), text);
    assert!(fold("no picture (data:image/)", &mut Vec::new()).is_none());
}

#[test]
fn a_list_goes_on_until_a_line_of_it_is_empty() {
    let next = |line| goes_on(line);
    assert_eq!(next("- milk").as_deref(), Some("- "));
    assert_eq!(next("- [x] milk").as_deref(), Some("- [ ] "));
    assert_eq!(next("  9. milk").as_deref(), Some("  10. "));
    assert_eq!(next("- [ ] ").as_deref(), Some(""));
    assert_eq!(next("milk"), None);
}
