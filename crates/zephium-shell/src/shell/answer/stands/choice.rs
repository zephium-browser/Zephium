//! Things held against each other, and the one to take. However many they are
//! and whatever they are, they stand in one form: beside each other while there
//! is room for it, and else one below the other.

use zephium_canvas::model::search::Columns;
use zephium_host::cards::runs::{spoken, Basis, By, Drawn, Hand, Known, Place, Spot, Thing};
use zephium_ui::material::focus_ring;
use zephium_ui::parts::answer::{Act, Below, Held, HeldRow, Measure, Room, Run, Under};
use zephium_ui::parts::Tooltip;
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{line, radius, Depth};

use super::super::hands::Where;
use super::*;

/// A figure with more letters than these is words.
const FIGURE: usize = 14;
/// Amounts closer to each other than this look the same when they are drawn.
const ALIKE: f32 = 0.85;
/// The least a column is, with a value of a few words in it.
const LEAST: f32 = 116.;
/// From here on what is left stands beside a value as well.
const WITH_ROOM: f32 = 184.;

/// What can be done with a thing, however it is drawn.
pub(super) struct One {
    pub name: SharedString,
    pub page: Option<Cite>,
    /// Where it is, when no page of it was read.
    pub url: String,
    /// The thing in words, to keep it.
    pub kept: String,
}

/// Where the whole of a number ends.
fn point(number: &str) -> Option<usize> {
    number.rfind(['.', ',']).filter(|at| {
        // Three figures after the only mark of its kind are thousands.
        let kinds = number.contains('.') && number.contains(',');
        kinds || number.len() - at - 1 != 3 && number.matches(&number[*at..=*at]).count() == 1
    })
}

/// The first number of a line, as it is written there.
fn number(words: &str) -> Option<&str> {
    let from = words.find(|c: char| c.is_ascii_digit())?;
    let rest = &words[from..];
    let end = rest.find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | ',')));
    let number = rest[..end.unwrap_or(rest.len())].trim_end_matches(['.', ',']);
    Some(number)
}

/// How much one of these takes of what there is for it, and what is left.
fn room_left(said: &str, most: &str) -> Option<(f32, String)> {
    let ((is, unit), (all, of)) = (measured(said)?, measured(most)?);
    if unit != of || all <= 0. {
        return None;
    }
    let (said, given) = (number(said)?, number(most)?);
    let mark = |number: &str| point(number).map(|at| number[at..].to_owned());
    let marks = [said, given].map(mark);
    let places = marks.iter().flatten().map(|m| m.len() - 1).max();
    let mut left = format!("{:.*}", places.unwrap_or(0), (all - is).abs());
    if left.contains('.') {
        left.truncate(left.trim_end_matches('0').trim_end_matches('.').len());
    }
    if marks.iter().flatten().any(|m| m.starts_with(',')) {
        left = left.replace('.', ",");
    }
    let whole = most.replacen(given, &left, 1);
    let says = match (is <= all, most.starts_with(given)) {
        (true, true) => format!("{left} of {most} left"),
        (true, false) => format!("{whole} of {most} left"),
        (false, _) => format!("{whole} over"),
    };
    Some(((is / all) as f32, says))
}

/// How far a number goes on. Thousands are set apart by a space where many
/// people live: "1 299,00 zł".
fn figures(words: &str) -> usize {
    let plain = |s: &str| {
        s.find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | ',')))
            .unwrap_or(s.len())
    };
    let mut end = plain(words);
    let short = (1..=3).contains(&end) && words[..end].chars().all(|c| c.is_ascii_digit());
    if !short {
        return end;
    }
    loop {
        let rest = &words[end..];
        let Some(air) = rest.chars().next().filter(|c| c.is_whitespace()) else {
            return end;
        };
        let next = &rest[air.len_utf8()..];
        let three = next.bytes().take_while(u8::is_ascii_digit).count() == 3;
        if !three {
            return end;
        }
        end += air.len_utf8() + plain(next);
    }
}

/// An amount and what it is an amount of: "100,000 events", "$9".
fn measured(words: &str) -> Option<(f64, String)> {
    let words = words.trim().trim_start_matches(['~', '≈']).trim_start();
    let from = words.find(|c: char| c.is_ascii_digit())?;
    let before = words[..from].trim();
    // "Approx. 640 g" is an amount, "Nothing, from $9" is not.
    let said = before.split_whitespace();
    let said = said.filter(|w| w.contains(char::is_alphabetic)).count();
    if said > 1 || before.chars().count() > 10 || before.contains(['-', '−']) {
        return None;
    }
    let digits = from + figures(&words[from..]);
    let number = words[from..digits].trim_end_matches(['.', ',']);
    let point = point(number);
    let whole: String = number
        .char_indices()
        .filter(|(at, c)| c.is_ascii_digit() || Some(*at) == point)
        .map(|(_, c)| if c.is_ascii_digit() { c } else { '.' })
        .collect();
    let mut after = words[digits..].trim_start_matches(|c: char| c == '-' || c.is_whitespace());
    // "9.0/10" is so much of ten.
    if let Some(of) = after.strip_prefix('/').map(str::trim)
        && !of.is_empty()
        && of.chars().all(|c| c.is_ascii_digit())
    {
        return Some((whole.parse().ok()?, format!("/{of}")));
    }
    let word = |of: &str| -> usize {
        of.find(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | '(' | '.' | '/'))
            .unwrap_or(of.len())
    };
    // "100K events" are as many as "100,000 events".
    let close = after.len() == words.len() - digits;
    let zeros = zephium_search::times(&after[..word(after)], close);
    if zeros.is_some() {
        after = after[word(after)..].trim_start_matches(['.', ' ']);
    }
    let unit = &after[..word(after)];
    // A span or a date is no amount.
    if unit.starts_with(|c: char| c.is_ascii_digit() || matches!(c, '–' | '-')) {
        return None;
    }
    // "4x and 8x" and "$9 for 10,000" are no one amount, "$9, or free" is.
    if after[unit.len()..].contains(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let number: f64 = whole.parse().ok()?;
    Some((
        number * 10_f64.powi(i32::try_from(zeros.unwrap_or(0)).ok()?),
        format!("{before}{unit}").to_lowercase(),
    ))
}

/// How much each is of the most of them, where they are amounts of the same.
fn shares(said: &[String]) -> Vec<Option<f32>> {
    let amounts: Vec<_> = said.iter().map(|words| measured(words)).collect();
    let mut known = amounts.iter().flatten();
    let first = known.next();
    let same = first.is_some_and(|(_, unit)| known.clone().all(|(_, other)| other == unit));
    let most = amounts.iter().flatten().map(|(n, _)| *n).fold(0., f64::max);
    // A share has a whole of its own.
    let most = match first {
        Some((_, unit)) if unit == "%" => most.max(100.),
        Some((_, unit)) if unit.starts_with('/') => unit[1..]
            .parse()
            .ok()
            .filter(|of| *of >= most)
            .unwrap_or(most),
        _ => most,
    };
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

/// What a thing is called, and which one of these it is: what stands behind
/// that in brackets, or after a comma where it is a size, a year or a shop.
pub(super) fn named(name: &str) -> (SharedString, SharedString) {
    let sized = |at: &usize| {
        let rest = &name[*at..];
        rest.starts_with(", at ") || rest.contains(|c: char| c.is_ascii_digit())
    };
    let comma = name.find(", ").filter(sized);
    let at = [name.find(" ("), comma].into_iter().flatten().min();
    let (name, more) = name.split_at(at.unwrap_or(name.len()));
    let more = more.trim_start_matches([',', ' ']);
    let more = match more.strip_prefix('(') {
        Some(more) => more.replacen(')', "", 1),
        None => more.to_owned(),
    };
    (name.trim().to_owned().into(), more.trim().to_owned().into())
}

/// What is said of a thing in one of the rows.
pub(super) fn told(thing: &Thing, at: usize) -> String {
    match thing.places.get(at).map(|(_, p)| p) {
        Some(Place::Known(known)) => spoken(known.words()),
        Some(Place::Said(words)) => spoken(words),
        _ => String::new(),
    }
}

/// Where a value is from that no page says.
fn whence(known: &Known) -> Option<&'static str> {
    match known.basis() {
        Basis::Page(_) | Basis::Here(_) => None,
        Basis::Asked => Some("From your own words"),
        Basis::Before => Some("From the answer before"),
        Basis::Worked => Some("Worked out from the values beside it"),
    }
}

/// A value that is seen at once: an amount with no more than a word to it.
fn is_figure(said: &str) -> bool {
    let short = said.chars().count() <= FIGURE;
    short && measured(said).is_some()
}

/// The one row that is drawn: what has to fit into something, or else the
/// amounts that lie furthest apart where more is better. What is nothing has
/// no length, and says enough. While values are missing it is the one that
/// will be drawn, by what is there of it.
fn measured_row(rows: &[Vec<String>], by: &[Option<By>], open: bool) -> Option<usize> {
    let apart = |said: &Vec<String>, by: &By| {
        let there: Vec<_> = said.iter().filter(|s| !s.is_empty()).cloned().collect();
        if there.len() < said.len() && !open {
            return None;
        }
        if let By::Within(most) = by {
            let fits = there.iter().all(|said| room_left(said, most).is_some());
            return (fits && !there.is_empty()).then_some(0.);
        }
        if let [one] = &there[..] {
            return measured(one).map(|_| ALIKE);
        }
        let parts: Vec<f32> = shares(&there).into_iter().flatten().collect();
        let least = parts.iter().copied().fold(1., f32::min);
        (parts.len() == there.len() && least > 0. && least <= ALIKE).then_some(least)
    };
    let known = rows.iter().zip(by).enumerate();
    let known = known.filter_map(|(at, (said, by))| Some((at, apart(said, by.as_ref()?)?)));
    let row = known.min_by(|a, b| a.1.total_cmp(&b.1));
    row.map(|(at, _)| at)
}

impl AnswerLayer {
    pub(super) fn one(thing: &Thing) -> One {
        let places = thing.places.iter().filter_map(|(label, place)| {
            let words = match place {
                Place::Known(known) => spoken(known.words()),
                Place::Said(words) => spoken(words),
                Place::Open => "not measured".to_owned(),
                Place::Unsaid => "not stated".to_owned(),
                Place::Empty => return None,
            };
            Some(format!("{label}: {words}"))
        });
        One {
            name: thing.name.clone().into(),
            page: thing.page,
            url: String::new(),
            kept: (std::iter::once(thing.name.clone()).chain(places))
                .collect::<Vec<_>>()
                .join("\n"),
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

    pub(super) fn choice(&mut self, layout: &Layout, on: On, cx: &mut Context<Self>) -> AnyElement {
        let Stands::Choice {
            things,
            pick,
            drawn,
            table,
            each,
            measures,
        } = &layout.stands
        else {
            return div().into_any_element();
        };
        let explains = drawn.filter(|_| !on.apart);
        let explains = explains.and_then(|id| on.doc.blocks.iter().find(|b| b.id == id));
        let (sight, s) = (on.sight, on.sight.scale);
        let taken = (*pick, layout.chosen);
        let held = match each {
            Some(all) => self.each(things, taken, (*table, all), on, cx),
            None => self.held(things, taken, (*table, measures), on, cx),
        };
        let explains = explains.and_then(|b| {
            let width = on.width.min(super::super::written::MEASURE);
            self.said(on.doc, b, width, (sight, on.trace), true, cx)
        });
        div()
            .flex()
            .flex_col()
            .gap(s.at(APART))
            .child(self.coming("held", held, sight))
            .children(explains)
            .into_any_element()
    }

    /// The mark each goes by, that of a site of its own. The shop or the test
    /// it was read at is not what it is. Where one has none, a letter in its
    /// place says nothing, so none is shown.
    pub(super) fn marks_of(&self, things: &[Thing], on: On) -> Vec<Arc<RenderImage>> {
        let plain = |s: &str| -> String {
            let letters = s.chars().filter(|c| c.is_alphanumeric());
            letters.flat_map(char::to_lowercase).collect()
        };
        let host = |s: &Source| {
            let url = s.url.as_deref().and_then(|u| url::Url::parse(u).ok());
            url.and_then(|u| u.host_str().map(str::to_lowercase))
        };
        let own = |thing: &Thing| {
            let name = plain(thing.name.split_whitespace().next().unwrap_or_default());
            let named = |s: &&Source| {
                host(s).is_some_and(|host| match name.len() {
                    0..=2 => host.split('.').any(|part| part == name),
                    _ => plain(&host).contains(&name),
                })
            };
            let mut all = on.doc.sources.iter().filter(|s| s.icon.is_some());
            all.find(named)
        };
        let marks = things.iter().map(own);
        let marks = marks.map(|s| s.and_then(|s| self.tuned(&s.icon, &on.sight.look)));
        marks.collect::<Option<_>>().unwrap_or_default()
    }

    /// All of them in the order they were named: beside each other with what
    /// decides down the side, or below each other where that is too narrow.
    fn held(
        &mut self,
        things: &[Thing],
        (pick, chosen): (Option<usize>, bool),
        (table, measures): (u16, &[Drawn]),
        on: On,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (s, look) = (on.sight.scale, on.sight.look);
        let labels = things.first().map_or(&[][..], |t| &t.places);
        let columns = Columns::of(on.width, on.both(), things.len());
        let abreast = columns.wide >= LEAST;
        let room = match abreast {
            true => Room {
                names: columns.names,
                before: columns.before,
                from: columns.at[0],
                each: columns.wide,
                between: columns.between,
            },
            false => Below::room(on.width, labels.len()),
        };
        let said: Vec<Vec<String>> = (0..labels.len())
            .map(|at| things.iter().map(|t| told(t, at)).collect())
            .collect();
        // Which of them lies furthest apart is known once all of them are.
        let open = on.open();
        let by = |(label, _): &(String, Place)| {
            let by = measures.iter().find(|m| m.what == *label);
            by.map(|m| m.by.clone())
        };
        // So much of ten, or of five, says itself that more is better.
        let marked = |said: &Vec<String>| {
            let mut there = said.iter().filter(|s| !s.is_empty()).peekable();
            there.peek().is_some()
                && there.all(|s| measured(s).is_some_and(|(_, unit)| unit.starts_with('/')))
        };
        let by: Vec<Option<By>> = labels
            .iter()
            .map(by)
            .zip(&said)
            .map(|(by, said)| by.or_else(|| marked(said).then_some(By::More)))
            .collect();
        let drawn = measured_row(&said, &by, open);
        let grown = if open { 0. } else { self.came(("bars", table)) };
        let still = self.settled;
        let names: Vec<&str> = labels.iter().map(|(label, _)| label.as_str()).collect();
        let mut rows = Vec::with_capacity(labels.len());
        for line in self.tables.now(table, &names, still) {
            let Some((at, said)) = line.at.and_then(|at| Some((at, said.get(at)?))) else {
                rows.push(HeldRow {
                    name: line.name.into(),
                    cells: vec![],
                    waits: false,
                    share: line.share,
                });
                continue;
            };
            let short = |s: &String| s.chars().count() <= FIGURE && !s.trim().contains(' ');
            let figures = said.iter().any(|s| is_figure(s))
                && said
                    .iter()
                    .all(|s| s.is_empty() || is_figure(s) || short(s));
            let (mut parts, mut left) = (vec![], vec![]);
            match by[at].as_ref().filter(|_| drawn == Some(at) && !open) {
                Some(By::More) => parts = shares(said),
                Some(By::Within(most)) => {
                    let of = said.iter().map(|said| room_left(said, most).unzip());
                    (parts, left) = of.unzip();
                }
                None => {}
            }
            let step = Held::step(figures, &room);
            let cells = things.iter().enumerate().map(|(i, thing)| {
                let value = self.value(thing, (table, at, i), (step, look.ink.primary), on, cx);
                let left: Option<String> = left.get_mut(i).and_then(Option::take);
                let left = left.filter(|_| room.each >= WITH_ROOM).map(|left| {
                    let left = look::words(left, text::small(), 1, look.ink.tertiary, s);
                    left.flex_none().opacity(grown)
                });
                Measure {
                    said: match left {
                        Some(left) => div()
                            .flex()
                            .items_end()
                            .justify_between()
                            .gap(s.of(space::s8()))
                            .child(value)
                            .child(left)
                            .into_any_element(),
                        None => value,
                    },
                    part: parts.get(i).copied().flatten(),
                }
            });
            rows.push(HeldRow {
                name: line.name.into(),
                cells: cells.collect(),
                waits: drawn == Some(at) && open,
                share: line.share,
            });
        }
        let mut heads = Vec::with_capacity(things.len());
        let mut marks = self.marks_of(things, on).into_iter();
        let mut photos = match abreast {
            true => self.photos_of(things, (table, &room, f32::MAX), on, cx),
            false => vec![],
        }
        .into_iter();
        for (i, thing) in things.iter().enumerate() {
            let head = Held::head(
                named(&thing.name),
                marks.next().map(Some),
                chosen_by(pick == Some(i), chosen, open),
                &room,
                &look,
                s,
            );
            let head = div()
                .flex()
                .flex_col()
                .gap(s.of(space::s12()))
                .children(photos.next())
                .child(head);
            heads.push(self.thing(i, &Self::one(thing), head.into_any_element(), on, cx));
        }
        let pick = self.pick_now(pick, table);
        let taken = self.taken(table, on);
        let settles = Some(self.tables.settling(table, on.width, still));
        if !abreast {
            return Below {
                heads,
                rows,
                pick,
                taken,
                grown,
                settles,
                room,
                wide: on.width,
                scale: s,
            }
            .into_any_element();
        }
        Held {
            heads,
            rows,
            pick,
            taken,
            grown,
            settles,
            room,
            scale: s,
        }
        .into_any_element()
    }

    /// Which of them is taken, or how far it is on its way to another.
    pub(super) fn pick_now(&self, pick: Option<usize>, table: u16) -> Option<f32> {
        pick.map(|i| match self.pick_from(table) {
            Some((from, part)) => from as f32 + (i as f32 - from as f32) * part,
            None => i as f32,
        })
    }

    /// How far the one it takes is lifted out of the others. That is the last
    /// thing to come: before the values are settled it may be another.
    pub(super) fn taken(&mut self, table: u16, on: On) -> f32 {
        match on.open() {
            true => 0.,
            false => self.came(("taken", table)),
        }
    }

    /// The site most of what is said of a thing is from.
    fn speaks_for<'a>(thing: &Thing, on: On<'a>) -> Option<&'a SharedString> {
        let site = |n: Cite| on.doc.source(n).map(|s| &s.site);
        if let Some(own) = thing.page.and_then(site) {
            return Some(own);
        }
        let said = thing.places.iter().filter_map(|(_, place)| match place {
            Place::Known(known) => known.page().and_then(site),
            _ => None,
        });
        let said: Vec<_> = said.collect();
        let often = |site: &&SharedString| said.iter().filter(|s| *s == site).count();
        said.iter().copied().max_by_key(often)
    }

    /// What is said of a thing in one of the rows. Where it is from is seen
    /// as soon as one asks for it.
    pub(super) fn value(
        &mut self,
        thing: &Thing,
        (table, at, i): (u16, usize, usize),
        (step, ink): (Step, gpui::Hsla),
        on: On,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let s = on.sight.scale;
        let Some((label, place)) = thing.places.get(at) else {
            return div().into_any_element();
        };
        let (words, tip) = match place {
            Place::Known(known) => (known.words(), whence(known)),
            Place::Said(words) => {
                let read = !on.doc.sources.is_empty();
                (
                    words.as_slice(),
                    read.then_some("No page it read says this"),
                )
            }
            Place::Empty => (&[][..], None),
            Place::Open | Place::Unsaid => {
                let ink = on.sight.look.ink.tertiary;
                let open = match place {
                    Place::Open => "Not measured",
                    _ => "Not stated",
                };
                let says = look::words(open, text::body(), 1, ink, s);
                let line = div().h(s.of(step.line)).flex().items_center();
                return line.child(says).into_any_element();
            }
        };
        // What its own page says of it needs no mark in its column.
        let own = Self::speaks_for(thing, on);
        let runs = self.runs(on.doc, words, on.sight).into_iter();
        let runs: Vec<Run> = runs
            .map(|run| match run {
                Run::Mark(mark) if Some(&mark.site) == own => Run::Mark(mark.shy()),
                run => run,
            })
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
        let drawn = match tip {
            Some(tip) => div()
                .id(SharedString::from(format!("from-{id}")))
                .tooltip(move |_, cx| Tooltip::new(tip).view(cx))
                .child(drawn)
                .into_any_element(),
            None => drawn,
        };
        let place = ("value", table, label, &thing.name);
        let part = self.renewed.filled(place, spoken(words));
        let drawn = match part < 1. {
            true => div().opacity(part).child(drawn).into_any_element(),
            false => drawn,
        };
        if !(on.free && self.theirs(on.doc, cx)) {
            return drawn;
        }
        let place = Where {
            block: table,
            at: Spot::Cell {
                of: thing.name.clone(),
                what: label.clone(),
            },
            words: spoken(words),
        };
        let id = gpui::ElementId::from(SharedString::from(format!("at-{id}")));
        self.writable(id, place, drawn, (step, ink), on.sight, cx)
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
            .aria_label(one.name.clone())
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
        let (kept, name) = (one.kept.clone(), one.name.clone());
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
            let name = one.name.to_string();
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

/// Whose choice one of them is. As long as values are missing none of them
/// is held out, and the names stand where they will then.
pub(super) fn chosen_by(picked: bool, theirs: bool, open: bool) -> Under {
    match (picked, theirs, open) {
        (true, true, _) => Under::Choice("Your pick".into()),
        (true, false, false) => Under::Choice("My choice".into()),
        (_, _, true) => Under::Room,
        (false, _, false) => Under::Nothing,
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
    fn thousands_and_marks_are_read_as_people_write_them() {
        let of = |words: &str| measured(words);
        assert_eq!(of("1 299,00 zł"), Some((1299., "zł".into())));
        assert_eq!(of("1\u{a0}247 zł"), Some((1247., "zł".into())));
        assert_eq!(of("2 100 events").map(|a| a.0), Some(2100.));
        assert_eq!(of("4 12 days"), None);
        assert_eq!(of("9.0/10"), Some((9., "/10".into())));
        assert_eq!(of("8.5 / 10"), Some((8.5, "/10".into())));
        let said = ["9.0/10".to_owned(), "8.0/10".to_owned()];
        assert_eq!(shares(&said), [Some(0.9), Some(0.8)]);
    }

    #[test]
    fn what_stands_behind_a_name_is_whole() {
        let of = |name: &str| {
            let (name, more) = named(name);
            (name.to_string(), more.to_string())
        };
        let want = |name: &str, more: &str| (name.to_owned(), more.to_owned());
        assert_eq!(of("Reader (2024), 16GB"), want("Reader", "2024, 16GB"));
        assert_eq!(of("Reader (2024)"), want("Reader", "2024"));
        assert_eq!(of("Reader, 16GB"), want("Reader", "16GB"));
        assert_eq!(of("Reader, 16GB (2024)"), want("Reader", "16GB (2024)"));
        assert_eq!(of("Valencia, Spain"), want("Valencia, Spain", ""));
        assert_eq!(of("Reader, at Amazon"), want("Reader", "at Amazon"));
    }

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
        assert_eq!(part(&["100K events", "1M events"]), [Some(0.1), Some(1.)]);
        // Of different things, of the same amount, and no amounts at all.
        assert_eq!(part(&["1.3 KB", "1 MB"]), [None, None]);
        assert_eq!(part(&["3 seats", "3 seats"]), [None, None]);
        assert_eq!(part(&["In the EU", "2024-2025"]), [None, None]);
        assert_eq!(part(&["2x", "4x and 8x"]), [None, None]);
        assert_eq!(
            part(&["Approx. 640 g", "approx. 320 g with both"]),
            [Some(1.), Some(0.5)]
        );
    }
    #[test]
    fn only_a_length_that_says_something_is_drawn() {
        let rows = [
            vec!["2,049 zł".to_owned(), "1,474 zł".to_owned()],
            vec!["7.98 cm".to_owned(), "7.2 cm".to_owned()],
            vec!["2 nights".to_owned(), "9 nights".to_owned()],
        ];
        let within = || Some(By::Within("9 cm".into()));
        let drawn = |by: [Option<By>; 3]| measured_row(&rows, &by, false);
        // Dearer is not better.
        assert_eq!(drawn([None, None, None]), None);
        assert_eq!(drawn([None, None, Some(By::More)]), Some(2));
        assert_eq!(drawn([None, within(), Some(By::More)]), Some(1));
        let left = |said: &str, most: &str| room_left(said, most).map(|l| l.1);
        assert_eq!(
            left("7.98 cm", "9 cm").as_deref(),
            Some("1.02 of 9 cm left")
        );
        assert_eq!(left("7,2 cm", "9 cm").as_deref(), Some("1,8 of 9 cm left"));
        assert_eq!(left("€640", "€900").as_deref(), Some("€260 of €900 left"));
        assert_eq!(left("9.5 cm", "9 cm").as_deref(), Some("0.5 cm over"));
        assert_eq!(left("7.2 kg", "9 cm"), None);
    }
}
