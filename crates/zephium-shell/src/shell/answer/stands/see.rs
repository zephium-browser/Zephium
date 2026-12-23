//! One thing to see: a film, a book, a place, a single product. It is there
//! before the words about it, and whether it is for them stands beside it.

use zephium_host::cards::runs::{currency, spoken, Item, Known, Shows};
use zephium_ui::material::{edge_layer, Reach, Relief};
use zephium_ui::parts::answer::figure;
use zephium_ui::parts::found::{Mark, Pane, Shelf, Shot, Still, Top, Way, Whose};
use zephium_ui::sign::{Glyph, Sign};
use zephium_ui::tokens::{line, radius, size, Depth};

use super::*;

const TALL: f32 = 420.;
/// Narrower than this, a picture is of a whole page.
const PAGE: f32 = 0.6;
/// How much of the width a picture takes, and how narrow a tall one may be.
const SHARE: f32 = 0.63;
/// From here on what is known of it stands beside its picture, and not under.
const ROOMY: f32 = 900.;
const THIN: f32 = 290.;
const BESIDE: f32 = 36.;
/// More pictures of it stand in a row under the first.
const ROW: f32 = 150.;
const MORE: usize = 4;
const WAYS: usize = 3;
/// Marks from others that stand beside the name.
const MARKS: usize = 3;

/// Whether others gave this as a mark: "8.5/10" or "94 %".
fn score(words: &str) -> bool {
    let words = words.trim();
    let number = |s: &str| {
        let s = s.trim();
        !s.is_empty() && s.chars().all(|c| c.is_ascii_digit() || ".,".contains(c))
    };
    match (words.split_once('/'), words.strip_suffix('%')) {
        (Some((got, of)), _) => number(got) && number(of),
        (_, Some(part)) => number(part),
        _ => false,
    }
}

/// What it costs there, where that is all that is said of it.
fn cost(item: &Item) -> Option<String> {
    let said = spoken(&item.detail).trim_end_matches('.').to_owned();
    let priced = said.contains(|c: char| c.is_ascii_digit()) && said.split(' ').any(currency);
    (priced && said.chars().count() <= 20).then_some(said)
}

impl AnswerLayer {
    pub(super) fn see(
        &mut self,
        layout: &Layout,
        on: On,
        cx: &mut Context<Self>,
    ) -> (AnyElement, AnyElement) {
        let Stands::Work {
            name,
            about,
            shows,
            facts,
            further,
        } = &layout.stands
        else {
            return (div().into_any_element(), div().into_any_element());
        };
        let (s, both) = (on.sight.scale, on.both());
        let marks: Vec<&(String, Known)> = facts
            .iter()
            .filter(|(_, known)| score(&spoken(known.words())) && known.page().is_some())
            .take(MARKS)
            .collect();
        let known: Vec<&(String, Known)> = facts
            .iter()
            .filter(|fact| !marks.iter().any(|m| std::ptr::eq(*m, *fact)))
            .collect();
        let head = match name {
            Some(name) => self.named(name, about.as_ref(), &marks, on),
            None => self.verdict(layout, on, cx),
        };
        let mut pictures = Vec::new();
        let mut films = Vec::new();
        for show in shows {
            match show {
                Shows::Picture(n, alt) => {
                    let source = on.doc.source(*n).cloned();
                    let still = self.page_look(source.as_ref(), cx);
                    if !still.is_none() {
                        pictures.push((*n, still, SharedString::from(alt.clone())));
                    }
                }
                Shows::Any(pages) => {
                    // The one that fills the place best stands for it.
                    let mut best: Option<(f32, Cite, Still)> = None;
                    for n in pages {
                        let source = on.doc.source(*n).cloned();
                        let still = self.page_look(source.as_ref(), cx);
                        let shape = match &still {
                            Still::None => continue,
                            Still::Coming => 0.,
                            Still::Ready { image, .. } => crate::media::aspect(image).min(1.8),
                        };
                        if best.as_ref().is_none_or(|b| shape > b.0) {
                            best = Some((shape, *n, still));
                        }
                    }
                    pictures.extend(best.map(|(_, n, still)| (n, still, SharedString::default())));
                }
                Shows::Film { url, title } => films.push((url.clone(), title.clone())),
            }
        }
        // A film is its own picture where there is no other.
        if pictures.is_empty()
            && let Some((url, title)) = films.first()
        {
            let still = self.look_of(url, cx);
            if !still.is_none() {
                pictures.push((0, still, title.clone().into()));
            }
        }
        let mut pictures = pictures.into_iter();
        let first = pictures.next();
        let shape = first.as_ref().map_or(1.6, |(_, still, _)| match still {
            Still::Ready { image, .. } => crate::media::aspect(image),
            _ => 1.6,
        });
        // A poster is as wide as it is, and no face is cut for it.
        let wide = first.is_some().then_some(if both {
            (TALL * shape).clamp(THIN, on.width * SHARE).round()
        } else {
            on.width
        });
        let tall = (wide.unwrap_or(TALL) / shape).clamp(TALL * 0.6, TALL * 1.1);
        let plate = first.map(|(n, still, _)| {
            self.large = Some(n);
            let plate = self.plate(n, still, films.first(), on, cx);
            let part = self.came("plate");
            plate.opacity(part)
        });
        let left = wide.unwrap_or(0.);
        let right = match (both, plate.is_some()) {
            (true, true) => on.width - left - BESIDE,
            (true, false) => on.width.min(super::super::written::MEASURE),
            _ => on.width,
        };
        let on_right = on.wide(right);
        let under = both && plate.is_some() && on.width < ROOMY && left >= THIN * 1.3;
        let verdict = name
            .is_some()
            .then(|| self.said_beside(layout, on_right, cx));
        let facts = (!known.is_empty()).then(|| {
            let known: Vec<_> = known.iter().map(|(l, v)| (l, v.words())).collect();
            let width = if under { left } else { right };
            let facts = self.facts(on.doc, &known, width, (on.sight, on.trace), cx);
            self.coming("facts", facts, on.sight)
        });
        let ways = (!further.is_empty()).then(|| self.ways(further, on_right, cx));
        let (below, facts) = if under { (facts, None) } else { (None, facts) };
        let beside = div()
            .flex()
            .flex_col()
            .flex_none()
            .w(s.at(right))
            .gap(s.of(space::s24()))
            .children(verdict)
            .children(facts)
            .when_some(ways, |el, ways| el.child(div().flex_1()).child(ways));
        let more: Vec<AnyElement> = pictures
            .take(MORE)
            .map(|(n, still, alt)| self.shot(n, still, alt, on, cx))
            .collect();
        let main = div()
            .flex()
            .flex_col()
            .gap(s.at(NEAR))
            .child(
                div()
                    .flex()
                    .when(!both, |el| el.flex_col())
                    .items_stretch()
                    .gap(s.at(if both { BESIDE } else { APART }))
                    .children(plate.map(|plate| {
                        div()
                            .flex_none()
                            .w(s.at(left))
                            .flex()
                            .flex_col()
                            .gap(s.at(APART))
                            .child(
                                div()
                                    .flex_1()
                                    .min_h(s.at(tall))
                                    .max_h(s.at(tall * STRETCH))
                                    .relative()
                                    .child(plate.absolute().size_full()),
                            )
                            .children(below)
                    }))
                    .child(beside),
            )
            .when(!more.is_empty(), |el| {
                el.child(div().flex().gap(s.at(NEAR)).children(more))
            })
            .into_any_element();
        (head, main)
    }

    /// Its name, what it is, and how good others find it.
    fn named(
        &mut self,
        name: &str,
        about: Option<&Known>,
        marks: &[&(String, Known)],
        on: On,
    ) -> AnyElement {
        let (s, ink) = (on.sight.scale, on.sight.look.ink);
        let step = if on.both() {
            text::display()
        } else {
            text::heading()
        };
        let marks: Vec<Mark> = marks
            .iter()
            .map(|(label, value)| {
                let source = value.page().and_then(|n| on.doc.source(n));
                Mark {
                    value: spoken(value.words()).into(),
                    note: label.clone().into(),
                    whose: source.map_or_else(Whose::default, |source| Whose {
                        name: source.site.clone(),
                        icon: self.tuned(&source.icon, &on.sight.look),
                    }),
                    shelf: Shelf::default(),
                    scale: s,
                }
            })
            .collect();
        let about = about.map(|known| {
            let words = super::super::parts::capital(&spoken(known.words()));
            let words = words.trim_end_matches('.').replace("; ", ", ");
            (on.trace.words(words, text::lead(), 2, ink.secondary, s)).max_w(s.at(LINE))
        });
        let name = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .gap(s.of(space::s4()))
            .child(on.trace.words(name.to_owned(), step, 2, ink.primary, s))
            .children(about);
        let head = div()
            .flex()
            .map(|el| {
                if on.both() {
                    el.items_end()
                } else {
                    el.flex_col()
                }
            })
            .gap(s.of(space::s24()))
            .child(name)
            .when(!marks.is_empty(), |el| {
                el.child(
                    div()
                        .flex()
                        .flex_none()
                        .gap(s.of(space::s32()))
                        .children(marks),
                )
            });
        self.coming("head", head, on.sight).into_any_element()
    }

    /// Whether it is for them, beside the thing.
    fn said_beside(&mut self, layout: &Layout, on: On, cx: &mut Context<Self>) -> Div {
        let (s, look) = (on.sight.scale, on.sight.look);
        let head = layout.head.clone().unwrap_or_default();
        let wide = self.even(&head, figure(), on.width, 5, cx);
        let head = on.trace.words(head, figure(), 5, look.ink.primary, s);
        let head = head.max_w(s.at(wide));
        let words: Vec<Prose> = layout
            .words
            .iter()
            .enumerate()
            .map(|(i, words)| Prose {
                id: format!("told-{i}").into(),
                runs: self.runs(on.doc, words, on.sight),
                step: text::reading(),
                ink: look.ink.secondary,
                lines: None,
                trace: on.trace.clone(),
                open: self.follows(cx),
                scale: s,
            })
            .collect();
        let said = div()
            .flex()
            .flex_col()
            .gap(s.of(space::s12()))
            .child(head)
            .children(words);
        self.coming("told", said, on.sight)
    }

    pub(super) fn plate(
        &mut self,
        n: Cite,
        still: Still,
        film: Option<&(String, String)>,
        on: On,
        cx: &mut Context<Self>,
    ) -> Div {
        let (s, look) = (on.sight.scale, on.sight.look);
        let corner = radius::card();
        let play = film.map(|(url, title)| {
            let go = self.lead_to(url.clone(), cx);
            let round = s.of(size::control_l()) / 2.;
            let name = match title.is_empty() {
                true => "Play".to_owned(),
                false => title.clone(),
            };
            div()
                .id("play")
                .role(gpui::Role::Link)
                .aria_label(format!("Play {name}"))
                .absolute()
                .left(s.of(space::s16()))
                .bottom(s.of(space::s16()))
                .max_w(gpui::relative(0.8))
                .h(round * 2.)
                .rounded(round)
                .flex()
                .items_center()
                .gap(s.of(space::s8()))
                .pl(s.of(space::s12()))
                .pr(s.of(space::s16()))
                .bg(look.tone.overlay)
                .shadow(look.shadow(Depth::Card))
                .cursor_pointer()
                .child(
                    Glyph::new(Sign::Play)
                        .size(s.of(size::icon_m()))
                        .color(look.ink.primary),
                )
                .child(look::words(name, text::label(), 1, look.ink.primary, s))
                .child(edge_layer(round, look.edge(Relief::Raised, Reach::Control)))
                .tab_index(0)
                .on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    go(window, cx);
                })
        });
        let over = self.at == Some(SEEN);
        div()
            .rounded(s.of(corner))
            .shadow(look.shadow(Depth::Card))
            .child(
                div()
                    .id("seen")
                    .size_full()
                    .when(n > 0, |el| {
                        let go = self.turn_to(n, on);
                        el.cursor_pointer()
                            .on_click(move |_, window, cx| go(window, cx))
                            .on_hover(self.points(SEEN, cx))
                    })
                    .child(match still {
                        Still::Ready {
                            image,
                            ground: None,
                            seen,
                        } if crate::media::aspect(&image) < PAGE => div()
                            .size_full()
                            .opacity(seen)
                            .child(Top {
                                image,
                                corner: s.of(corner),
                            })
                            .into_any_element(),
                        still => Pane {
                            still,
                            corner,
                            scale: s,
                        }
                        .into_any_element(),
                    }),
            )
            .when(over && play.is_none(), |el| {
                let site = on.doc.source(n).map(|s| s.site.clone());
                el.children(site.map(|site| {
                    div()
                        .absolute()
                        .left(s.of(space::s12()))
                        .bottom(s.of(space::s12()))
                        .px(s.of(space::s12()))
                        .py(s.of(space::s6()))
                        .rounded_full()
                        .bg(look.tone.overlay)
                        .child(look::words(site, text::small(), 1, look.ink.primary, s))
                }))
            })
            .children(play)
    }

    fn shot(
        &mut self,
        n: Cite,
        picture: Still,
        alt: SharedString,
        on: On,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let s = on.sight.scale;
        let place = SEEN + n as usize;
        let shape = match &picture {
            Still::Ready { image, .. } => crate::media::aspect(image).clamp(0.6, 2.),
            _ => 1.6,
        };
        let go = self.turn_to(n, on);
        let shot = div()
            .id(("shot", n as usize))
            .flex_none()
            .h(s.at(ROW))
            .w(s.at(ROW * shape))
            .cursor_pointer()
            .on_hover(self.points(place, cx))
            .on_click(move |_, window, cx| go(window, cx))
            .child(Shot {
                picture,
                leads: alt,
                shelf: Shelf {
                    over: self.at == Some(place),
                    ..Shelf::default()
                },
                scale: s,
            });
        self.coming(("shot", n), shot, on.sight).into_any_element()
    }

    /// Where to go on with it: where it can be watched, bought or read, each
    /// a place to press and what it says there.
    pub(super) fn ways(&mut self, items: &[Item], on: On, cx: &mut Context<Self>) -> Div {
        let (s, look) = (on.sight.scale, on.sight.look);
        let ways: Vec<(Way, &Item)> = items
            .iter()
            .take(WAYS)
            .enumerate()
            .map(|(i, item)| {
                let site = crate::media::site_name(&item.url).unwrap_or_default();
                let source = on.doc.sources.iter().find(|s| s.site.as_ref() == site);
                let way = Way {
                    name: item.name.clone().into(),
                    note: cost(item).unwrap_or_default().into(),
                    icon: source.and_then(|source| self.tuned(&source.icon, &look)),
                    main: i == 0,
                    shelf: Shelf {
                        over: self.at == Some(WAY + i),
                        ..Shelf::default()
                    },
                    scale: s,
                };
                (way, item)
            })
            .collect();
        let wide = ways.iter().map(|(way, _)| way.width(cx));
        let wide = wide.fold(0., f32::max).min(on.width / 2.).ceil();
        let rows: Vec<_> = ways
            .into_iter()
            .enumerate()
            .map(|(i, (way, item))| {
                let site = crate::media::site_name(&item.url).unwrap_or_default();
                let go = self.lead_to(item.url.clone(), cx);
                let said = match cost(item) {
                    Some(_) => String::new(),
                    None => super::super::parts::capital(&spoken(&item.detail)),
                };
                let said = said.trim_end_matches('.').to_owned();
                let own = way.width(cx).min(on.width);
                div()
                    .flex()
                    .items_center()
                    .gap(s.of(space::s12()))
                    .child(
                        div().flex_none().w(s.at(wide)).child(
                            div()
                                .id(("way", i))
                                .role(gpui::Role::Link)
                                .aria_label(format!("{}, {site}", item.name))
                                .w(s.at(own))
                                .h(s.at(Way::HEIGHT))
                                .rounded_full()
                                .cursor_pointer()
                                .tab_index(0)
                                .focus_visible(|el| {
                                    el.border(line::focus()).border_color(look.focus)
                                })
                                .on_hover(self.points(WAY + i, cx))
                                .on_click(move |_, window, cx| {
                                    cx.stop_propagation();
                                    go(window, cx);
                                })
                                .child(way),
                        ),
                    )
                    .child(
                        look::words(
                            if said.is_empty() { site } else { said },
                            text::body(),
                            2,
                            look.ink.secondary,
                            s,
                        )
                        .flex_1(),
                    )
            })
            .collect();
        self.coming(
            "ways",
            div()
                .flex()
                .flex_col()
                .gap(s.of(space::s8()))
                .children(rows),
            on.sight,
        )
    }
}

/// What stands for a way on among what can be pointed at.
const WAY: usize = 1 << 13;

/// What stands for the pictures among what can be pointed at.
const SEEN: usize = 1 << 12;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mark_is_told_from_a_length() {
        assert!(score("8.5/10") && score("94%") && score("94 %"));
        assert!(!score("106 minutes") && !score("2014") && !score("ANC 24/7"));
    }
}
