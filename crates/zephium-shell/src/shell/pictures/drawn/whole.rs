//! Tasks and bookmarks in the middle of the window.

use super::kept::{Kept, LATELY, LATER, SHELVES};
use super::tasks::{opened, row, sign, unset, Adding, DONE, LATE, LISTS, T, TODAY, TOMORROW};
use super::*;
use zephium_ui::parts::{Segment, Segmented, Stand, StandButton, StandMark, Weight};

fn head(
    name: &'static str,
    about: &'static str,
    on: usize,
    views: [(&'static str, Sign); 2],
    look: &Look,
) -> Div {
    place::toolbar()
        .px(space::s8())
        .child(div().step(text::heading()).child(name))
        .child(
            div()
                .pt(space::s4())
                .step(text::body())
                .text_color(look.ink.tertiary)
                .child(about),
        )
        .child(div().flex_1())
        .child(Segmented::new(
            "views",
            "View",
            views
                .into_iter()
                .map(|(name, sign)| Segment::icon(name, sign))
                .collect(),
            on,
        ))
        .child(icon("whole-more", Sign::More, "More"))
        .child(icon("beside", Sign::Sidebar, "Beside the page"))
}

fn body(wide: Pixels) -> Div {
    div()
        .flex()
        .flex_col()
        .h_full()
        .w(place::content_width(wide))
        .mx_auto()
        .step(text::body())
}

/// A line of the list: how it stands and what it is at the left, what is
/// known of it at the right, each under the one above.
fn line(t: &T, chosen: bool, look: &Look) -> AnyElement {
    let quiet = look.ink.tertiary;
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(space::s12())
        .h(size::control_l())
        .px(space::s12())
        .rounded(radius::row())
        .when(chosen, |el| el.bg(look.fill.slip))
        .child(
            div()
                .flex_none()
                .w(space::s12())
                .children((t.weight > 0).then(|| Weight::new(t.weight).quiet(t.late))),
        )
        .child(StandButton::new(t.title, t.title, t.stand))
        .child(words(
            t.title,
            if t.stand.closed() {
                quiet
            } else {
                look.ink.primary
            },
        ))
        .children(t.steps.map(|(n, all)| {
            div()
                .flex_none()
                .step(text::small())
                .figures()
                .text_color(quiet)
                .child(format!("{n}/{all}"))
        }))
        .children(t.page.map(|p| site(p, look)))
        .children(t.doing.map(|d| {
            div()
                .flex_none()
                .step(text::small())
                .text_color(look.status.wait.text)
                .child(d)
        }))
        .child(div().flex_1())
        .children(t.list.map(|i| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(space::s6())
                .step(text::small())
                .text_color(look.ink.secondary)
                .child(dot(LISTS[i].1))
                .child(LISTS[i].0)
        }))
        .child(
            div()
                .flex()
                .flex_none()
                .w(size::app() - space::s8())
                .justify_end()
                .step(text::small())
                .figures()
                .text_color(if t.late { look.status.bad.text } else { quiet })
                .child(t.when),
        )
        .into_any_element()
}

fn band(name: &'static str, count: usize, look: &Look) -> AnyElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(space::s8())
        .h(size::control_m())
        .mt(space::s12())
        .mb(space::s2())
        .pl(space::s12())
        .pr(space::s4())
        .rounded(radius::row())
        .bg(look.fill.quiet.opacity(0.6))
        .step(text::label())
        .text_color(look.ink.secondary)
        .child(name)
        .child(
            div()
                .step(text::caption())
                .figures()
                .text_color(look.ink.tertiary)
                .child(count.to_string()),
        )
        .child(div().flex_1())
        .map(|el| match name {
            "Overdue" => el.child(
                div()
                    .pr(space::s8())
                    .step(text::small())
                    .text_color(look.ink.tertiary)
                    .child("Move to today"),
            ),
            "Done today" => el,
            _ => el.child(small(name, Sign::Add, "Add one here")),
        })
        .into_any_element()
}

pub(super) fn list(_: &Shell, wide: Pixels, _: &mut Window, cx: &mut Context<Shell>) -> AnyElement {
    let look = cx.look();
    let room = place::content_width(wide);
    let panel = size::site() + space::s8();
    let adding = Adding {
        said: &[],
        fields: unset("Today", &look),
        below: None,
        wide: true,
        look: &look,
    };
    let column = room - panel - space::s24();
    // Too narrow for columns: a task tells it below its name, as in the side.
    let tight = column < size::card() * 2.;
    let lines = |all: &[T], chosen: Option<usize>| -> Vec<AnyElement> {
        all.iter()
            .enumerate()
            .map(|(i, t)| match (tight, chosen == Some(i)) {
                (false, on) => line(t, on, &look),
                (true, false) => row(t, false, &look),
                (true, true) => div()
                    .rounded(radius::row())
                    .bg(look.fill.slip)
                    .child(row(t, false, &look))
                    .into_any_element(),
            })
            .collect()
    };
    let list = div()
        .flex()
        .flex_col()
        .w(column)
        .child(adding.draw())
        .child(band("Overdue", 1, &look))
        .children(lines(&LATE, None))
        .child(band("Today", 6, &look))
        .children(lines(&TODAY, Some(1)))
        .child(band("Tomorrow", 3, &look))
        .children(lines(&TOMORROW, None))
        .child(band("Done today", 2, &look))
        .children(lines(&DONE, None));
    let pad = space::s12();
    let end = div()
        .flex()
        .flex_none()
        .mt(-space::s2())
        .mr(-space::s6())
        .child(small("up", Sign::Up, "The one before"))
        .child(small("down", Sign::Down, "The next one"))
        .child(small("open-more", Sign::More, "More"))
        .child(small("fold", Sign::Close, "Close"));
    let open = div()
        .flex_none()
        .w(panel)
        .p(pad)
        .bg(look.tone.raised)
        .shadow(look.shadow(Depth::Card))
        .lit(radius::card(), look.edge(Relief::Raised, Reach::Panel))
        .child(opened(panel - pad * 2., Some(end), &look));
    body(wide)
        .child(head(
            "Today",
            "Wednesday, 30 December",
            0,
            [("List", Sign::Task), ("Board", Sign::Canvas)],
            &look,
        ))
        .child(div().h(space::s8()))
        .child(
            div()
                .flex()
                .items_start()
                .gap(space::s24())
                .child(list)
                .child(open),
        )
        .into_any_element()
}

fn card(t: &T, wide: Pixels, look: &Look) -> AnyElement {
    let quiet = look.ink.tertiary;
    let pad = space::s12();
    let known = t.list.is_some() || !t.when.is_empty() || t.weight > 0;
    div()
        .flex()
        .flex_none()
        .flex_col()
        .gap(space::s8())
        .p(pad)
        .bg(look.tone.raised)
        .shadow(look.shadow(Depth::Control))
        .lit(radius::card(), look.edge(Relief::Raised, Reach::Panel))
        .children(t.shows.map(|shot| {
            let wide = wide - pad * 2.;
            thumb(shot, wide, wide * 0.5, radius::row(), look)
        }))
        .child(
            div()
                .step(text::label())
                .text_color(if t.stand.closed() {
                    quiet
                } else {
                    look.ink.primary
                })
                .line_clamp(2)
                .child(t.title),
        )
        .children(
            t.doing
                .map(|d| words(d, look.status.wait.text).step(text::small())),
        )
        .when(known, |el| {
            el.child(
                div()
                    .flex()
                    .items_center()
                    .gap(space::s8())
                    .step(text::small())
                    .figures()
                    .text_color(quiet)
                    .children(t.list.map(|i| {
                        div()
                            .flex()
                            .min_w_0()
                            .items_center()
                            .gap(space::s6())
                            .child(dot(LISTS[i].1))
                            .child(words(LISTS[i].0, quiet))
                    }))
                    .children(t.steps.map(|(n, all)| div().child(format!("{n}/{all}"))))
                    .child(div().flex_1())
                    .when(t.weight > 0, |el| {
                        el.child(Weight::new(t.weight).quiet(t.late))
                    })
                    .when(!t.when.is_empty(), |el| {
                        el.child(
                            div()
                                .flex_none()
                                .when(t.late, |el| el.text_color(look.status.bad.text))
                                .child(t.when),
                        )
                    }),
            )
        })
        .into_any_element()
}

pub(super) fn board(
    _: &Shell,
    wide: Pixels,
    _: &mut Window,
    cx: &mut Context<Shell>,
) -> AnyElement {
    let look = cx.look();
    let gap = space::s16();
    let each = (place::content_width(wide) - gap * 3.) / 4.;
    let column = |stand: Stand, name: &'static str, all: Vec<T>| {
        div()
            .flex()
            .flex_col()
            .w(each)
            .gap(space::s8())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(space::s8())
                    .h(size::control_l())
                    .pl(space::s12())
                    .pr(space::s4())
                    .step(text::label())
                    .child(StandMark::new(stand))
                    .child(name)
                    .child(
                        div()
                            .step(text::caption())
                            .figures()
                            .text_color(look.ink.tertiary)
                            .child(all.len().to_string()),
                    )
                    .child(div().flex_1())
                    .when(!stand.closed(), |el| {
                        el.child(small(name, Sign::Add, "Add one here"))
                    }),
            )
            .children(all.iter().map(|t| card(t, each, &look)))
    };
    let adding = Adding {
        said: &[],
        fields: unset("Today", &look),
        below: None,
        wide: true,
        look: &look,
    };
    body(wide)
        .child(head(
            "Today",
            "Wednesday, 30 December",
            1,
            [("List", Sign::Task), ("Board", Sign::Canvas)],
            &look,
        ))
        .child(div().h(space::s8()))
        .child(adding.draw())
        .child(
            div()
                .flex()
                .items_start()
                .gap(gap)
                .pt(space::s16())
                .child(column(
                    Stand::Todo,
                    "To do",
                    vec![LATE[0], TODAY[0], TODAY[2], TODAY[5]],
                ))
                .child(column(Stand::Doing, "Doing", vec![TODAY[1], TODAY[4]]))
                .child(column(Stand::Waiting, "Waiting", vec![TODAY[3]]))
                .child(column(Stand::Done, "Done", DONE.to_vec())),
        )
        .into_any_element()
}

pub(super) fn library(
    _: &Shell,
    wide: Pixels,
    _: &mut Window,
    cx: &mut Context<Shell>,
) -> AnyElement {
    let look = cx.look();
    let gap = space::s16();
    let room = place::content_width(wide);
    let each = (room - gap * 4.) / 5.;
    let title = |name: &'static str| {
        div()
            .px(space::s4())
            .pt(space::s24())
            .pb(space::s12())
            .step(text::title())
            .child(name)
    };
    let shelf = |(name, count, top): &(&'static str, usize, [&'static str; 3])| {
        let inner = each - space::s8() * 2.;
        let part = (inner - space::s4()) / 2.;
        div()
            .w(each)
            .child(
                piece(&look)
                    .p(space::s8())
                    .flex()
                    .flex_col()
                    .gap(space::s4())
                    .child(thumb(top[0], inner, inner * 0.5, radius::row(), &look))
                    .child(
                        div()
                            .flex()
                            .gap(space::s4())
                            .child(thumb(top[1], part, part * 0.6, radius::mark(), &look))
                            .child(thumb(top[2], part, part * 0.6, radius::mark(), &look)),
                    ),
            )
            .child(
                words(*name, look.ink.primary)
                    .step(text::label())
                    .pt(space::s8())
                    .px(space::s4()),
            )
            .child(
                words(format!("{count} pages"), look.ink.tertiary)
                    .step(text::small())
                    .px(space::s4()),
            )
    };
    let kept = |p: &Kept| {
        div()
            .w(each)
            .flex()
            .flex_col()
            .child(thumb(p.shot, each, each * 0.66, radius::groove(), &look))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(space::s6())
                    .pt(space::s8())
                    .px(space::s4())
                    .child(site(p.shot, &look))
                    .child(words(p.title, look.ink.primary)),
            )
            .child(
                div()
                    .px(space::s4())
                    .pt(space::s2())
                    .step(text::small())
                    .text_color(if p.why.is_empty() {
                        look.ink.tertiary
                    } else {
                        look.ink.secondary
                    })
                    .line_clamp(2)
                    .child(if p.why.is_empty() { p.site } else { p.why }),
            )
    };
    let more = [
        Kept {
            shot: "nasa",
            title: "NASA",
            site: "nasa.gov",
            why: "",
        },
        Kept {
            shot: "moma",
            title: "The collection",
            site: "MoMA",
            why: "Posters from the sixties",
        },
        LATER[0],
    ];
    body(wide)
        .child(head(
            "Bookmarks",
            "123 pages",
            0,
            [("Shelves", Sign::Canvas), ("List", Sign::Task)],
            &look,
        ))
        .child(
            div()
                .flex()
                .items_center()
                .gap(space::s8() + space::s2())
                .mt(space::s8())
                .h(size::table_row())
                .px(space::s16())
                .bg(look.tone.raised)
                .lit(radius::card(), look.edge(Relief::Level, Reach::Panel))
                .child(sign(Sign::Search, false, &look))
                .child(
                    div()
                        .step(text::reading())
                        .text_color(look.ink.tertiary)
                        .child("Find by a word from the page, or why you kept it"),
                ),
        )
        .child(title("Shelves"))
        .child(div().flex().gap(gap).children(SHELVES.iter().map(shelf)))
        .child(title("Lately"))
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(gap)
                .children(LATELY.iter().chain(&more).map(kept)),
        )
        .into_any_element()
}
