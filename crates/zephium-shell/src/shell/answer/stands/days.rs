//! Days one beside the other, each with a view of where it leads, its stops
//! in the order they are walked, and the way there on a real map. Under them
//! what it all comes to.

use zephium_host::cards::runs::{Costs, Day, Stop};
use zephium_ui::parts::answer::{under, Led, Money, Share, Stop as Row};
use zephium_ui::parts::found::{Pane, Still};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{line, radius, Depth};

use super::*;

/// So many days stand in one row.
const ACROSS: usize = 4;
/// How high the view of a day is to its width, and at most.
const VIEW: (f32, f32) = (0.56, 220.);
/// How much of the width one view for all of the days takes.
const SHARE: f32 = 0.6;
const HIGHEST: f32 = 0.68;
/// What stands for the stops among what can be pointed at.
const STOP: usize = 1 << 14;
const WALK: usize = 1 << 13;
/// A map takes no more places than this on one way.
const PLACES: usize = 10;

/// How high days are under each other, near enough for what stands beside.
fn tall(days: &[Day]) -> f32 {
    let stop = |s: &Stop| if s.why.is_empty() { 34. } else { 52. };
    let day = |d: &Day| 32. + d.stops.iter().map(stop).sum::<f32>() + 18. + APART;
    days.iter().map(day).sum::<f32>() - APART
}

/// The way through the places of a day, on a map.
fn way(day: &Day) -> Option<String> {
    let mut places: Vec<&str> = day.stops.iter().map(|s| s.place.as_str()).collect();
    places.retain(|p| !p.is_empty());
    places.dedup();
    places.truncate(PLACES);
    let (first, last) = (places.first()?, places.last()?);
    if places.len() < 2 {
        return None;
    }
    let mut url = url::Url::parse("https://www.google.com/maps/dir/").ok()?;
    url.query_pairs_mut()
        .append_pair("api", "1")
        .append_pair("travelmode", "walking")
        .append_pair("origin", first)
        .append_pair("destination", last)
        .append_pair("waypoints", &places[1..places.len() - 1].join("|"));
    Some(url.into())
}

/// Words that stand on their own begin as a sentence does.
fn capital(mut runs: Vec<Run>) -> Vec<Run> {
    if let Some(Run::Plain(first)) = runs.first_mut() {
        *first = super::super::parts::capital(first).into();
    }
    runs
}

impl AnswerLayer {
    /// What a day looks like: the first of its stops that has a picture.
    fn view_of(
        &mut self,
        day: &Day,
        taken: &mut Vec<Cite>,
        on: On,
        cx: &mut Context<Self>,
    ) -> Option<(Cite, Still)> {
        let pages: Vec<Cite> = day
            .stops
            .iter()
            .map(|s| s.page)
            .filter(|n| *n > 0)
            .collect();
        pages.into_iter().find_map(|n| {
            let source = on.doc.source(n).cloned();
            let still = self.page_look(source.as_ref(), cx);
            (!still.is_none() && !taken.contains(&n)).then(|| {
                taken.push(n);
                (n, still)
            })
        })
    }

    pub(super) fn days(
        &mut self,
        (days, costs): (&[Day], Option<&Costs>),
        on: On,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let s = on.sight.scale;
        let mut taken = Vec::new();
        let mut views: Vec<_> = days
            .iter()
            .map(|day| self.view_of(day, &mut taken, on, cx))
            .collect();
        // One view for some of the days would leave holes over the others.
        let seen = views.iter().flatten().count();
        let one = (on.both() && (seen < days.len() || days.len() == 1))
            .then(|| views.iter_mut().find_map(Option::take))
            .flatten();
        if one.is_some() || seen < days.len() {
            views.iter_mut().for_each(|v| *v = None);
        }
        let mut costs = costs;
        let (left, right) = match one.is_some() {
            true => (
                (on.width * SHARE).round(),
                on.width - (on.width * SHARE).round() - 36.,
            ),
            false => (0., on.width),
        };
        let across = match (on.both(), one.is_some(), days.len()) {
            (true, false, n) if n <= ACROSS => n.max(1),
            (true, false, _) => 3,
            _ => 1,
        };
        let wide = ((right - APART * (across - 1) as f32) / across as f32).floor();
        // A single day without a view is read in lines of a good length.
        let wide = wide.min(if across == 1 { LINE } else { wide });
        let mut number = 0;
        let mut columns = Vec::with_capacity(days.len());
        for (i, (day, view)) in days.iter().zip(views).enumerate() {
            let column = self.day_of((i, false), day, view, number, on.wide(wide), cx);
            number += day.stops.len();
            columns.push(self.coming(("day", i), column.w(s.at(wide)), on.sight));
        }
        let columns = div()
            .flex()
            .flex_wrap()
            .items_start()
            .gap(s.at(APART))
            .children(columns);
        let main = match one {
            Some((n, still)) => {
                let plate = self.plate(n, still, None, on, cx);
                let part = self.came("plate");
                // As high as the days beside it, as far as that shows a view.
                let below = if costs.is_some() { 84. } else { 0. };
                let high = (tall(days) - below).clamp(left * VIEW.0, left * HIGHEST);
                // What it comes to stands under the view, beside the days.
                let money = costs.take().map(|costs| {
                    let money = self.money(costs, on.wide(left));
                    self.coming("money", money, on.sight)
                });
                div()
                    .flex()
                    .items_start()
                    .gap(s.at(36.))
                    .child(
                        div()
                            .flex_none()
                            .w(s.at(left))
                            .flex()
                            .flex_col()
                            .gap(s.of(space::s16()))
                            .child(
                                div()
                                    .relative()
                                    .w_full()
                                    .h(s.at(high))
                                    .child(plate.absolute().size_full().opacity(part)),
                            )
                            .children(money),
                    )
                    .child(div().w(s.at(right)).child(columns))
            }
            None => columns,
        };
        let money = costs.map(|costs| {
            let money = self.money(costs, on);
            self.coming("money", money, on.sight)
        });
        div()
            .flex()
            .flex_col()
            .gap(s.at(APART))
            .child(main)
            .children(money)
            .into_any_element()
    }

    /// What all of the days come to, under one view of where they lead. The
    /// days themselves stand beside it, each in its own column.
    pub(super) fn days_led(
        &mut self,
        (days, costs): (&[Day], Option<&Costs>),
        on: On,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let s = on.sight.scale;
        let mut taken = Vec::new();
        let views = (days.iter()).filter_map(|day| self.view_of(day, &mut taken, on, cx));
        let mut views: Vec<_> = views.collect();
        if views.len() == days.len() && days.len() > 1 {
            // Each day has its own then.
            views.clear();
        }
        // Two beside each other: what they come to, and where they come to
        // nothing, a second view. Until all is said the place stays free.
        let both = !views.is_empty() && on.both();
        let room = usize::from(both && costs.is_none() && !on.open());
        views.truncate(1 + room);
        let each = match both {
            true => ((on.width - APART) / 2.).floor(),
            false => on.width,
        };
        let views: Vec<_> = (views.into_iter().enumerate())
            .map(|(i, (n, mut still))| {
                // It is where they go, and no thing to be seen alone.
                if let Still::Ready { ground, .. } = &mut still {
                    *ground = None;
                }
                let plate = self.plate(n, still, None, on, cx);
                let part = self.came(("plate", i));
                div()
                    .relative()
                    .flex_none()
                    .w(s.at(each))
                    .h(s.at((each * VIEW.0).min(VIEW.1)))
                    .child(plate.absolute().size_full().opacity(part))
            })
            .collect();
        let money = costs.map(|costs| {
            let money = self.money(costs, on.wide(each));
            let money = self.coming("money", money, on.sight);
            money.flex_none().w(s.at(each))
        });
        (!views.is_empty() || money.is_some()).then(|| {
            div()
                .flex()
                .when(!both, |el| el.flex_col())
                .gap(s.at(if both { APART } else { 16. }))
                .children(views)
                .children(money)
                .into_any_element()
        })
    }

    /// The days one after the other, as they stand in a calendar.
    pub(super) fn days_under(
        &mut self,
        days: &[Day],
        on: On,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let s = on.sight.scale;
        let across = match (on.both(), days.len()) {
            (false, _) | (_, 1) => 1,
            (_, 2 | 4) => 2,
            _ => 3,
        };
        let wide = ((on.width - APART * (across - 1) as f32) / across as f32).floor();
        let mut taken = Vec::new();
        let mut views: Vec<_> = days
            .iter()
            .map(|day| self.view_of(day, &mut taken, on, cx))
            .collect();
        // One view for some of the days stands over all they come to.
        if days.len() == 1 || views.iter().any(Option::is_none) {
            views.iter_mut().for_each(|v| *v = None);
        }
        let mut number = 0;
        let mut columns = Vec::with_capacity(days.len());
        for (i, (day, view)) in days.iter().zip(views).enumerate() {
            let last = i + 1 == days.len() || (i + 1) % across == 0;
            let column = self.day_of((i, !last), day, view, number, on.wide(wide), cx);
            number += day.stops.len();
            columns.push(self.coming(("day", i), column.w(s.at(wide)), on.sight));
        }
        div()
            .flex()
            .flex_wrap()
            .items_start()
            .gap(s.at(APART))
            .children(columns)
            .into_any_element()
    }

    fn day_of(
        &mut self,
        (at, leads): (usize, bool),
        day: &Day,
        view: Option<(Cite, Still)>,
        before: usize,
        on: On,
        cx: &mut Context<Self>,
    ) -> Div {
        let (s, look) = (on.sight.scale, on.sight.look);
        let view = view.map(|(n, still)| {
            let go = self.turn_to(n, on);
            let site = on.doc.source(n).map(|s| s.site.clone()).unwrap_or_default();
            div()
                .id(("view", at))
                .role(gpui::Role::Link)
                .aria_label(format!("Open {site}"))
                .tab_index(0)
                .focus_visible(|el| el.shadow(look.focus_halo()))
                .h(s.at((on.width * VIEW.0).min(VIEW.1)))
                .mb(s.of(space::s4()))
                .rounded(s.of(radius::card()))
                .shadow(look.shadow(Depth::Control))
                .cursor_pointer()
                .on_click(move |_, window, cx| go(window, cx))
                .child(Pane {
                    still,
                    corner: radius::card(),
                    scale: s,
                })
        });
        let note = (!day.note.is_empty()).then(|| {
            let level = s.at(under(text::title()) - under(text::small()));
            let note = div().flex_none().max_w(gpui::relative(0.6)).mb(level);
            note.child(Prose {
                id: format!("note-{at}").into(),
                runs: capital(self.runs(on.doc, &day.note, on.sight)),
                step: text::small(),
                ink: look.ink.tertiary,
                lines: Some(1),
                trace: on.trace.clone(),
                open: self.follows(cx),
                scale: s,
            })
        });
        let name = on
            .trace
            .words(day.name.clone(), text::title(), 2, look.ink.primary, s);
        let head = (!day.name.is_empty()).then(|| {
            div()
                .flex()
                .items_end()
                .gap(s.of(space::s12()))
                .map(|el| match leads && note.is_none() {
                    // One day leads to the next.
                    true => el.child(name.flex_none()).child(
                        div()
                            .flex_1()
                            .h(line::edge())
                            .mr(s.at(8. - APART))
                            .mb(s.at(f32::from(text::title().line) / 2.))
                            .bg(on.sight.ink(false)),
                    ),
                    false => el.child(name.flex_1()),
                })
                .children(note)
        });
        let stops: Vec<AnyElement> = day
            .stops
            .iter()
            .enumerate()
            .map(|(i, stop)| self.stop(before + i, stop, on, cx))
            .collect();
        let way = way(day).map(|url| {
            let go = self.lead_to(url, cx);
            let place = WALK + at;
            let ink = match self.at == Some(place) {
                true => look.ink.primary,
                false => look.ink.secondary,
            };
            // One more line of the day, with its sign where the numbers are.
            let words = "Walk it on the map";
            div().flex().child(
                div()
                    .id(("walk", at))
                    .role(gpui::Role::Link)
                    .aria_label(format!("{words}, {}", day.name))
                    .tab_index(0)
                    .rounded(s.of(radius::mark()))
                    .cursor_pointer()
                    .focus_visible(|el| el.border(line::focus()).border_color(look.focus))
                    .on_hover(self.points(place, cx))
                    .on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        go(window, cx);
                    })
                    .child(Led {
                        sign: Sign::Pin,
                        words: words.into(),
                        ink,
                        scale: s,
                    }),
            )
        });
        div()
            .flex()
            .flex_col()
            .gap(s.of(space::s12()))
            .map(|el| match on.apart {
                // The day before leads to its name.
                true => el.children(head).children(view),
                false => el.children(view).children(head),
            })
            .children(stops)
            .children(way)
    }

    fn stop(&mut self, at: usize, stop: &Stop, on: On, cx: &mut Context<Self>) -> AnyElement {
        let (s, look) = (on.sight.scale, on.sight.look);
        let go = match (stop.url.is_empty(), stop.page) {
            (false, _) => Some(self.lead_to(stop.url.clone(), cx)),
            (true, 0) => None,
            (true, n) => Some(self.turn_to(n, on)),
        };
        let why = (!stop.why.is_empty()).then(|| {
            Prose {
                id: format!("why-{at}").into(),
                runs: capital(self.runs(on.doc, &stop.why, on.sight)),
                step: text::body(),
                ink: look.ink.tertiary,
                lines: None,
                trace: on.trace.clone(),
                open: self.follows(cx),
                scale: s,
            }
            .into_any_element()
        });
        let place = STOP + at;
        let over = self.at == Some(place) || stop.page > 0 && self.hover == Some(stop.page);
        let row = Row {
            number: at + 1,
            at: stop.at.clone().into(),
            name: stop.name.clone().into(),
            why,
            over: go.is_some().then_some(over),
            trace: on.trace.clone(),
            scale: s,
        };
        div()
            .id(("stop", at))
            .when_some(go, |el, go| {
                el.role(gpui::Role::Link)
                    .aria_label(stop.name.clone())
                    .tab_index(0)
                    .cursor_pointer()
                    .focus_visible(|el| el.border(line::focus()).border_color(look.focus))
                    .on_hover(self.points(place, cx))
                    .on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        go(window, cx);
                    })
            })
            .child(row)
            .into_any_element()
    }

    /// What it comes to, and what that leaves of what there is.
    pub(super) fn money(&self, costs: &Costs, on: On) -> Money {
        let said = |value: i64| -> SharedString {
            zephium_host::cards::runs::regional(&costs.say(value)).into()
        };
        let mut shares: Vec<Share> = costs
            .items
            .iter()
            .map(|item| Share {
                value: said(item.value),
                name: match (item.page, item.times) {
                    (_, Some(n)) => {
                        format!("{}, {n} × {}", item.name, said(item.value / i64::from(n)))
                    }
                    _ => item.name.clone(),
                }
                .into(),
                part: item.value as f32,
                source: (item.page > 0).then_some(item.page),
                aside: item.page == 0,
                left: false,
                over: false,
            })
            .collect();
        let limit = costs.limit.map(said).unwrap_or_default();
        match costs.left() {
            Some(left) if left != 0 => shares.push(Share {
                value: said(left.abs()),
                name: match left > 0 {
                    true => format!("Left of {limit}"),
                    false => format!("Over {limit}"),
                }
                .into(),
                part: left.abs() as f32,
                source: None,
                aside: false,
                left: left > 0,
                over: left < 0,
            }),
            Some(_) => {}
            // Nobody said what there is to spend, so it is only added up.
            None if costs.items.len() > 1 => shares.push(Share {
                value: said(costs.sum()),
                name: "Together".into(),
                part: 0.,
                source: None,
                aside: false,
                left: true,
                over: false,
            }),
            None => {}
        }
        Money {
            shares,
            width: on.width,
            trace: on.trace.clone(),
            scale: on.sight.scale,
        }
    }

    /// The same where it is one part of a page.
    pub(in crate::shell::answer) fn days_in(
        &mut self,
        (days, costs): (&[Day], Option<&Costs>),
        doc: &AnswerView,
        width: f32,
        (sight, trace): (&Sight, &Trace),
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let on = On {
            doc,
            sight,
            trace,
            width,
            free: true,
            led: false,
            way: false,
            apart: false,
        };
        if days.is_empty() {
            return match costs {
                Some(costs) => self.money(costs, on).into_any_element(),
                None => div().into_any_element(),
            };
        }
        self.days((days, costs), on, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_way_goes_through_the_places_of_a_day() {
        let stop = |place: &str| Stop {
            name: "there".into(),
            place: place.into(),
            ..Stop::default()
        };
        let day = |places: &[&str]| Day {
            stops: places.iter().map(|p| stop(p)).collect(),
            ..Day::default()
        };
        assert_eq!(way(&day(&["Rossio, Lisbon", ""])), None);
        let got = way(&day(&["Rossio, Lisbon", "", "Largo do Carmo", "Sé"])).unwrap();
        assert!(got.contains("origin=Rossio%2C+Lisbon&destination=S%C3%A9"));
        assert!(got.ends_with("waypoints=Largo+do+Carmo"));
    }
}
