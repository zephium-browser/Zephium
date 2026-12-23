//! Things to choose from. The one to take is seen large, with what decides
//! beside it, and the others stand under that, each with when it is better.

use gpui::prelude::FluentBuilder as _;
use zephium_host::cards::runs::{currency, spoken, Hand, Known, Place, Section, Spot, Thing};
use zephium_ui::material::{focus_ring, Lit as _, Reach, Relief};
use zephium_ui::parts::answer::{
    figure, site_mark, Act, Held, Measure, Offer, Offered, Plate, Run,
};
use zephium_ui::parts::found::Still;
use zephium_ui::parts::Typed as _;
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{line, radius, Depth, Step};

use super::super::hands::Where;
use super::*;

/// How wide its picture stands when it is upright, and when it lies.
const PLATE: (f32, f32) = (404., 480.);
const TALL: (f32, f32) = (240., 404.);
/// From here on a picture lies.
const LIES: f32 = 1.4;
/// From here on what is said of one stands two in a row.
const PAIR: f32 = 440.;
/// The air inside the sheet of the one to take.
const ON_SHEET: f32 = 28.;
/// A figure with more letters than these is words.
const FIGURE: usize = 14;

/// A thing with what is known of it, as it is drawn.
pub(super) struct One {
    pub is: Offered,
    pub told: Vec<(SharedString, Vec<Run>)>,
    pub page: Option<Cite>,
    /// Where it is, when no page of it was read.
    pub url: String,
    /// The thing in words, to keep it.
    pub kept: String,
}

/// The figure someone looks for, and what is said with it: "$349 at Newegg".
fn parted(words: &str) -> (String, String) {
    let numeric = |word: &str| word.contains(|c: char| c.is_ascii_digit()) || currency(word);
    let mut end = 0;
    for word in words.split_inclusive(' ') {
        if !numeric(word.trim()) {
            break;
        }
        end += word.len();
        // What follows is said with it, and not a part of it.
        if word.trim_end().ends_with([',', ';']) {
            break;
        }
    }
    let (value, note) = words.split_at(end);
    let has = |s: &str| s.contains(|c: char| c.is_ascii_digit());
    if has(value) && value.trim().chars().count() <= FIGURE {
        let value = value.trim().trim_end_matches([',', ';']);
        return (value.into(), note.trim().into());
    }
    (words.into(), String::new())
}

/// An amount and what it is an amount of: "100,000 events", "$9".
fn measured(words: &str) -> Option<(f64, String)> {
    let words = words.trim().trim_start_matches(['~', '≈']).trim_start();
    let from = words.find(|c: char| c.is_ascii_digit())?;
    let before = words[..from].trim();
    if before.chars().count() > 3 || before.contains(['-', '−']) {
        return None;
    }
    let digits = words[from..]
        .find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | ',')))
        .map_or(words.len(), |n| from + n);
    let number = words[from..digits].trim_end_matches(['.', ',']);
    let point = number.rfind(['.', ',']).filter(|at| {
        // Three figures after the only mark of its kind are thousands.
        let kinds = number.contains('.') && number.contains(',');
        kinds || number.len() - at - 1 != 3 && number.matches(&number[*at..=*at]).count() == 1
    });
    let whole: String = number
        .char_indices()
        .filter(|(at, c)| c.is_ascii_digit() || Some(*at) == point)
        .map(|(_, c)| if c.is_ascii_digit() { c } else { '.' })
        .collect();
    let after = words[digits..].trim_start_matches(|c: char| c == '-' || c.is_whitespace());
    let unit = after
        .split(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | '(' | '.'))
        .next()
        .unwrap_or_default();
    // A span or a date is no amount.
    if unit.starts_with(|c: char| c.is_ascii_digit() || matches!(c, '–' | '-')) {
        return None;
    }
    Some((
        whole.parse().ok()?,
        format!("{before}{}", unit.to_lowercase()),
    ))
}

/// How much each is of the most of them, where they are amounts of the same.
fn shares(said: &[String]) -> Vec<Option<f32>> {
    let amounts: Vec<_> = said.iter().map(|words| measured(words)).collect();
    let mut known = amounts.iter().flatten();
    let first = known.next();
    let same = first.is_some_and(|(_, unit)| known.clone().all(|(_, other)| other == unit));
    let most = amounts.iter().flatten().map(|(n, _)| *n).fold(0., f64::max);
    let several = amounts.iter().flatten().count() > 1;
    let differ = first.is_some_and(|(n, _)| amounts.iter().flatten().any(|(other, _)| other != n));
    if !same || !several || !differ || most <= 0. {
        return vec![None; said.len()];
    }
    let part = |n: f64| (n / most) as f32;
    amounts
        .into_iter()
        .map(|amount| amount.map(|(n, _)| part(n)))
        .collect()
}

impl AnswerLayer {
    fn one(&mut self, thing: &Thing, on: On, cx: &mut Context<Self>) -> One {
        let price: Option<&Known> = thing.price();
        let (value, mut note) = price.map_or_else(Default::default, |k| parted(&spoken(k.words())));
        let page = thing.page;
        let from = price.and_then(Known::page).or(page);
        let source = from.and_then(|n| on.doc.source(n));
        // Beside the page it is from, a place on it has a number for a name,
        // and that stands with the words already.
        let source = source.filter(|s| on.free || s.site.parse::<Cite>().is_err());
        let source = source.cloned();
        let site = source.as_ref().map(|s| s.site.clone()).unwrap_or_default();
        let whose = site.split('.').next().unwrap_or_default().to_lowercase();
        if !whose.is_empty() && note.to_lowercase().contains(&whose) {
            note = String::new();
        }
        let own = page.filter(|_| thing.own).and_then(|n| on.doc.source(n));
        let own = own.cloned();
        let is = Offered {
            name: thing.name.clone().into(),
            figure: value.into(),
            note: note.into(),
            picture: self.page_look(own.as_ref(), cx),
            icon: source.and_then(|s| self.tuned(&s.icon, &on.sight.look)),
            site,
        };
        let told = thing
            .places
            .iter()
            .filter_map(|(label, place)| {
                let words = match place {
                    Place::Known(known) if Some(known) == price => return None,
                    Place::Known(known) => known.words(),
                    Place::Said(words) => words,
                    Place::Empty => return None,
                };
                Some((label.clone().into(), self.runs(on.doc, words, on.sight)))
            })
            .collect();
        let kept = std::iter::once(thing.name.clone())
            .chain(thing.places.iter().filter_map(|(label, place)| {
                let words = match place {
                    Place::Known(known) => spoken(known.words()),
                    Place::Said(words) => spoken(words),
                    Place::Empty => return None,
                };
                Some(format!("{label}: {words}"))
            }))
            .collect::<Vec<_>>()
            .join("\n");
        One {
            is,
            told,
            page,
            url: String::new(),
            kept,
        }
    }

    /// Where a thing leads.
    fn way_to(
        &self,
        one: &One,
        on: On,
        cx: &mut Context<Self>,
    ) -> Option<zephium_ui::parts::Handler> {
        match one.page {
            Some(n) => Some(self.turn_to(n, on)),
            None => (!one.url.is_empty()).then(|| self.lead_to(one.url.clone(), cx)),
        }
    }

    /// Whether they stand on one sheet, none of them seen large.
    pub(super) fn flat(&mut self, layout: &Layout, on: On, cx: &mut Context<Self>) -> bool {
        let Stands::Choice { things, pick, .. } = &layout.stands else {
            return false;
        };
        let seen = pick.and_then(|i| things.get(i));
        let seen = seen.is_some_and(|t| !self.one(t, on, cx).is.picture.is_none());
        !seen
            && things.first().is_some_and(|t| t.places.len() > 1)
            && (2..=4).contains(&things.len())
    }

    pub(super) fn choice(&mut self, layout: &Layout, on: On, cx: &mut Context<Self>) -> AnyElement {
        let Stands::Choice {
            things,
            pick,
            drawn,
            table,
        } = &layout.stands
        else {
            return div().into_any_element();
        };
        let ones: Vec<One> = things.iter().map(|t| self.one(t, on, cx)).collect();
        let own = things.iter().filter(|t| t.own);
        self.stood = own.filter_map(|t| t.page).collect();
        let most = ones.iter().map(|o| o.told.len()).max().unwrap_or(0);
        let explains = drawn.and_then(|id| on.doc.blocks.iter().find(|b| b.id == id));
        let (sight, s) = (on.sight, on.sight.scale);
        let seen = pick.and_then(|i| ones.get(i));
        let seen = seen.is_some_and(|one| !one.is.picture.is_none());
        // Without a picture of the one to take there is nothing to stand large, and
        // they are held against each other, line by line.
        let fits = if on.both() { 2..=6 } else { 2..=3 };
        if !seen && most > 1 && fits.contains(&things.len()) {
            let held = self.held((things, ones), (*pick, layout.chosen), *table, on, cx);
            let explains = explains.and_then(|b| {
                let width = on.width.min(super::super::written::MEASURE);
                self.said(on.doc, b, width, (sight, on.trace), true, cx)
            });
            return div()
                .flex()
                .flex_col()
                .gap(s.at(APART))
                .child(self.coming("held", held, sight))
                .children(explains)
                .into_any_element();
        }
        let named = layout.head.as_deref().unwrap_or_default().to_lowercase();
        let mut taken = None;
        let mut others = Vec::new();
        for (i, one) in ones.into_iter().enumerate() {
            if *pick == Some(i) {
                taken = Some((i, one));
            } else {
                others.push((i, one));
            }
        }
        let Some((i, mut one)) = taken else {
            return self.offers(others, 3, on, cx).into_any_element();
        };
        let mut picture = std::mem::take(&mut one.is.picture);
        let seen = !picture.is_none();
        let shape = match &picture {
            Still::Ready { image, .. } => crate::media::aspect(image),
            _ => 1.6,
        };
        // Its place has the shape of a picture that lies, so that it fills it.
        if let Still::Ready { ground, .. } = &mut picture
            && shape > LIES
        {
            *ground = None;
        }
        let plate = if shape > LIES { PLATE.1 } else { PLATE.0 };
        let (left, gap) = match (on.both(), seen) {
            (false, _) => (on.width, 0.),
            (true, true) => (plate, 36.),
            (true, false) => (((on.width - APART) * 0.46).round(), APART),
        };
        let right = if on.both() {
            on.width - left - gap
        } else {
            on.width
        };
        let tall = (left / shape).clamp(TALL.0, TALL.1);
        // Ground can go on, a view cannot.
        let ground = matches!(
            picture,
            Still::Ready {
                ground: Some(_),
                ..
            }
        );
        let stretch = if ground { 2. } else { STRETCH };
        self.large = one.page.filter(|_| seen);
        let plate = seen.then(|| {
            let look = sight.look;
            let plate = div()
                .size_full()
                .rounded(s.of(radius::card()))
                .shadow(look.shadow(Depth::Card))
                .child(Plate {
                    still: picture,
                    corner: radius::card(),
                    air: space::s16(),
                    scale: s,
                })
                .into_any_element();
            self.thing(i, &one, plate, on, cx)
        });
        let said = !named.contains(&one.is.name.to_lowercase());
        // Where nothing shows it, a sheet of its own lifts it over the others.
        let inside = if seen { right } else { left - ON_SHEET * 2. };
        // A picture that lies has its words under it, so that the others
        // begin as high as it does.
        let under = seen && (explains.is_some() || shape > LIES && !others.is_empty());
        let own = if under { left } else { inside };
        let words = self.taken((i, one), said, *table, on.wide(own), cx);
        let explains =
            explains.and_then(|b| self.said(on.doc, b, inside, (sight, on.trace), true, cx));
        let others = (!others.is_empty()).then(|| {
            // Beside a picture with its words under it a few reach as far down.
            let across = if seen && !(under && others.len() <= 3) {
                2
            } else {
                1
            };
            self.offers(others, across, on.wide(right), cx)
        });
        let words = self.coming("taken", words, sight);
        let column = |w: f32| {
            div()
                .flex()
                .flex_col()
                .flex_none()
                .gap(s.at(APART))
                .w(s.at(w))
        };
        let (first, second) = match (seen, explains) {
            // What explains it takes the place of the words beside it.
            (true, explains) if under => (
                column(left)
                    .gap(s.at(NEAR))
                    .child(div().h(s.at(tall)).flex_none().children(plate))
                    .child(words),
                column(right)
                    .justify_between()
                    .children(explains)
                    .children(others),
            ),
            (true, _) => (
                // It ends where what is beside it ends, as far as that goes.
                column(left).child(
                    div()
                        .min_h(s.at(tall))
                        .max_h(s.at(tall * stretch))
                        .flex_1()
                        .relative()
                        .children(plate.map(|p| div().absolute().size_full().child(p))),
                ),
                column(right)
                    .justify_between()
                    .child(words)
                    .children(others),
            ),
            (false, explains) => {
                let look = sight.look;
                let whose = match layout.chosen {
                    true => "Your pick",
                    false => "My choice",
                };
                let sheet = div()
                    .flex()
                    .flex_col()
                    .p(s.at(ON_SHEET))
                    .rounded(s.of(radius::card()))
                    .bg(look.tone.raised)
                    .shadow(look.shadow(Depth::Card))
                    .lit(
                        s.of(radius::card()),
                        look.edge(Relief::Raised, Reach::Panel),
                    )
                    .child(look::words(whose, text::label(), 1, look.ink.tertiary, s))
                    .child(div().pt(s.of(space::s8())).child(words))
                    .children(explains.map(|el| div().pt(s.at(ON_SHEET)).child(el)));
                (column(left).child(sheet), column(right).children(others))
            }
        };
        div()
            .flex()
            .when(!on.both(), |el| el.flex_col())
            .items_stretch()
            .gap(s.at(if on.both() { gap } else { NEAR }))
            .child(first)
            .child(second)
            .into_any_element()
    }

    /// What is said of the one to take, straight on the canvas. Its name is
    /// said again only where the head did not.
    fn taken(
        &mut self,
        (i, one): (usize, One),
        named: bool,
        table: u16,
        on: On,
        cx: &mut Context<Self>,
    ) -> Div {
        let (s, look) = (on.sight.scale, on.sight.look);
        let One { is, told, page, .. } = one;
        let labelled = told.len() > 1;
        let each = match labelled && on.width >= PAIR {
            true => ((on.width - NEAR) / 2.).floor(),
            false => on.width,
        };
        let figured = !is.figure.is_empty();
        let large = Step {
            weight: text::title().weight,
            ..text::display()
        };
        let mut whose = (!is.site.is_empty()).then(|| {
            let open = page.map(|n| self.turn_to(n, on));
            let mark = site_mark(is.icon.clone(), &is.site, 16., &look, s);
            let row = div()
                .id(("whose", i))
                .flex()
                .items_center()
                .gap(s.of(space::s6()))
                .child(mark)
                .child(look::words(
                    is.site.clone(),
                    text::label(),
                    1,
                    look.ink.secondary,
                    s,
                ))
                .when(!is.note.is_empty(), |el| {
                    let note = is.note.clone();
                    el.child(look::words(note, text::body(), 1, look.ink.tertiary, s))
                });
            match open {
                Some(open) => row
                    .role(gpui::Role::Link)
                    .aria_label(format!("Open {}", is.site))
                    .cursor_pointer()
                    .on_click(move |_, window, cx| open(window, cx)),
                None => row,
            }
        });
        let of = is.name.to_string();
        // It can be written in where it is a table's.
        let ruled = on
            .doc
            .blocks
            .iter()
            .any(|b| b.id == table && matches!(b.part, Part::Written(Section::Grid { .. })));
        let mut values = Vec::with_capacity(told.len());
        for (at, (label, runs)) in told.into_iter().enumerate() {
            let (step, ink) = (text::reading(), look.ink.primary);
            let place = Where {
                block: table,
                at: Spot::Cell {
                    of: of.clone(),
                    what: label.to_string(),
                },
                words: runs.iter().map(Run::said).collect(),
            };
            let drawn = Prose {
                id: format!("taken-{at}").into(),
                runs,
                step,
                ink,
                lines: None,
                trace: on.trace.clone(),
                open: self.follows(cx),
                scale: s,
            };
            let value = match ruled {
                true => self.open_to(on.doc, place, drawn, (step, ink), on.sight, cx),
                false => drawn.into_any_element(),
            };
            values.push(
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .w(s.at(each))
                    .gap(s.of(space::s2()))
                    .when(labelled, |el| {
                        el.child(look::words(label, text::small(), 1, look.ink.tertiary, s))
                    })
                    .child(value),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap(s.of(space::s12()))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .when(named, |el| {
                        el.child((on.trace).words(is.name, figure(), 2, look.ink.primary, s))
                    })
                    .when(figured, |el| {
                        let figure = (on.trace).words(is.figure, large, 1, look.ink.primary, s);
                        el.child(figure.figures())
                    })
                    .when(figured, |el| {
                        let whose = whose.take();
                        el.children(whose.map(|el| div().flex().pt(s.of(space::s4())).child(el)))
                    }),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_x(s.at(NEAR))
                    .gap_y(s.of(space::s12()))
                    .children(values),
            )
            .children(whose.map(|el| div().flex().child(el)))
    }

    /// The others, `across` of them in a row at most.
    fn offers(
        &mut self,
        ones: Vec<(usize, One)>,
        across: usize,
        on: On,
        cx: &mut Context<Self>,
    ) -> Div {
        let s = on.sight.scale;
        let across = if on.both() || across == 2 && on.width > 480. {
            across.min(ones.len()).max(1)
        } else {
            1
        };
        let wide = (on.width - NEAR * (across as f32 - 1.)) / across as f32;
        // What each says needs a name only where they say several things.
        let labelled = ones.iter().any(|(_, o)| o.told.len() > 1);
        let mut rows: Vec<Vec<AnyElement>> = Vec::new();
        for (at, (i, mut one)) in ones.into_iter().enumerate() {
            let told = std::mem::take(&mut one.told);
            let told = told
                .into_iter()
                .map(|(label, mut runs)| {
                    if let Some(Run::Plain(first)) = runs.first_mut() {
                        *first = super::super::parts::capital(first).into();
                    }
                    (
                        if labelled {
                            label
                        } else {
                            SharedString::default()
                        },
                        runs,
                    )
                })
                .collect();
            let card = Offer {
                id: format!("offer-{i}").into(),
                is: one.is.clone(),
                told,
                over: self.at == Some(i),
                trace: on.trace.clone(),
                open: self.follows(cx),
                scale: s,
            }
            .into_any_element();
            let card = self.thing(i, &one, card, on, cx);
            let card = self.coming(("offer", i), card, on.sight).size_full();
            if at % across == 0 {
                rows.push(Vec::new());
            }
            if let Some(row) = rows.last_mut() {
                row.push(
                    div()
                        .flex_none()
                        .w(s.at(wide))
                        .child(card)
                        .into_any_element(),
                );
            }
        }
        div().flex().flex_col().gap(s.at(NEAR)).children(
            rows.into_iter()
                .map(|row| div().flex().items_stretch().gap(s.at(NEAR)).children(row)),
        )
    }

    /// The mark each goes by: that of its own site, or of a site that is not
    /// also another one's.
    fn marks_of(&self, things: &[Thing], on: On) -> Vec<Option<Arc<RenderImage>>> {
        let plain = |s: &str| -> String {
            let letters = s.chars().filter(|c| c.is_alphanumeric());
            letters.flat_map(char::to_lowercase).collect()
        };
        let read = |t: &Thing| t.page.and_then(|n| on.doc.source(n));
        let site = |s: &Source| {
            let url = s.url.as_deref().and_then(|u| url::Url::parse(u).ok());
            url.and_then(|u| u.host_str().map(plain))
                .unwrap_or_default()
        };
        things
            .iter()
            .map(|thing| {
                let name = plain(thing.name.split_whitespace().next().unwrap_or_default());
                let named = |s: &&Source| name.len() > 2 && site(s).contains(&name);
                let mut all = on.doc.sources.iter().filter(|s| s.icon.is_some());
                let own = all.find(named).or_else(|| {
                    let own = read(thing)?;
                    let shared = things
                        .iter()
                        .filter_map(read)
                        .filter(|s| site(s) == site(own));
                    (shared.count() == 1).then_some(own)
                });
                own.and_then(|s| self.tuned(&s.icon, &on.sight.look))
            })
            .collect()
    }

    /// All of them on one sheet, in the order they were named, with what
    /// decides down the side.
    fn held(
        &mut self,
        (things, ones): (&[Thing], Vec<One>),
        (pick, chosen): (Option<usize>, bool),
        table: u16,
        on: On,
        cx: &mut Context<Self>,
    ) -> Held {
        let (s, look) = (on.sight.scale, on.sight.look);
        let theirs = on.free && self.theirs(on.doc, cx);
        let labels = things.first().map_or(&[][..], |t| &t.places);
        let mut rows = Vec::new();
        for (at, (label, _)) in labels.iter().enumerate() {
            let said: Vec<String> = things
                .iter()
                .map(|t| match t.places.get(at).map(|(_, p)| p) {
                    Some(Place::Known(known)) => spoken(known.words()),
                    Some(Place::Said(words)) => spoken(words),
                    _ => String::new(),
                })
                .collect();
            let parts = shares(&said);
            let mut cells = Vec::new();
            for (i, (thing, words)) in things.iter().zip(said).enumerate() {
                let taken = pick == Some(i);
                let step = Held::step(taken, things.len(), on.width);
                let ink = if taken {
                    look.ink.primary
                } else {
                    look.ink.secondary
                };
                let runs = match thing.places.get(at).map(|(_, p)| p) {
                    Some(Place::Known(known)) => self.runs(on.doc, known.words(), on.sight),
                    Some(Place::Said(words)) => self.runs(on.doc, words, on.sight),
                    _ => vec![],
                };
                // What its own page says of it needs no mark in its column.
                let own = thing.page.and_then(|n| on.doc.source(n)).map(|s| &s.site);
                let runs: Vec<_> = runs
                    .into_iter()
                    .filter(|run| !matches!(run, Run::Mark(c) if Some(&c.site) == own))
                    .collect();
                let id = format!("held-{table}-{at}-{i}");
                // An empty place can be filled in by them.
                let drawn = match runs.is_empty() {
                    true => div().h(s.of(step.line)).into_any_element(),
                    false => Prose {
                        id: id.clone().into(),
                        runs,
                        step,
                        ink,
                        lines: Some(4),
                        trace: on.trace.clone(),
                        open: self.follows(cx),
                        scale: s,
                    }
                    .into_any_element(),
                };
                let said = match theirs {
                    true => {
                        let place = Where {
                            block: table,
                            at: Spot::Cell {
                                of: thing.name.clone(),
                                what: label.clone(),
                            },
                            words,
                        };
                        let id = gpui::ElementId::from(SharedString::from(format!("at-{id}")));
                        self.writable(id, place, drawn, (step, ink), on.sight, cx)
                    }
                    false => drawn,
                };
                cells.push(Measure {
                    said,
                    part: parts.get(i).copied().flatten(),
                });
            }
            rows.push((SharedString::from(label.clone()), cells));
        }
        let mut heads = Vec::new();
        let marks = self.marks_of(things, on);
        for (i, (one, mark)) in ones.into_iter().zip(marks).enumerate() {
            let choice = (pick == Some(i)).then(|| match chosen {
                true => "Your pick".into(),
                false => "My choice".into(),
            });
            let head = Held::head(
                one.is.name.clone(),
                mark,
                choice,
                (things.len(), on.width),
                &look,
                s,
            );
            heads.push(self.thing(i, &one, head.into_any_element(), on, cx));
        }
        let pick = pick.map(|i| match self.pick_from(table) {
            Some((from, part)) => from as f32 + (i as f32 - from as f32) * part,
            None => i as f32,
        });
        Held {
            heads,
            rows,
            pick,
            grown: self.came(("held", table)),
            width: on.width,
            scale: s,
        }
    }

    /// A thing on the canvas that leads to its page. Under the pointer it
    /// says what else can be done with it.
    pub(super) fn thing(
        &mut self,
        i: usize,
        one: &One,
        drawn: AnyElement,
        on: On,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (s, look) = (on.sight.scale, on.sight.look);
        let open = self.way_to(one, on, cx);
        let corner = s.of(radius::card());
        let bar = (self.at == Some(i)).then(|| self.reach(i, one, on, cx));
        let ring = look.focus;
        let lit = self.about.as_ref().is_some_and(|(at, _)| *at == i);
        let key = open.clone();
        div()
            .id(("thing", i))
            .role(gpui::Role::Link)
            .aria_label(one.is.name.clone())
            .tab_index(0)
            .relative()
            .size_full()
            .rounded(corner)
            .cursor_pointer()
            .focus_visible(move |el| el.border(line::focus()).border_color(ring))
            .on_hover(self.points(i, cx))
            .when_some(open, |el, open| {
                el.on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    open(window, cx);
                })
            })
            .when_some(key, |el, open| {
                el.on_key_down(move |e: &gpui::KeyDownEvent, window, cx| {
                    if e.keystroke.key == "enter" {
                        cx.stop_propagation();
                        open(window, cx);
                    }
                })
            })
            .child(drawn)
            .when(lit, |el| el.child(focus_ring(corner, &look)))
            .children(on.free.then(|| self.stood(key_of(i), on.sight)))
            .children(bar)
            .into_any_element()
    }

    /// Opens the page a thing is from.
    pub(super) fn turn_to(&self, n: Cite, on: On) -> zephium_ui::parts::Handler {
        let open = on.trace.open.clone();
        std::rc::Rc::new(move |window, cx| open(n, window, cx))
    }

    /// Notes what the pointer is on.
    pub(super) fn points(
        &self,
        at: usize,
        cx: &mut Context<Self>,
    ) -> impl Fn(&bool, &mut Window, &mut gpui::App) + 'static {
        cx.listener(move |this, over: &bool, _, cx| {
            let to = over.then_some(at);
            if this.at != to && (*over || this.at == Some(at)) {
                this.at = to;
                cx.notify();
            }
        })
    }

    fn reach(&self, i: usize, one: &One, on: On, cx: &mut Context<Self>) -> Div {
        let (s, look, card) = (on.sight.scale, on.sight.look, on.doc.card);
        let (kept, name) = (one.kept.clone(), one.is.name.clone());
        let open = self.way_to(one, on, cx);
        let open = open.map(|go| Act::new("Open", go).sign(Sign::Outside).bare());
        let keep = self.act(cx, move |_, cx| cx.emit(AnswerIntent::Keep(kept.clone())));
        // Only the last answer is asked on from.
        let asks = on.free && self.followed.is_none() && on.doc.next.is_none();
        let ask = asks.then(|| {
            let layer = cx.weak_entity();
            let go: zephium_ui::parts::Handler = std::rc::Rc::new(move |window, cx| {
                let _ = layer.update(cx, |this, cx| {
                    this.ask_about(card, i, name.clone(), window, cx)
                });
            });
            Act::new("Ask about it", go).sign(Sign::Answer).bare()
        });
        let mut hands = vec![];
        let own = match on.doc.stands.as_deref().map(|l| &l.stands) {
            Some(Stands::Choice { table, pick, .. }) => Some((*table, *pick != Some(i))),
            Some(Stands::Parts(parts)) => super::parts::block_of(parts, on).map(|b| (b, false)),
            _ => None,
        };
        if let Some((block, takes)) = own.filter(|_| on.free && self.theirs(on.doc, cx)) {
            let name = one.is.name.to_string();
            if takes {
                let name = name.clone();
                let take = self.act(cx, move |this, cx| {
                    let name = name.clone();
                    this.change(Hand::Take { block, name }, cx)
                });
                hands.push(Act::new("Take this one", take).sign(Sign::Tick).bare());
            }
            let drop = self.act(cx, move |this, cx| {
                let at = Spot::One(name.clone());
                this.change(Hand::Drop { block, at }, cx)
            });
            hands.push(Act::new("Leave it out", drop).sign(Sign::Close).bare());
        }
        let leave = hands.pop();
        let acts = hands
            .into_iter()
            .chain(open)
            .chain([Act::new("Keep as a note", keep).sign(Sign::Note).bare()])
            .chain(ask)
            .chain(leave);
        div()
            .absolute()
            .top(s.of(space::s8()))
            .right(s.of(space::s8()))
            .flex()
            .p(s.of(space::s2()))
            .rounded_full()
            .bg(look.tone.overlay)
            .shadow(look.shadow(Depth::Card))
            .children(
                acts.enumerate()
                    .map(|(n, act)| act.draw(("reach", i << 4 | n), &look, s)),
            )
    }
}

/// What a thing's place is noted under.
pub(super) fn key_of(i: usize) -> u64 {
    key(("thing", i))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amounts_of_the_same_are_held_against_each_other() {
        let part =
            |said: &[&str]| shares(&said.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>());
        assert_eq!(
            part(&["1,000,000 events", "100,000 events"]),
            [Some(1.), Some(0.1)]
        );
        assert_eq!(
            part(&["Nothing, from $9", "50 GB", "100 GB"]),
            [None, Some(0.5), Some(1.)]
        );
        assert_eq!(part(&["€1.299,00", "€649,50"]), [Some(1.), Some(0.5)]);
        // Of different things, of the same amount, and no amounts at all.
        assert_eq!(part(&["1.3 KB", "1 MB"]), [None, None]);
        assert_eq!(part(&["3 seats", "3 seats"]), [None, None]);
        assert_eq!(part(&["In the EU", "2024-2025"]), [None, None]);
    }

    #[test]
    fn a_figure_stands_apart_from_what_is_said_with_it() {
        let parts = |s: &str| {
            let (a, b) = parted(s);
            [a, b]
        };
        assert_eq!(parts("$349 at Newegg"), ["$349", "at Newegg"]);
        assert_eq!(parts("1 299 zł"), ["1 299 zł", ""]);
        assert_eq!(parts("EUR 499, used"), ["EUR 499", "used"]);
        assert_eq!(parts("around €70 a night"), ["around €70 a night", ""]);
        let several = parts("$0/month, 100K events; then Pro $20/month");
        assert_eq!(several, ["$0/month", "100K events; then Pro $20/month"]);
    }
}
