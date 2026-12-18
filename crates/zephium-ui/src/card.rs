//! Cards: everything in a workspace, at three distances.

use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, px, AnyElement, App, ElementId, InteractiveElement, IntoElement, ParentElement, Pixels,
    RenderOnce, Role, SharedString, StatefulInteractiveElement, Styled, Window,
};

use crate::activity::{AgentState, StateMark};
use crate::button::Handler;
use crate::icon::{Icon, IconName};
use crate::look::{radius, size, space, text, ActiveLook, Elevation};
use crate::style::TextStyled;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardKind {
    Page,
    Note,
    Image,
    Search,
    Answer,
    Agent,
    Video,
    File,
    Task,
}

impl CardKind {
    pub fn icon(self) -> IconName {
        match self {
            Self::Page => IconName::Globe,
            Self::Note => IconName::Note,
            Self::Image => IconName::Image,
            Self::Search => IconName::Search,
            Self::Answer => IconName::Comment,
            Self::Agent => IconName::Task,
            Self::Video => IconName::Play,
            Self::File => IconName::File,
            Self::Task => IconName::Task,
        }
    }
    pub fn word(self) -> &'static str {
        match self {
            Self::Page => "Page",
            Self::Note => "Note",
            Self::Image => "Image",
            Self::Search => "Search",
            Self::Answer => "Answer",
            Self::Agent => "Agent",
            Self::Video => "Video",
            Self::File => "File",
            Self::Task => "Task",
        }
    }
}

/// How far away the card is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardSize {
    /// Close: the whole content.
    Full,
    /// Middle distance: picture, title and one line.
    Simplified,
    /// Zoomed out: a picture and a title that stays readable.
    Far,
}

/// A card. The picture and body are slots the owner fills.
#[derive(IntoElement)]
pub struct Card {
    id: ElementId,
    kind: CardKind,
    title: SharedString,
    source: Option<SharedString>,
    source_icon: Option<IconName>,
    meta: Option<SharedString>,
    summary: Option<SharedString>,
    picture: Option<AnyElement>,
    picture_height: Pixels,
    body: Option<AnyElement>,
    footer: Option<AnyElement>,
    state: Option<AgentState>,
    size: CardSize,
    width: Pixels,
    selected: bool,
    lifted: bool,
    live: bool,
    on_open: Option<Handler>,
}

impl Card {
    pub fn new(id: impl Into<ElementId>, kind: CardKind, title: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            kind,
            title: title.into(),
            source: None,
            source_icon: None,
            meta: None,
            summary: None,
            picture: None,
            picture_height: px(150.),
            body: None,
            footer: None,
            state: None,
            size: CardSize::Full,
            width: px(300.),
            selected: false,
            lifted: false,
            live: false,
            on_open: None,
        }
    }
    /// Where it came from: a site, an agent, a search.
    pub fn source(mut self, icon: IconName, source: impl Into<SharedString>) -> Self {
        self.source_icon = Some(icon);
        self.source = Some(source.into());
        self
    }
    pub fn meta(mut self, meta: impl Into<SharedString>) -> Self {
        self.meta = Some(meta.into());
        self
    }
    /// A line or two shown when the card is simplified or far and has no picture.
    pub fn summary(mut self, summary: impl Into<SharedString>) -> Self {
        self.summary = Some(summary.into());
        self
    }
    pub fn picture(mut self, picture: impl IntoElement, height: Pixels) -> Self {
        self.picture = Some(picture.into_any_element());
        self.picture_height = height;
        self
    }
    pub fn body(mut self, body: impl IntoElement) -> Self {
        self.body = Some(body.into_any_element());
        self
    }
    pub fn footer(mut self, footer: impl IntoElement) -> Self {
        self.footer = Some(footer.into_any_element());
        self
    }
    pub fn state(mut self, state: AgentState) -> Self {
        self.state = Some(state);
        self
    }
    pub fn size(mut self, size: CardSize) -> Self {
        self.size = size;
        self
    }
    pub fn width(mut self, width: Pixels) -> Self {
        self.width = width;
        self
    }
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }
    /// Hovered or being dragged.
    pub fn lifted(mut self, lifted: bool) -> Self {
        self.lifted = lifted;
        self
    }
    /// The page behind the picture is running (an agent works in it).
    pub fn live(mut self, live: bool) -> Self {
        self.live = live;
        self
    }
    pub fn on_open(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_open = Some(Rc::new(handler));
        self
    }
}

const OUTER: Pixels = radius::WINDOW;
const INSET: Pixels = px(6.);

impl RenderOnce for Card {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let p = look.palette;
        let label = format!("{}: {}", self.kind.word(), self.title);
        let base = div()
            .id(self.id)
            .role(Role::Article)
            .aria_label(label)
            .aria_selected(self.selected)
            .w(self.width)
            .flex()
            .flex_col()
            .ui_font()
            .when_some(self.on_open.clone(), |el, h| {
                el.cursor_pointer().on_click(move |e, w, cx| {
                    if e.click_count() >= 2 {
                        h(w, cx)
                    }
                })
            });

        if self.size == CardSize::Far {
            let selected = self.selected;
            let frame = |el: gpui::Div| {
                el.h(self.picture_height)
                    .rounded(radius::PANEL)
                    .overflow_hidden()
                    .border_1()
                    .border_color(if selected { p.accent } else { p.separator })
                    .shadow(look.depth(Elevation::Flat))
            };
            let title = div()
                .text_step(text::TITLE2)
                .semibold()
                .text_color(p.text.primary)
                .clamp_lines(2)
                .child(self.title.clone());
            return match self.picture {
                Some(pic) => base
                    .gap(space::S8)
                    .child(frame(div()).child(pic))
                    .child(
                        div()
                            .flex()
                            .items_start()
                            .gap(space::S6)
                            .when_some(self.state, |el, s| {
                                el.child(div().pt(px(3.)).child(StateMark::new(s)))
                            })
                            .child(div().flex_1().min_w_0().child(title)),
                    )
                    .into_any_element(),
                // Without a picture the card becomes a plate that carries its own title.
                None => base
                    .child(
                        frame(div())
                            .bg(p.surface.content)
                            .p(space::S16)
                            .flex()
                            .flex_col()
                            .gap(space::S6)
                            .child(
                                Icon::new(self.kind.icon())
                                    .size(size::ICON_LARGE)
                                    .color(p.text.tertiary),
                            )
                            .child(div().flex_1())
                            .child(
                                div()
                                    .text_step(text::TITLE1)
                                    .semibold()
                                    .text_color(p.text.primary)
                                    .clamp_lines(3)
                                    .child(self.title),
                            ),
                    )
                    .into_any_element(),
            };
        }

        let full = self.size == CardSize::Full;
        let elevation = if self.lifted {
            Elevation::Popover
        } else {
            Elevation::Flat
        };
        let mut depth = look.depth(elevation);
        if self.selected {
            depth.push(gpui::BoxShadow {
                color: p.accent,
                offset: gpui::point(px(0.), px(0.)),
                blur_radius: px(0.),
                spread_radius: px(2.),
                inset: false,
            });
        }
        let source_row = div()
            .flex()
            .items_center()
            .gap(space::S6)
            .h(px(18.))
            .text_step(text::CALLOUT)
            .text_color(p.text.tertiary)
            .child(
                Icon::new(self.source_icon.unwrap_or(self.kind.icon()))
                    .size(size::ICON_SMALL)
                    .color(p.text.tertiary),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .one_line()
                    .child(self.source.clone().unwrap_or(self.kind.word().into())),
            )
            .when_some(self.state, |el, s| {
                el.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(space::S4)
                        .text_color(if matches!(s, AgentState::Waiting | AgentState::Failed) {
                            s.color(&p)
                        } else {
                            p.text.secondary
                        })
                        .child(StateMark::new(s).size(px(12.)))
                        .child(s.word()),
                )
            })
            .when(self.state.is_none(), |el| {
                el.when_some(self.meta.clone(), |el, m| {
                    el.child(div().flex_none().child(m))
                })
            });

        let picture_absent = self.picture.is_none();
        let picture = self.picture.map(|pic| {
            div()
                .relative()
                .h(self.picture_height)
                .rounded(OUTER - INSET)
                .overflow_hidden()
                .bg(p.control.fill)
                .border_1()
                .border_color(p.separator)
                .child(pic)
                .when(self.live, |el| {
                    el.child(
                        div()
                            .absolute()
                            .top(space::S6)
                            .right(space::S6)
                            .flex()
                            .items_center()
                            .gap(space::S4)
                            .px(space::S6)
                            .h(px(20.))
                            .rounded(radius::CAPSULE)
                            .bg(p.surface.overlay)
                            .shadow(look.depth(Elevation::Flat))
                            .text_step(text::SUBHEAD)
                            .medium()
                            .text_color(p.text.primary)
                            .child(StateMark::new(AgentState::Working).size(px(10.)))
                            .child("Live"),
                    )
                })
        });

        base.p(INSET)
            .rounded(OUTER)
            .bg(p.surface.content)
            .border_1()
            .border_color(if look.is_dark() {
                p.control.border
            } else {
                p.separator
            })
            .shadow(depth)
            .gap(space::S4)
            .children(picture)
            .child(
                div()
                    .px(space::S6)
                    .pt(space::S4)
                    .pb(space::S6)
                    .flex()
                    .flex_col()
                    .gap(space::S4)
                    .child(source_row)
                    .child(
                        div()
                            .text_step(if full { text::TITLE3 } else { text::BODY })
                            .when(full, |el| el.semibold())
                            .when(!full, |el| el.medium())
                            .text_color(p.text.primary)
                            .clamp_lines(2)
                            .child(self.title),
                    )
                    .when(!full && picture_absent, |el| {
                        el.when_some(self.summary, |el, t| {
                            el.child(
                                div()
                                    .text_step(text::CALLOUT)
                                    .text_color(p.text.secondary)
                                    .clamp_lines(2)
                                    .child(t),
                            )
                        })
                    })
                    .when(full, |el| {
                        el.when_some(self.body, |el, body| {
                            el.child(div().pt(space::S4).child(body))
                        })
                        .when_some(self.footer, |el, footer| {
                            el.child(div().pt(space::S6).flex().child(footer))
                        })
                    }),
            )
            .into_any_element()
    }
}

/// A group's label on the canvas: what started it and how many cards it holds.
#[derive(IntoElement)]
pub struct GroupLabel {
    icon: IconName,
    title: SharedString,
    count: Option<usize>,
    state: Option<AgentState>,
}

impl GroupLabel {
    pub fn new(icon: IconName, title: impl Into<SharedString>) -> Self {
        Self {
            icon,
            title: title.into(),
            count: None,
            state: None,
        }
    }
    pub fn count(mut self, count: usize) -> Self {
        self.count = Some(count);
        self
    }
    pub fn state(mut self, state: AgentState) -> Self {
        self.state = Some(state);
        self
    }
}

impl RenderOnce for GroupLabel {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = cx.look().palette;
        div()
            .flex()
            .items_center()
            .gap(space::S6)
            .ui_font()
            .text_step(text::BODY)
            .child(
                Icon::new(self.icon)
                    .size(size::ICON)
                    .color(p.text.secondary),
            )
            .child(div().medium().text_color(p.text.primary).child(self.title))
            .when_some(self.count, |el, c| {
                el.child(div().text_color(p.text.tertiary).child(c.to_string()))
            })
            .when_some(self.state, |el, s| el.child(StateMark::new(s)))
    }
}
