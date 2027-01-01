use std::cell::Cell;
use std::rc::Rc;
use std::time::Instant;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    canvas, div, point, px, size as area, AccessibleAction, AnyView, App, AppContext as _, Bounds,
    Context, ElementId, InteractiveElement, IntoElement, MouseButton, ParentElement, Pixels, Point,
    Render, RenderOnce, Role, SharedString, StatefulInteractiveElement, Styled, Window,
};

use super::flyout::{panel, From, Line, Places};
use super::slip::{Ground, Place, Slip};
use super::{
    held, release, Avatar, Changed, Handler, Held, KeyHint, Lead, Pointer, Release, Touch, Typed,
};
use crate::material::{Lit, Reach, Relief};
use crate::movement::{Arrival, Shown};
use crate::sign::{Glyph, Sign};
use crate::tokens::{motion, opacity, radius, size, space, text, ActiveLook, Depth};

pub(crate) mod width;

/// One line of a menu.
#[derive(IntoElement)]
pub struct MenuItem {
    id: ElementId,
    name: SharedString,
    sign: Option<Sign>,
    /// Whose line it is, in place of a sign.
    avatar: Option<Avatar>,
    /// The picture of the site it stands for.
    picture: Option<std::sync::Arc<gpui::RenderImage>>,
    /// A mark of its own, in place of a sign.
    lead: Option<gpui::AnyElement>,
    /// What it comes to, like the day a word stands for.
    end: Option<SharedString>,
    /// More about it, under its name.
    about: Option<SharedString>,
    keys: Option<SharedString>,
    ticked: bool,
    submenu: bool,
    /// What it opens beside itself.
    inside: Option<Box<Menu>>,
    danger: bool,
    /// Set by a menu that keeps one highlight for the pointer and the keys.
    active: Option<bool>,
    /// Set by a menu that picks for its lines: what a screen reader presses.
    asked: Option<Handler>,
    place: Option<(Place, u128)>,
    /// What else can be done with it, at its end.
    also: Option<Also>,
    tall: bool,
    held: Held,
    press: Option<Handler>,
}

/// A second thing a line does, which leaves the menu open.
struct Also {
    sign: Sign,
    name: SharedString,
    on: bool,
    press: Handler,
}

held!(MenuItem);

impl MenuItem {
    pub fn new(id: impl Into<ElementId>, name: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            sign: None,
            avatar: None,
            picture: None,
            lead: None,
            end: None,
            about: None,
            keys: None,
            ticked: false,
            submenu: false,
            inside: None,
            danger: false,
            active: None,
            asked: None,
            place: None,
            also: None,
            tall: false,
            held: Held::default(),
            press: None,
        }
    }
    pub fn sign(mut self, sign: Sign) -> Self {
        self.sign = Some(sign);
        self
    }
    /// The person or profile it stands for.
    pub fn avatar(mut self, avatar: Avatar) -> Self {
        self.avatar = Some(avatar.size(size::badge()));
        self
    }
    /// A site's own picture, in place of a sign.
    pub fn picture(mut self, picture: Option<std::sync::Arc<gpui::RenderImage>>) -> Self {
        self.picture = picture;
        self
    }
    pub fn lead(mut self, lead: impl IntoElement) -> Self {
        self.lead = Some(lead.into_any_element());
        self
    }
    pub fn end(mut self, end: impl Into<SharedString>) -> Self {
        self.end = Some(end.into());
        self
    }
    /// A line under its name.
    pub fn about(mut self, about: impl Into<SharedString>) -> Self {
        self.about = Some(about.into());
        self
    }
    fn height(&self, tall: bool) -> Pixels {
        match (&self.about, tall) {
            (Some(_), _) => size::menu_about(),
            (None, true) => size::menu_tall(),
            (None, false) => size::menu_row(),
        }
    }
    pub fn keys(mut self, keys: impl Into<SharedString>) -> Self {
        self.keys = Some(keys.into());
        self
    }
    pub fn ticked(mut self) -> Self {
        self.ticked = true;
        self
    }
    pub fn submenu(mut self) -> Self {
        self.submenu = true;
        self
    }
    /// Opens `menu` beside itself.
    pub fn opens(mut self, menu: Menu) -> Self {
        self.submenu = true;
        self.inside = Some(Box::new(menu));
        self
    }
    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }
    /// A small button at its end, `on` while what it does holds. The menu
    /// stays open; the keyboard presses it with the right arrow.
    pub fn also(
        mut self,
        sign: Sign,
        name: impl Into<SharedString>,
        on: bool,
        press: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        self.also = Some(Also {
            sign,
            name: name.into(),
            on,
            press: Rc::new(press),
        });
        self
    }
    pub fn on_press(mut self, press: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.press = Some(Rc::new(press));
        self
    }
}

impl RenderOnce for MenuItem {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let touch = Touch::new(&self.id, self.held, window, cx);
        let here = self
            .active
            .unwrap_or_else(|| touch.pointer(cx) != Pointer::Away || touch.shows_focus(window));
        let words = if self.danger {
            look.status.bad.text
        } else {
            look.ink.primary
        };
        let sign_ink = match (self.danger, here) {
            (true, _) => words,
            (_, true) => look.ink.primary,
            _ => look.ink.secondary,
        };
        let corner = radius::inner(radius::card(), size::menu_pad());
        let slides = self.place.is_some();
        let high = self.height(self.tall);
        let also = self.also.map(|also| {
            let press = also.press;
            // The line under it would hear the press as its own.
            div()
                .flex_none()
                .mr(-space::s4())
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_mouse_up(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(Mark {
                    id: (self.id.clone(), "also").into(),
                    sign: also.sign,
                    name: also.name,
                    on: also.on,
                    near: here,
                    press,
                })
        });
        let el = div()
            .id(self.id)
            .role(Role::MenuItem)
            .aria_label(self.name.clone())
            .relative()
            .flex()
            .items_center()
            .gap(space::s8())
            .h(high)
            .px(space::s8())
            .rounded(corner)
            .when(here && !slides, |el| {
                el.bg(match (self.danger, look.is_dark()) {
                    (true, _) => look.status.bad.wash,
                    (false, true) => look.fill.quiet_hover,
                    (false, false) => look.fill.quiet,
                })
            })
            .when_some(self.place.filter(|_| here), |el, (place, row)| {
                el.child(place.here(row))
            })
            .step(text::body())
            .text_color(words)
            .whitespace_nowrap()
            .when(self.held.disabled, |el| el.opacity(opacity::disabled()))
            .when_some(self.asked, |el, asked| {
                el.on_a11y_action(AccessibleAction::Click, move |_, window, cx| {
                    asked(window, cx)
                })
            })
            .when_some(self.sign, |el, sign| {
                el.child(Glyph::new(sign).size(size::icon_m()).color(sign_ink))
            })
            .children(self.avatar.map(|avatar| {
                // In a sign's place, so the names stand under each other.
                div()
                    .flex()
                    .flex_none()
                    .justify_center()
                    .w(size::icon_m())
                    .child(avatar)
            }))
            .children(self.picture.map(|picture| {
                div()
                    .flex()
                    .flex_none()
                    .justify_center()
                    .w(size::icon_m())
                    .child(super::marks::site(picture))
            }))
            .children(self.lead.map(|lead| {
                div()
                    .flex()
                    .flex_none()
                    .justify_center()
                    .w(size::icon_m())
                    .child(lead)
            }))
            .child(match self.about {
                None => div().min_w_0().one_line().child(self.name),
                Some(about) => div()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .child(div().one_line().step(text::label()).child(self.name))
                    .child(
                        div()
                            .one_line()
                            .step(text::small())
                            .text_color(look.ink.tertiary)
                            .child(about),
                    ),
            })
            .child(div().flex_1().min_w(space::s16()))
            .children(self.end.map(|end| {
                div()
                    .min_w_0()
                    .one_line()
                    .step(text::small())
                    .text_color(look.ink.tertiary)
                    .child(end)
            }))
            .when(self.ticked, |el| {
                el.child(
                    Glyph::new(Sign::Tick)
                        .size(size::icon_m())
                        .color(look.ink.primary),
                )
            })
            .when_some(self.keys, |el, keys| el.child(KeyHint(keys)))
            .when(self.submenu, |el| {
                el.child(
                    Glyph::new(Sign::Next)
                        .size(size::icon_s())
                        .color(look.ink.tertiary),
                )
            })
            .children(also);
        touch.wire(el, self.press)
    }
}

/// The small mark at a line's end, bright while it is on.
#[derive(IntoElement)]
struct Mark {
    id: ElementId,
    sign: Sign,
    name: SharedString,
    on: bool,
    /// The line it stands in is the active one.
    near: bool,
    press: Handler,
}

impl RenderOnce for Mark {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let touch = Touch::new(&self.id, Held::default(), window, cx);
        let warm = touch.warm(window, cx);
        let rest = match (self.on, self.near) {
            (true, _) => look.ink.primary,
            (_, true) => look.ink.tertiary,
            _ => look.ink.faint,
        };
        let name = self.name.clone();
        let el = div()
            .id(self.id)
            .role(Role::Button)
            .aria_label(self.name)
            .flex()
            .items_center()
            .justify_center()
            .size(size::control_s())
            .rounded(radius::groove())
            .bg(warm.tone(
                gpui::transparent_black(),
                look.fill.quiet_hover,
                look.fill.quiet_pressed,
            ))
            .tooltip(move |_, cx| Tooltip::new(name.clone()).view(cx))
            .child(Glyph::new(self.sign).size(size::icon_s()).color(warm.tone(
                rest,
                look.ink.primary,
                look.ink.primary,
            )));
        touch.wire(el, Some(self.press))
    }
}

/// What stands over a group: words, a mark before them, and what is said at
/// their end.
struct Title {
    words: SharedString,
    lead: Option<Lead>,
    end: Option<SharedString>,
}

/// A group's title and its lines.
type Lines = (Option<Title>, Vec<MenuItem>);

/// A menu's panel. Groups are told apart by room, with a quiet title where
/// one helps.
#[derive(IntoElement)]
pub struct Menu {
    id: ElementId,
    width: Pixels,
    measured: Option<Pixels>,
    /// Whose menu it is.
    head: Option<Box<(Avatar, SharedString, SharedString)>>,
    groups: Vec<Lines>,
    tall: bool,
    /// Something of its own under the lines, and how high it is.
    foot: Option<(Pixels, gpui::AnyElement)>,
    shown: Shown,
    from: From,
    guide: Option<Guide>,
    /// Hears a line that was chosen with the pointer.
    picked: Option<(Rc<Cell<Release>>, Changed<usize>)>,
    /// Hears where each line lies.
    tells: Option<Places>,
}

/// The one highlight of a menu in use.
struct Guide {
    active: Option<usize>,
    /// The pointer put it there, so it does not slide.
    at_once: bool,
    moved: Changed<usize>,
}

impl Menu {
    pub fn new(id: impl Into<ElementId>, width: Pixels) -> Self {
        Self {
            id: id.into(),
            width,
            measured: None,
            head: None,
            groups: Vec::new(),
            tall: false,
            foot: None,
            shown: Shown::WHOLE,
            from: From::default(),
            guide: None,
            picked: None,
            tells: None,
        }
    }
    /// A person at its top: the name and a line about it.
    pub fn head(
        mut self,
        avatar: Avatar,
        name: impl Into<SharedString>,
        about: impl Into<SharedString>,
    ) -> Self {
        self.head = Some(Box::new((avatar, name.into(), about.into())));
        self
    }
    /// Its lines get more room, for the few things that matter.
    pub fn tall_lines(mut self) -> Self {
        self.tall = true;
        self
    }
    /// How high it comes out, to place it above something.
    pub fn tall(&self) -> Pixels {
        self.height()
    }
    pub fn group(mut self, items: Vec<MenuItem>) -> Self {
        self.groups.push((None, items));
        self
    }
    pub fn titled(self, title: impl Into<SharedString>, items: Vec<MenuItem>) -> Self {
        self.titled_by(None, title.into(), None, items)
    }
    /// The same with something to know at the title's end.
    pub fn titled_end(
        self,
        title: impl Into<SharedString>,
        end: impl Into<SharedString>,
        items: Vec<MenuItem>,
    ) -> Self {
        self.titled_by(None, title.into(), Some(end.into()), items)
    }
    fn titled_by(
        mut self,
        lead: Option<Lead>,
        words: SharedString,
        end: Option<SharedString>,
        items: Vec<MenuItem>,
    ) -> Self {
        self.groups.push((Some(Title { words, lead, end }), items));
        self
    }
    pub fn titled_with(
        self,
        lead: Lead,
        title: impl Into<SharedString>,
        items: Vec<MenuItem>,
    ) -> Self {
        self.titled_by(Some(lead), title.into(), None, items)
    }
    /// Under its lines, `height` high. What is pressed in it does not close
    /// the menu.
    pub fn foot(mut self, height: Pixels, foot: impl IntoElement) -> Self {
        self.foot = Some((height, foot.into_any_element()));
        self
    }
    /// What there is to know before one is chosen, in whole sentences.
    pub fn says(self, sentences: &[&'static str], cx: &App) -> Self {
        let step = text::small();
        let wide = self.width - size::menu_pad() * 2. - space::s8() * 2.;
        let font = gpui::font(text::family());
        let lines = sentences.iter().map(|words| {
            let mut wrap = cx.text_system().line_wrapper(font.clone(), step.size);
            let words = [gpui::LineFragment::text(words)];
            let breaks = wrap.wrap_line(&words, wide, gpui::IndentAdjustment::NoIndent);
            breaks.count() + 1
        });
        let lines: usize = lines.sum();
        let between = space::s6() * sentences.len().saturating_sub(1) as f32;
        let all = div()
            .flex()
            .flex_col()
            .gap(space::s6())
            .px(space::s8())
            .step(step)
            .text_color(cx.look().ink.tertiary)
            .children(sentences.iter().map(|words| div().child(*words)));
        // A little more than it takes, so that nothing is cut below.
        self.foot(step.line * lines as f32 + between + space::s4(), all)
    }
    /// How far it has come out of its button.
    pub fn shown(mut self, shown: Shown) -> Self {
        self.shown = shown;
        self
    }
    /// Keeps one highlight, on the line `active`. `moved` hears which line the
    /// pointer comes to.
    pub fn guided(
        mut self,
        active: Option<usize>,
        at_once: bool,
        moved: impl Fn(usize, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.guide = Some(Guide {
            active,
            at_once,
            moved: Rc::new(moved),
        });
        self
    }

    pub(super) fn from(mut self, from: From) -> Self {
        self.from = from;
        self
    }
    /// `release` says whether letting go over a line takes it.
    pub(super) fn picked(
        mut self,
        release: Rc<Cell<Release>>,
        picked: impl Fn(usize, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.picked = Some((release, Rc::new(picked)));
        self
    }
    /// How wide and high it comes out in `window`.
    pub(super) fn size(&mut self, window: &mut Window) -> (Pixels, Pixels) {
        // A long one scrolls inside the window.
        let most = window.viewport_size().height - space::s8() * 2.;
        (self.fitted_width(window), self.height().min(most))
    }
    pub(super) fn tells(mut self, places: Places) -> Self {
        self.tells = Some(places);
        self
    }
    /// Its lines as the keyboard sees them.
    pub(super) fn lines(&self) -> Vec<Line> {
        self.groups
            .iter()
            .flat_map(|(_, items)| items)
            .map(|item| Line {
                press: item.press.clone(),
                disabled: item.held.disabled,
                also: item.also.as_ref().map(|also| also.press.clone()),
                inside: item.inside.as_ref().map_or_else(Vec::new, |m| m.lines()),
            })
            .collect()
    }
    pub(super) fn take_inside(&mut self, line: usize) -> Option<Menu> {
        self.groups
            .iter_mut()
            .flat_map(|(_, items)| items)
            .nth(line)
            .and_then(|item| item.inside.take())
            .map(|menu| *menu)
    }

    fn title(lead: Option<&Lead>) -> Pixels {
        let line = text::caption().line;
        if lead.is_some() {
            line.max(size::icon_m())
        } else {
            line
        }
    }

    fn height(&self) -> Pixels {
        let mut height = size::menu_pad() * 2.;
        if self.head.is_some() {
            height += size::table_row() + space::s4();
        }
        for (i, (title, items)) in self.groups.iter().enumerate() {
            if i > 0 {
                height += space::s8();
            }
            if let Some(title) = title {
                height += space::s6() + Self::title(title.lead.as_ref()) + space::s2();
            }
            for item in items {
                height += item.height(self.tall);
            }
        }
        if let Some((foot, _)) = &self.foot {
            height += space::s8() + *foot;
        }
        height
    }
}

impl RenderOnce for Menu {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let (wide, high) = self.size(window);
        let whole = area(wide, high);
        let place = Place::default();
        let danger = self.guide.as_ref().is_some_and(|guide| {
            let mut lines = self.groups.iter().flat_map(|(_, items)| items);
            guide
                .active
                .and_then(|at| lines.nth(at))
                .is_some_and(|item| item.danger)
        });
        let slip = self.guide.as_ref().map(|guide| {
            Slip::new(
                (self.id.clone(), "slip"),
                &place,
                radius::inner(radius::card(), size::menu_pad()),
            )
            .ground(if danger { Ground::Danger } else { Ground::Menu })
            .at_once(guide.at_once)
        });
        let mut line = 0;
        let tall = self.tall;
        let mut guided = |mut item: MenuItem| {
            let at = line;
            line += 1;
            item.tall = tall;
            let Some(guide) = &self.guide else {
                return item.into_any_element();
            };
            let off = item.held.disabled;
            item.active = Some(guide.active == Some(at) && !off);
            item.place = Some((place.clone(), at as u128));
            let moved = guide.moved.clone();
            let tells = self.tells.clone();
            // The menu picks; the line itself would pick a second time.
            if self.picked.is_some() {
                item.press = None;
            }
            let picked = self.picked.clone().filter(|_| !off);
            item.asked = picked.clone().map(|(_, picked)| -> Handler {
                Rc::new(move |window, cx| picked(at, window, cx))
            });
            div()
                .id(("line", at))
                .relative()
                .when_some(tells, |el, tells| {
                    el.child(
                        canvas(
                            move |bounds, _, _| {
                                let mut places = tells.borrow_mut();
                                if places.len() <= at {
                                    places.resize(at + 1, Bounds::default());
                                }
                                places[at] = bounds;
                            },
                            |_, _, _, _| (),
                        )
                        .absolute()
                        .size_full(),
                    )
                })
                .when_some(picked, |el, (armed, picked)| {
                    let take =
                        Rc::new(move |window: &mut Window, cx: &mut App| picked(at, window, cx));
                    release::line(el, &armed, take)
                })
                .on_mouse_move(move |_, window, cx| {
                    if !off {
                        moved(at, window, cx);
                    }
                })
                .child(item)
                .into_any_element()
        };
        let head = self.head.map(|head| {
            let (avatar, name, about) = *head;
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(space::s8() + space::s2())
                .h(size::table_row())
                .mb(space::s4())
                .px(space::s8())
                .child(avatar.size(size::control_m()))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .min_w_0()
                        .child(
                            div()
                                .one_line()
                                .step(text::label())
                                .text_color(look.ink.primary)
                                .child(name),
                        )
                        .children((!about.is_empty()).then(|| {
                            div()
                                .one_line()
                                .step(text::caption())
                                .text_color(look.ink.tertiary)
                                .child(about)
                        })),
                )
        });
        let groups: Vec<_> = self
            .groups
            .into_iter()
            .enumerate()
            .map(|(i, (title, items))| {
                let items: Vec<_> = items.into_iter().map(&mut guided).collect();
                div()
                    .id(("menu-group", i))
                    .when_some(title.as_ref(), |el, title| {
                        el.role(Role::Group).aria_label(title.words.clone())
                    })
                    .flex()
                    .flex_none()
                    .flex_col()
                    .when(i > 0, |el| el.pt(space::s8()))
                    .when_some(title, |el, Title { words, lead, end }| {
                        el.child(
                            div()
                                .flex()
                                .items_center()
                                .gap(space::s8())
                                .h(space::s6() + Self::title(lead.as_ref()) + space::s2())
                                .px(space::s8())
                                .pt(space::s6())
                                .pb(space::s2())
                                .step(text::caption())
                                .text_color(look.ink.tertiary)
                                .children(lead.map(|l| l.draw(look.ink.tertiary, &look)))
                                .child(div().min_w_0().one_line().child(words))
                                .when_some(end, |el, end| {
                                    el.child(div().flex_1())
                                        .child(div().flex_none().figures().child(end))
                                }),
                        )
                    })
                    .children(items)
            })
            .collect();
        let lines = div()
            .id("menu-lines")
            .overflow_y_scroll()
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .p(size::menu_pad())
            .children(slip)
            .children(head)
            .children(groups)
            .children(self.foot.map(|(height, foot)| {
                div()
                    .flex_none()
                    .pt(space::s8())
                    .h(space::s8() + height)
                    .child(foot)
            }));
        panel(whole, self.shown, self.from, lines, cx)
            .id(self.id)
            .role(Role::Menu)
    }
}

/// A few words about what the pointer rests on, with its keys.
#[derive(Clone, IntoElement)]
pub struct Tooltip {
    words: SharedString,
    wrap: bool,
    keys: Option<SharedString>,
    /// How far from where the renderer puts it.
    by: Point<Pixels>,
    /// Its middle goes there, not its left edge.
    centred: bool,
}

/// Where the renderer puts help that has the height of one line.
fn renderer_puts(window: &Window) -> Point<Pixels> {
    let (pointer, high) = (window.mouse_position(), size::control_m());
    let mut put = pointer + point(px(1.), px(1.));
    if put.y + high > window.viewport_size().height {
        put.y = pointer.y - high - px(1.);
    }
    put
}

impl Tooltip {
    pub fn new(words: impl Into<SharedString>) -> Self {
        Self {
            words: words.into(),
            wrap: false,
            keys: None,
            by: Point::default(),
            centred: false,
        }
    }
    /// At the right of what it is about, not at the pointer. Asked for as it
    /// is about to come.
    pub(in crate::parts) fn beside(mut self, about: Bounds<Pixels>, window: &Window) -> Self {
        let high = size::control_m();
        let to = point(about.right() + space::s8(), about.center().y - high / 2.);
        self.by = to - renderer_puts(window);
        self
    }
    /// Centred over what it is about, for what stands at the window's foot.
    /// Asked for as it is about to come.
    pub(in crate::parts) fn above(mut self, about: Bounds<Pixels>, window: &Window) -> Self {
        let to = point(
            about.center().x,
            about.top() - space::s12() - size::control_m(),
        );
        self.by = to - renderer_puts(window);
        self.centred = true;
        self
    }
    pub fn keys(mut self, keys: impl Into<SharedString>) -> Self {
        self.keys = Some(keys.into());
        self
    }
}

/// The renderer shows help as a view. It fades in where it stands.
struct Help {
    words: Tooltip,
    arrival: Arrival,
}

thread_local! {
    /// When help was last seen. From one button to the next it stays, and
    /// does not come in anew.
    static HELPED: Cell<Option<Instant>> = const { Cell::new(None) };
}

impl Render for Help {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = cx.background_executor().now();
        if self.arrival.step(now) {
            window.request_animation_frame();
        }
        if super::flyout::menus_elsewhere(window) {
            return div();
        }
        let shown = self.arrival.shown();
        let help = div()
            .id("help")
            .role(Role::Tooltip)
            .aria_label(self.words.words.clone())
            .relative()
            .flex_none()
            .left(self.words.by.x)
            .top(self.words.by.y + motion::menu_rise() / 2. * (shown.way - 1.))
            .opacity(shown.seen)
            .child(self.words.clone());
        // With no width of its own, what it holds reaches as far to one side
        // as to the other.
        div()
            .flex()
            .when(self.words.centred, |el| el.w_0().justify_center())
            .child(help)
    }
}

impl Tooltip {
    pub(in crate::parts) fn wrapped(mut self) -> Self {
        self.wrap = true;
        self
    }

    pub fn view(self, cx: &mut App) -> AnyView {
        let now = cx.background_executor().now();
        let mut arrival = Arrival::new();
        if HELPED.get().is_some_and(|at| now < at) {
            arrival = arrival.arrived();
        }
        arrival.turn(true, cx.look().reduce_motion);
        let help = cx.new(|cx| {
            cx.on_release(|_: &mut Help, cx| {
                HELPED.set(Some(cx.background_executor().now() + motion::menu_next()));
            })
            .detach();
            Help {
                words: self,
                arrival,
            }
        });
        help.into()
    }
}

impl RenderOnce for Tooltip {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(space::s8())
            .when(self.wrap, |el| el.max_w(size::menu_wide()).py(space::s8()))
            .when(!self.wrap, |el| el.h(size::control_m()).whitespace_nowrap())
            .pl(space::s12())
            .pr(if self.keys.is_some() {
                space::s6()
            } else {
                space::s12()
            })
            .bg(look.tone.overlay)
            .shadow(look.shadow(Depth::Card))
            .step(text::small())
            .text_color(look.ink.primary)
            .lit(radius::groove(), look.edge(Relief::Raised, Reach::Control))
            .map(|el| {
                if self.wrap {
                    el.child(div().min_w_0().lines(6).child(self.words))
                } else {
                    el.child(self.words)
                }
            })
            .when_some(self.keys, |el, keys| el.child(KeyHint(keys)))
    }
}
