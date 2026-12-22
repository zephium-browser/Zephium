//! A piece of work opened in full: the talk at the left, and what came of it
//! at the right.

use gpui::prelude::FluentBuilder as _;
use zephium_ui::material::{Lit as _, Reach, Relief};
use zephium_ui::parts::answer::{self as look, Scale};
use zephium_ui::parts::session::{DiffLines, Head};
use zephium_ui::parts::{Button, ButtonSize, Segment, Segmented, Typed as _};
use zephium_ui::sign::{Glyph, Sign};
use zephium_ui::tokens::{radius, size, space, text, Depth};

use super::layer::{SessionIntent, SessionLayer};
use super::model::File;
use super::words::fading;
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::shell) enum Stage {
    Page,
    Changes,
}

pub(in crate::shell) struct Whole {
    pub card: CardId,
    pub stage: Stage,
    talk: gpui::ScrollHandle,
    show: gpui::ScrollHandle,
    /// The files whose lines are folded away.
    folded: HashSet<usize>,
}

impl Whole {
    pub fn new(card: CardId) -> Self {
        Self {
            card,
            stage: Stage::Changes,
            talk: gpui::ScrollHandle::new(),
            show: gpui::ScrollHandle::new(),
            folded: HashSet::new(),
        }
    }
}

/// How much of the room the talk takes, and the least and most of it.
fn talk(room: f32) -> f32 {
    (room * 0.42).clamp(360., 600.)
}

/// Longer files begin folded.
const LONG: usize = 400;

impl SessionLayer {
    pub(super) fn draw_whole(
        &mut self,
        whole: &Whole,
        view: Rect,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let s = Scale(1.);
        let mut works = std::mem::take(&mut self.works);
        let Some(work) = works.iter_mut().find(|w| w.card == whole.card) else {
            self.works = works;
            return div().into_any_element();
        };
        let card = work.card;
        let page = self.page(card, s, cx);
        let top = super::super::head::bar();
        let head = Head {
            maker: work.maker,
            state: work.mark(self.turning),
            title: work.title.clone(),
            about: work.about(),
            end: Some(
                Button::icon("session-close", Sign::Close, "Back to the canvas")
                    .size(ButtonSize::Small)
                    .on_press({
                        let close = self.tells(|| SessionIntent::Close, cx);
                        move |w, cx| close(w, cx)
                    })
                    .into_any_element(),
            ),
            scale: s,
        };
        let told = self.told(work, &page, false, cx);
        let wide = talk(view.size.x);
        let files = work.files();
        self.works = works;

        let said = div()
            .flex()
            .flex_col()
            .flex_none()
            .h_full()
            .w(px(wide))
            .pl(space::s32())
            .pr(space::s24())
            .child(div().flex_none().pb(space::s16()).child(head))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .id("session-talk")
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&whole.talk)
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(space::s16())
                                    .pt(space::s8())
                                    // The field stands over the last of it.
                                    .pb(px(140.))
                                    .children(told),
                            ),
                    )
                    .child(fading(space::s16(), &look, true)),
            );
        let stage = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .h_full()
            .pr(space::s16())
            .pb(space::s16())
            .child(self.stage(whole, &files, &look, cx));
        div()
            .id("session-whole")
            .occlude()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .flex()
            .pt(top)
            .bg(look.tone.well)
            .child(said)
            .child(stage)
            .into_any_element()
    }

    fn stage(
        &self,
        whole: &Whole,
        files: &[File],
        look: &zephium_ui::tokens::Look,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let layer = cx.weak_entity();
        let at = usize::from(whole.stage == Stage::Page);
        let name = match files.len() {
            0 => "Changes".into(),
            n => format!("Changes {n}"),
        };
        let choice = Segmented::new(
            "session-stage",
            "What to look at",
            vec![
                Segment::new(name).sign(Sign::Rename),
                Segment::new("Page").sign(Sign::Page),
            ],
            at,
        )
        .on_change(move |n, _, cx| {
            let _ = layer.update(cx, |this, cx| {
                if let Some(whole) = &mut this.whole {
                    whole.stage = if n == 1 { Stage::Page } else { Stage::Changes };
                    cx.notify();
                }
            });
        });
        let bar = div()
            .flex()
            .flex_none()
            .items_center()
            .h(size::control_l())
            .mb(space::s12())
            .child(choice);
        let inside = match whole.stage {
            Stage::Changes => self.lines(whole, files, look, cx),
            Stage::Page => div().size_full().into_any_element(),
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(bar)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .bg(look.tone.raised)
                    .shadow(look.shadow(Depth::Card))
                    .overflow_hidden()
                    .child(inside)
                    .lit(radius::card(), look.edge(Relief::Raised, Reach::Panel)),
            )
            .into_any_element()
    }

    /// Every file it changed, one after the other.
    fn lines(
        &self,
        whole: &Whole,
        files: &[File],
        look: &zephium_ui::tokens::Look,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let files = files.iter().enumerate().map(|(i, file)| {
            let lines = super::diff::read(&file.diff);
            let shut = whole.folded.contains(&i) != (lines.len() > LONG);
            let name = file.name();
            let head = div()
                .id(("session-file", i))
                .role(gpui::Role::Button)
                .aria_label(name.clone())
                .aria_expanded(!shut)
                .tab_index(0)
                .cursor_pointer()
                .flex()
                .items_center()
                .gap(space::s8())
                .h(size::control_l())
                .px(space::s12())
                .hover(|el| el.bg(look.fill.quiet_hover))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(whole) = &mut this.whole {
                        if !whole.folded.remove(&i) {
                            whole.folded.insert(i);
                        }
                        cx.notify();
                    }
                }))
                .child(
                    Glyph::new(Sign::Next)
                        .size(size::key_sign())
                        .turned(if shut {
                            0.
                        } else {
                            std::f32::consts::FRAC_PI_2
                        })
                        .color(look.ink.tertiary),
                )
                .child(
                    div()
                        .flex_none()
                        .step(text::label())
                        .text_color(look.ink.primary)
                        .child(name),
                )
                .child(div().flex_1().min_w_0().child(look::words(
                    file.folder(),
                    text::small(),
                    1,
                    look.ink.tertiary,
                    Scale(1.),
                )))
                .child(file.counts.at(Scale(1.)));
            div().flex().flex_col().child(head).when(!shut, |el| {
                el.child(
                    div()
                        .id(("session-lines", i))
                        .overflow_x_scroll()
                        .pb(space::s16())
                        .child(DiffLines {
                            language: file.language(),
                            lines,
                            scale: Scale(1.),
                        }),
                )
            })
        });
        div()
            .id("session-changes")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&whole.show)
            .py(space::s6())
            .children(files.collect::<Vec<_>>())
            .into_any_element()
    }
}
