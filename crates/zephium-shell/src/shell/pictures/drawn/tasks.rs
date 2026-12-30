//! Tasks in the card: adding one, the list, and one of them open.

use super::*;
use zephium_ui::parts::{Check, Checked, Stand, StandButton, StandMark, Weight};
use zephium_ui::tokens::line;

/// The lists a person made, and the colour each is told by.
pub(super) const LISTS: [(&str, u8, usize); 4] = [
    ("Zephium", 1, 6),
    ("Home", 6, 4),
    ("New headphones", 8, 2),
    ("Lisbon in spring", 4, 5),
];

#[derive(Clone, Copy)]
pub(super) struct T {
    pub title: &'static str,
    pub stand: Stand,
    pub when: &'static str,
    pub late: bool,
    pub list: Option<usize>,
    pub page: Option<&'static str>,
    pub steps: Option<(u8, u8)>,
    pub weight: u8,
    /// Somebody else is at it.
    pub doing: Option<&'static str>,
    pub shows: Option<&'static str>,
}

const PLAIN: T = T {
    title: "",
    stand: Stand::Todo,
    when: "",
    late: false,
    list: None,
    page: None,
    steps: None,
    weight: 0,
    doing: None,
    shows: None,
};

pub(super) const LATE: [T; 1] = [T {
    title: "Answer the printer about the cards",
    when: "Yesterday",
    late: true,
    list: Some(0),
    weight: 4,
    ..PLAIN
}];
pub(super) const TODAY: [T; 6] = [
    T {
        title: "Call Leon about the proofs",
        when: "11:30",
        list: Some(0),
        ..PLAIN
    },
    T {
        title: "Choose the headphones",
        stand: Stand::Doing,
        when: "15:00",
        list: Some(2),
        page: Some("rtings"),
        steps: Some((2, 3)),
        shows: Some("noise"),
        ..PLAIN
    },
    T {
        title: "Write what is new in this release",
        list: Some(0),
        steps: Some((1, 3)),
        weight: 3,
        ..PLAIN
    },
    T {
        title: "Reply to the landlord",
        stand: Stand::Asks,
        list: Some(1),
        doing: Some("The letter is ready to read"),
        ..PLAIN
    },
    T {
        title: "Tickets for the tower in Belém",
        list: Some(3),
        page: Some("belem"),
        shows: Some("belem"),
        ..PLAIN
    },
    T {
        title: "Water the olive tree",
        list: Some(1),
        ..PLAIN
    },
];
pub(super) const TOMORROW: [T; 3] = [
    T {
        title: "Dentist",
        when: "09:00",
        ..PLAIN
    },
    T {
        title: "Print the captions",
        when: "15:00",
        list: Some(0),
        weight: 3,
        ..PLAIN
    },
    T {
        title: "Order flowers for Mara",
        list: Some(1),
        ..PLAIN
    },
];
pub(super) const DONE: [T; 2] = [
    T {
        title: "Pay the studio rent",
        stand: Stand::Done,
        list: Some(1),
        ..PLAIN
    },
    T {
        title: "Book the photographer",
        stand: Stand::Done,
        list: Some(0),
        ..PLAIN
    },
];

/// One of what a task has, or could have: quiet until it is known.
pub(super) fn field(lead: AnyElement, said: Option<&'static str>, known: bool, look: &Look) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(space::s6())
        .h(size::control_s())
        .min_w(size::control_s())
        .rounded_full()
        .step(text::small())
        .text_color(if known {
            look.ink.primary
        } else {
            look.ink.tertiary
        })
        .when(known, |el| el.bg(look.fill.quiet_hover))
        .when(said.is_some(), |el| el.pl(space::s6()).pr(space::s8()))
        .child(lead)
        .children(said)
}

pub(super) fn sign(sign: Sign, known: bool, look: &Look) -> AnyElement {
    Glyph::new(sign)
        .size(size::icon_s())
        .color(if known {
            look.ink.secondary
        } else {
            look.ink.tertiary
        })
        .into_any_element()
}

/// Words, and whether they were understood as something.
type Said = &'static [(&'static str, bool)];
const NEW: Said = &[
    ("Send", false),
    ("the", false),
    ("invoice", false),
    ("to", false),
    ("Maya", false),
    ("tomorrow at 3", true),
    ("high", true),
];

/// Where a task is written: the words, and under them what was understood.
pub(super) struct Adding<'a> {
    pub said: Said,
    pub fields: Vec<AnyElement>,
    /// Unfolds under the fields.
    pub below: Option<AnyElement>,
    pub wide: bool,
    pub look: &'a Look,
}

impl Adding<'_> {
    pub fn draw(self) -> Div {
        let look = self.look;
        let writes = !self.said.is_empty();
        let step = if self.wide {
            text::reading()
        } else {
            text::about()
        };
        let caret = div()
            .flex_none()
            .w(line::edge() * 1.5)
            .h(step.line - space::s4())
            .bg(look.ink.primary);
        let line = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x(space::s4())
            .min_h(step.line)
            .step(step)
            .when(!writes, |el| {
                el.text_color(look.ink.tertiary).child("Add a task")
            })
            .children(self.said.iter().map(|(word, known)| {
                div()
                    .flex_none()
                    .when(*known, |el| {
                        el.px(space::s4())
                            .rounded(radius::mark())
                            .bg(look.fill.quiet_on)
                    })
                    .child(*word)
            }))
            .when(writes, |el| el.child(caret));
        let edge = look.edge(Relief::Raised, Reach::Panel);
        div()
            .flex()
            .flex_col()
            .flex_none()
            .rounded(radius::card())
            .bg(if writes {
                look.raised.tile_hover
            } else {
                look.raised.tile
            })
            .shadow(look.shadow(Depth::Control))
            .lit(
                radius::card(),
                if writes {
                    edge.gain(look.edge.hover_gain)
                } else {
                    edge
                },
            )
            .child(
                line.px(space::s12())
                    .pt(space::s8() + space::s2())
                    .pb(space::s6()),
            )
            .child(
                div()
                    .flex()
                    .items_end()
                    .gap(space::s4())
                    .pl(space::s6())
                    .pr(space::s6())
                    .pb(space::s6())
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .min_w_0()
                            .flex_wrap()
                            .gap(space::s4())
                            .children(self.fields),
                    )
                    .when(writes, |el| {
                        el.child(
                            Button::icon("add", Sign::Return, "Add it")
                                .kind(ButtonKind::Main)
                                .size(ButtonSize::Small),
                        )
                    }),
            )
            .children(self.below)
    }
}

pub(super) fn unset(day: &'static str, look: &Look) -> Vec<AnyElement> {
    vec![
        field(sign(Sign::Calendar, false, look), Some(day), false, look).into_any_element(),
        field(sign(Sign::Inbox, false, look), Some("Inbox"), false, look).into_any_element(),
        field(sign(Sign::Bars, false, look), None, false, look).into_any_element(),
        field(sign(Sign::Page, false, look), None, false, look).into_any_element(),
    ]
}

fn filled(look: &Look) -> Vec<AnyElement> {
    vec![
        field(
            sign(Sign::Calendar, true, look),
            Some("Tomorrow 15:00"),
            true,
            look,
        )
        .into_any_element(),
        field(Weight::new(3).into_any_element(), Some("High"), true, look).into_any_element(),
        field(sign(Sign::Inbox, false, look), Some("Inbox"), false, look).into_any_element(),
        field(
            sign(Sign::Page, false, look),
            Some("This page"),
            false,
            look,
        )
        .into_any_element(),
    ]
}

/// The lists one goes between most, the others behind the arrow.
fn views(some: bool, look: &Look) -> AnyElement {
    let view = |i: usize, name: &'static str, count: usize| {
        let on = i == 0;
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(space::s4())
            .h(size::control_s() + space::s2())
            .px(space::s8())
            .rounded_full()
            .step(text::small())
            .text_color(if on {
                look.ink.primary
            } else {
                look.ink.secondary
            })
            .when(on, |el| el.bg(look.fill.quiet_hover))
            .child(name)
            .when(count > 0, |el| {
                el.child(
                    div()
                        .step(text::caption())
                        .figures()
                        .text_color(look.ink.tertiary)
                        .child(count.to_string()),
                )
            })
    };
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(space::s2())
        .pb(space::s8())
        .child(view(0, "Today", if some { 7 } else { 0 }))
        .child(view(1, "Inbox", if some { 2 } else { 0 }))
        .child(view(2, "Upcoming", 0))
        .child(div().flex_1())
        .child(small("lists", Sign::Down, "All lists"))
        .into_any_element()
}

fn dimmed(t: &T, look: &Look) -> Hsla {
    if t.stand.closed() {
        look.ink.tertiary
    } else {
        look.ink.primary
    }
}

/// One task in the card: its name to itself, and a quiet line with what is
/// known of it, where anything is.
pub(super) fn row(t: &T, over: bool, look: &Look) -> AnyElement {
    let facts = t.doing.is_some()
        || !t.when.is_empty()
        || t.list.is_some()
        || t.steps.is_some()
        || t.page.is_some();
    let quiet = look.ink.tertiary;
    let below = facts.then(|| {
        div()
            .flex()
            .items_center()
            .gap(space::s8())
            .step(text::small())
            .figures()
            .text_color(quiet)
            .map(|el| match t.doing {
                Some(doing) => el.child(words(doing, look.status.wait.text)),
                None => el
                    .when(!t.when.is_empty(), |el| {
                        el.child(
                            div()
                                .flex_none()
                                .text_color(if t.late {
                                    look.status.bad.text
                                } else {
                                    look.ink.secondary
                                })
                                .child(t.when),
                        )
                    })
                    .children(t.list.map(|i| {
                        div()
                            .flex()
                            .min_w_0()
                            .items_center()
                            .gap(space::s4() + space::s2() / 2.)
                            .child(dot(LISTS[i].1))
                            .child(words(LISTS[i].0, quiet))
                    }))
                    .children(
                        t.steps
                            .map(|(n, all)| div().flex_none().child(format!("{n}/{all}"))),
                    )
                    .children(t.page.map(|p| site(p, look))),
            })
    });
    div()
        .flex()
        .flex_none()
        .gap(space::s8() + space::s2())
        .px(space::s8())
        .py(space::s6())
        .rounded(radius::row())
        .when(over, |el| el.bg(look.fill.quiet))
        .child(
            div()
                .h(text::body().line)
                .flex()
                .items_center()
                .child(StandButton::new(t.title, t.title, t.stand)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(space::s2() / 2.)
                .child(
                    div()
                        .flex()
                        .items_start()
                        .gap(space::s8())
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .line_clamp(2)
                                .text_color(dimmed(t, look))
                                .child(t.title),
                        )
                        .when(over, |el| {
                            el.child(
                                Glyph::new(Sign::Calendar)
                                    .size(size::icon_s())
                                    .color(look.ink.secondary),
                            )
                            .child(
                                Glyph::new(Sign::More)
                                    .size(size::icon_s())
                                    .color(look.ink.secondary),
                            )
                        })
                        .when(t.weight > 0 && !over, |el| {
                            el.child(
                                div()
                                    .h(text::body().line)
                                    .flex()
                                    .items_center()
                                    .child(Weight::new(t.weight).quiet(t.late)),
                            )
                        }),
                )
                .children(below),
        )
        .into_any_element()
}

fn rows(all: &[T], look: &Look) -> Vec<AnyElement> {
    all.iter().map(|t| row(t, false, look)).collect()
}

fn folded(name: &'static str, count: usize, look: &Look) -> AnyElement {
    let arrow = Glyph::new(Sign::Next)
        .size(size::icon_s())
        .color(look.ink.tertiary);
    group(name, count, Some(arrow.into_any_element()), look)
}

fn list(look: &Look) -> Vec<AnyElement> {
    let mut all = vec![group(
        "Overdue",
        1,
        Some(
            div()
                .step(text::small())
                .text_color(look.ink.tertiary)
                .child("Move to today")
                .into_any_element(),
        ),
        look,
    )];
    all.extend(rows(&LATE, look));
    all.push(group("Today", 6, None, look));
    all.extend(TODAY.iter().enumerate().map(|(i, t)| row(t, i == 2, look)));
    all.push(group("Tomorrow", 3, None, look));
    all.extend(rows(&TOMORROW, look));
    all.push(folded("Done today", 2, look));
    all
}

pub(super) fn empty(s: &Shell, _: Pixels, _: &mut Window, cx: &mut Context<Shell>) -> AnyElement {
    let look = cx.look();
    let adding = Adding {
        said: &[],
        fields: unset("Today", &look),
        below: None,
        wide: false,
        look: &look,
    };
    // How to write one, by example, where the first will stand.
    let example = |said: Said, means: &'static str| {
        div()
            .flex()
            .flex_col()
            .gap(space::s4())
            .px(space::s8())
            .py(space::s6())
            .child(
                div()
                    .flex()
                    .gap(space::s4())
                    .text_color(look.ink.secondary)
                    .children(said.iter().map(|(word, known)| {
                        div()
                            .when(*known, |el| {
                                el.px(space::s4())
                                    .rounded(radius::mark())
                                    .bg(look.fill.quiet)
                            })
                            .child(*word)
                    })),
            )
            .child(words(means, look.ink.tertiary).step(text::small()))
    };
    let hints = div()
        .flex()
        .flex_col()
        .pt(space::s16())
        .child(
            div()
                .px(space::s8())
                .pb(space::s4())
                .step(text::label())
                .text_color(look.ink.secondary)
                .child("Write it the way you say it"),
        )
        .child(example(
            &[("Dentist", false), ("Friday 9:00", true)],
            "Stands in your day at nine",
        ))
        .child(example(
            &[("Water the plants", false), ("every Sunday", true)],
            "Comes back by itself",
        ))
        .child(example(
            &[("Paint the hall", false), ("someday", true)],
            "Waits, and never gets late",
        ));
    frame(
        s,
        named("Tasks", &look),
        vec![
            views(false, &look),
            adding.draw().into_any_element(),
            hints.into_any_element(),
        ],
        &look,
    )
}

pub(super) fn twelve(s: &Shell, _: Pixels, _: &mut Window, cx: &mut Context<Shell>) -> AnyElement {
    let look = cx.look();
    let adding = Adding {
        said: &[],
        fields: unset("Today", &look),
        below: None,
        wide: false,
        look: &look,
    };
    let mut all = vec![views(true, &look), adding.draw().into_any_element()];
    all.extend(list(&look));
    frame(s, named("Tasks", &look), all, &look)
}

pub(super) fn adding(s: &Shell, _: Pixels, _: &mut Window, cx: &mut Context<Shell>) -> AnyElement {
    let look = cx.look();
    let adding = Adding {
        said: NEW,
        fields: filled(&look),
        below: None,
        wide: false,
        look: &look,
    };
    let mut all = vec![views(true, &look), adding.draw().into_any_element()];
    all.extend(list(&look));
    frame(s, named("Tasks", &look), all, &look)
}

const AHEAD: [(&str, &str, usize); 7] = [
    ("W", "30", 6),
    ("T", "31", 3),
    ("F", "1", 1),
    ("S", "2", 0),
    ("S", "3", 0),
    ("M", "4", 4),
    ("T", "5", 2),
];

/// The days ahead, how full each is, and the one that is meant.
pub(super) fn week(
    days: &[(&'static str, &'static str, usize); 7],
    chosen: usize,
    look: &Look,
) -> Div {
    div()
        .flex()
        .children(days.iter().enumerate().map(|(i, (name, day, full))| {
            let on = i == chosen;
            div()
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .gap(space::s2())
                .py(space::s6())
                .rounded(radius::groove())
                .when(on, |el| {
                    el.bg(look.fill.quiet_on)
                        .lit(radius::groove(), look.edge(Relief::Sheet, Reach::Control))
                })
                .child(
                    div()
                        .step(text::caption())
                        .text_color(look.ink.tertiary)
                        .child(*name),
                )
                .child(
                    div()
                        .step(text::label())
                        .figures()
                        .text_color(if on {
                            look.ink.primary
                        } else {
                            look.ink.secondary
                        })
                        .child(*day),
                )
                .child(
                    div()
                        .flex()
                        .gap(space::s2())
                        .h(space::s4())
                        .items_center()
                        .children((0..full.div_ceil(2)).map(|_| {
                            div()
                                .size(space::s4() - space::s2() / 2.)
                                .rounded_full()
                                .bg(if on {
                                    look.ink.secondary
                                } else {
                                    look.ink.tertiary
                                })
                        })),
                )
        }))
}

/// The other form: the week is there from the start, and what is said slides
/// the choice to its day.
pub(super) fn adding_week(
    s: &Shell,
    _: Pixels,
    _: &mut Window,
    cx: &mut Context<Shell>,
) -> AnyElement {
    let look = cx.look();
    let fields = vec![
        field(sign(Sign::Clock, true, &look), Some("15:00"), true, &look).into_any_element(),
        field(Weight::new(3).into_any_element(), Some("High"), true, &look).into_any_element(),
        field(sign(Sign::Inbox, false, &look), Some("Inbox"), false, &look).into_any_element(),
    ];
    let adding = Adding {
        said: NEW,
        fields,
        below: None,
        wide: false,
        look: &look,
    };
    let week = week(&AHEAD, 1, &look).pt(space::s4()).pb(space::s4());
    let mut all = vec![
        views(true, &look),
        adding.draw().into_any_element(),
        week.into_any_element(),
        group("Tomorrow", 3, None, &look),
    ];
    all.extend(rows(&TOMORROW, &look));
    all.push(folded("Later this week", 4, &look));
    frame(s, named("Tasks", &look), all, &look)
}

/// The chosen form with its day pressed: the week unfolds in the same piece.
pub(super) fn adding_day(
    s: &Shell,
    _: Pixels,
    _: &mut Window,
    cx: &mut Context<Shell>,
) -> AnyElement {
    let look = cx.look();
    let quick = |lead: Sign, name: &'static str, end: &'static str| {
        div()
            .flex()
            .items_center()
            .gap(space::s8())
            .h(size::menu_row())
            .px(space::s8())
            .child(sign(lead, true, &look))
            .child(words(name, look.ink.primary).flex_1())
            .child(
                div()
                    .step(text::small())
                    .figures()
                    .text_color(look.ink.tertiary)
                    .child(end),
            )
    };
    let below = div()
        .flex()
        .flex_col()
        .px(space::s6())
        .pb(space::s6())
        .pt(space::s4())
        .child(week(&AHEAD, 1, &look))
        .child(div().h(space::s4()))
        .child(quick(Sign::Clock, "At", "15:00"))
        .child(quick(Sign::Reload, "Repeat", "Never"))
        .child(quick(Sign::Calendar, "Another day", ""))
        .child(quick(Sign::Inbox, "Someday", ""));
    let adding = Adding {
        said: NEW,
        fields: filled(&look),
        below: Some(below.into_any_element()),
        wide: false,
        look: &look,
    };
    let mut all = vec![views(true, &look), adding.draw().into_any_element()];
    all.extend(list(&look));
    frame(s, named("Tasks", &look), all, &look)
}

/// A line of what is known: its name, and what it is.
fn fact(name: &'static str, lead: Option<AnyElement>, said: &'static str, look: &Look) -> Div {
    div()
        .flex()
        .items_center()
        .h(size::row() - space::s2())
        .px(space::s8())
        .child(
            div()
                .flex_none()
                .w(size::app())
                .text_color(look.ink.tertiary)
                .child(name),
        )
        .child(
            div()
                .flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .gap(space::s8())
                .children(lead.map(|lead| {
                    div()
                        .flex()
                        .flex_none()
                        .w(size::icon_s())
                        .justify_center()
                        .child(lead)
                }))
                .child(words(said, look.ink.primary).figures()),
        )
}

fn step(name: &'static str, done: bool, look: &Look) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap(space::s8() + space::s2())
        .h(size::control_s() + space::s4())
        .px(space::s8())
        .child(Check::new(name, name, if done { Checked::Yes } else { Checked::No }).bare())
        .child(words(
            name,
            if done {
                look.ink.tertiary
            } else {
                look.ink.primary
            },
        ))
        .into_any_element()
}

/// The pages and the workspace a task belongs to, as they were left.
fn work(wide: Pixels, look: &Look) -> AnyElement {
    let gap = space::s6();
    let each = (wide - space::s8() * 2. - gap * 2.) / 3.;
    let high = each * 0.66;
    piece(look)
        .flex()
        .flex_col()
        .p(space::s8())
        .gap(space::s8())
        .child(div().flex().gap(gap).children(
            ["rtings", "noise", "airpods"].map(|p| thumb(p, each, high, radius::badge(), look)),
        ))
        .child(
            div()
                .flex()
                .items_center()
                .gap(space::s8())
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(words("New headphones", look.ink.primary).step(text::label()))
                        .child(
                            words("7 pages, left yesterday", look.ink.tertiary).step(text::small()),
                        ),
                )
                .child(Button::new("go-on", "Go on").size(ButtonSize::Small)),
        )
        .into_any_element()
}

/// All of one task, in the width it has.
pub(super) fn opened(wide: Pixels, end: Option<Div>, look: &Look) -> Div {
    let could = |s: Sign, name: &'static str| field(sign(s, false, look), Some(name), false, look);
    div()
        .flex()
        .flex_col()
        .child(
            div()
                .flex()
                .gap(space::s8() + space::s2())
                .px(space::s8())
                .pt(space::s6())
                .child(
                    div()
                        .h(text::title().line)
                        .flex()
                        .items_center()
                        .child(StandButton::new("opened", "Done", Stand::Doing)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .step(text::title())
                        .child("Choose the headphones"),
                )
                .children(end),
        )
        .child(
            div()
                .px(space::s8())
                .pt(space::s6())
                .pb(space::s12())
                .text_color(look.ink.secondary)
                .child("Under 400, and they have to be quiet on a plane."),
        )
        .child(step("Read three reviews", true, look))
        .child(step("Try them on at the shop", true, look))
        .child(step("Ask about returns", false, look))
        .child(
            div()
                .flex()
                .items_center()
                .gap(space::s8() + space::s2())
                .h(size::control_s() + space::s4())
                .px(space::s8())
                .text_color(look.ink.tertiary)
                .child(
                    Glyph::new(Sign::Add)
                        .size(size::icon_s())
                        .color(look.ink.tertiary),
                )
                .child("Add a step"),
        )
        .child(div().h(space::s12()))
        .child(work(wide, look))
        .child(div().h(space::s12()))
        .child(fact(
            "Status",
            Some(StandMark::new(Stand::Doing).into_any_element()),
            "Doing",
            look,
        ))
        .child(fact(
            "Day",
            Some(sign(Sign::Calendar, true, look)),
            "Today, 15:00",
            look,
        ))
        .child(fact(
            "Length",
            Some(sign(Sign::Clock, true, look)),
            "30 min",
            look,
        ))
        .child(fact(
            "List",
            Some(dot(LISTS[2].1).into_any_element()),
            "New headphones",
            look,
        ))
        .child(fact(
            "Remind",
            Some(sign(Sign::Bell, true, look)),
            "10 min before",
            look,
        ))
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(space::s2())
                .pt(space::s8())
                .child(could(Sign::Bars, "Priority"))
                .child(could(Sign::Warning, "Deadline"))
                .child(could(Sign::Reload, "Repeat"))
                .child(could(Sign::Agent, "Hand it over")),
        )
}

pub(super) fn open(s: &Shell, wide: Pixels, _: &mut Window, cx: &mut Context<Shell>) -> AnyElement {
    let look = cx.look();
    let head = back(
        "Today",
        vec![
            small("up", Sign::Up, "The one before").into_any_element(),
            small("down", Sign::Down, "The next one").into_any_element(),
            small("task-more", Sign::More, "More").into_any_element(),
        ],
        &look,
    );
    frame(
        s,
        head,
        vec![opened(wide - space::s8() * 2., None, &look).into_any_element()],
        &look,
    )
}

/// The lists in the card, while their tasks stand in the middle.
pub(super) fn lists(s: &Shell, _: Pixels, _: &mut Window, cx: &mut Context<Shell>) -> AnyElement {
    let look = cx.look();
    let entry = |lead: AnyElement, name: &'static str, count: usize, on: bool| {
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(space::s8() + space::s2())
            .h(size::row())
            .px(space::s8())
            .rounded(radius::row())
            .when(on, |el| el.bg(look.fill.slip))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .w(size::icon_m())
                    .justify_center()
                    .child(lead),
            )
            .child(words(name, if on { look.ink.primary } else { look.ink.name }).flex_1())
            .when(count > 0, |el| {
                el.child(
                    div()
                        .step(text::small())
                        .figures()
                        .text_color(look.ink.tertiary)
                        .child(count.to_string()),
                )
            })
            .into_any_element()
    };
    let glyph = |s: Sign| Glyph::new(s).color(look.ink.secondary).into_any_element();
    let mut all = vec![
        div().h(space::s4()).into_any_element(),
        entry(glyph(Sign::Inbox), "Inbox", 2, false),
        entry(glyph(Sign::Today), "Today", 7, true),
        entry(glyph(Sign::Calendar), "Upcoming", 9, false),
        entry(glyph(Sign::Task), "All", 0, false),
        group(
            "Lists",
            0,
            Some(small("new-list", Sign::Add, "New list").into_any_element()),
            &look,
        ),
    ];
    all.extend(
        LISTS
            .iter()
            .map(|(name, ink, n)| entry(dot(*ink).into_any_element(), name, *n, false)),
    );
    all.push(div().h(space::s16()).into_any_element());
    all.push(entry(glyph(Sign::Tick), "Done", 0, false));
    frame(s, title("Tasks", &look), all, &look)
}
