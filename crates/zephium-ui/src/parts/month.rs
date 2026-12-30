//! A month to pick a day in.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, App, ElementId, InteractiveElement, IntoElement, ParentElement, Pixels, RenderOnce, Role,
    SharedString, StatefulInteractiveElement, Styled, Window,
};

use super::{Button, ButtonKind, ButtonSize, Changed, Held, Touch, Typed as _};
use crate::sign::Sign;
use crate::tokens::{size, space, text, ActiveLook as _};

/// One day of the picture: six weeks are always there, so it never changes
/// its height.
#[derive(Clone, Copy)]
pub struct MonthDay {
    /// What tells it apart, given back when it is picked.
    pub key: i32,
    pub number: u8,
    /// Of the month that is shown.
    pub inside: bool,
    pub past: bool,
    pub today: bool,
    pub chosen: bool,
    /// Something is planned on it.
    pub taken: bool,
}

#[derive(IntoElement)]
pub struct Month {
    id: ElementId,
    name: SharedString,
    /// The first letters of the days, from the first of the week.
    week: [SharedString; 7],
    days: Vec<MonthDay>,
    turn: Changed<i32>,
    pick: Changed<i32>,
    /// Only the one week, as wide as there is room.
    week_only: bool,
    /// All the weeks, each day as wide as there is room.
    wide: bool,
}

impl Month {
    pub fn new(
        id: impl Into<ElementId>,
        name: impl Into<SharedString>,
        week: [SharedString; 7],
        days: Vec<MonthDay>,
        turn: impl Fn(i32, &mut Window, &mut App) + 'static,
        pick: impl Fn(i32, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            week,
            days,
            turn: std::rc::Rc::new(turn),
            pick: std::rc::Rc::new(pick),
            week_only: false,
            wide: false,
        }
    }

    /// As wide as the place it is in.
    pub fn wide(mut self) -> Self {
        self.wide = true;
        self
    }

    /// The days are those of one week, and stand alone.
    pub fn week(mut self) -> Self {
        self.week_only = true;
        self
    }

    fn cell() -> Pixels {
        size::control_m()
    }

    pub fn width() -> Pixels {
        Self::cell() * 7.
    }

    pub fn height() -> Pixels {
        Self::cell() * 7. + text::caption().line
    }
}

impl RenderOnce for Month {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let cell = Self::cell();
        let alone = self.week_only;
        let grows = alone || self.wide;
        let place = move || {
            let place = div().flex().items_center().justify_center();
            if grows {
                place.flex_1()
            } else {
                place.w(cell).flex_none()
            }
        };
        let turn = |by: i32, sign, name| {
            let turn = self.turn.clone();
            Button::icon((self.id.clone(), name), sign, name)
                .kind(ButtonKind::Bare)
                .size(ButtonSize::Small)
                .on_press(move |window, cx| turn(by, window, cx))
        };
        let head = div()
            .flex()
            .items_center()
            .h(cell)
            .pl(space::s8())
            .child(
                div()
                    .flex_1()
                    .step(text::label())
                    .text_color(look.ink.primary)
                    .child(self.name),
            )
            .child(turn(-1, Sign::Previous, "Earlier"))
            .child(turn(1, Sign::Next, "Later"));
        let names = div().flex().children(self.week.map(|name| {
            place()
                .step(text::caption())
                .text_color(look.ink.tertiary)
                .child(name)
        }));
        let mut weeks = div().flex().flex_col();
        for row in self.days.chunks(7) {
            let mut week = div().flex();
            for day in row {
                let id: ElementId = (self.id.clone(), day.key.to_string()).into();
                let touch = Touch::new(&id, Held::default(), window, cx);
                let warm = touch.warm(window, cx);
                let (rest, over) = if day.chosen {
                    (look.ink.primary, look.ink.primary)
                } else {
                    (gpui::transparent_black(), look.fill.quiet)
                };
                let ink = if day.chosen {
                    look.ink.on_ink
                } else if !day.inside {
                    look.ink.faint
                } else if day.past {
                    look.ink.tertiary
                } else {
                    look.ink.primary
                };
                let round = cell - space::s4();
                let (pick, key) = (self.pick.clone(), day.key);
                let el = div()
                    .id(id)
                    .role(Role::Button)
                    .aria_label(day.number.to_string())
                    .aria_selected(day.chosen)
                    .relative()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(round)
                    .rounded(round / 2.)
                    .bg(warm.tone(rest, over, over))
                    .step(if day.today {
                        text::label()
                    } else {
                        text::small()
                    })
                    .figures()
                    .text_color(ink)
                    .when(day.today && !day.chosen, |el| el.bg(look.fill.quiet_on))
                    .child(day.number.to_string())
                    .when(day.taken && day.inside, |el| {
                        el.child(
                            div()
                                .absolute()
                                .bottom(space::s2())
                                .size(space::s4() - gpui::px(1.))
                                .rounded(space::s2())
                                .bg(if day.chosen {
                                    look.ink.on_ink
                                } else {
                                    look.ink.tertiary
                                }),
                        )
                    });
                week = week.child(place().h(cell).child(touch.wire(
                    el,
                    Some(std::rc::Rc::new(
                        move |window: &mut Window, cx: &mut App| pick(key, window, cx),
                    )),
                )));
            }
            weeks = weeks.child(week);
        }
        div()
            .flex()
            .flex_col()
            .map(|el| match grows {
                true => el.w_full(),
                false => el.w(Self::width()),
            })
            .when(!alone, |el| el.h(Self::height()).child(head))
            .child(names)
            .child(weeks)
    }
}
