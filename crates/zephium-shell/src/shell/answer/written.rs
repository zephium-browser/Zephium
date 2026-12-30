//! The answer as a page: one column, and everything in it as wide as the
//! words, so that the eye never leaves its edge.

use gpui::prelude::FluentBuilder as _;
use zephium_host::cards::runs::{
    spoken, Chapter, Hand, Item, Section, Span, Spot, Stands, Style, Wait, Words,
};
use zephium_ui::parts::answer::{
    self as look, Act, Cited, Course, Hears, Lines, Mark, Onward, Prose, Quote, Run, Shelf, Shot,
    Snippet, Strip, Thing, Trace, Way,
};
use zephium_ui::parts::found::{self, Still, Whose};
use zephium_ui::parts::{Check, Checked};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{space, text, Near, Step};

use super::hands::Where;
use super::layer::{AnswerLayer, Sight};
use super::parts::{capital, empty};
use super::*;

/// How wide words run, and all that stands with them.
pub(super) const MEASURE: f32 = 616.;
/// This few letters are read at one glance, and are set for it.
const GLANCE: usize = 90;
/// In a column no wider than this a head is no headline.
const NARROW: f32 = 480.;

impl Block {
    /// Whether it is part of a written page.
    pub(in crate::shell) fn written(&self) -> bool {
        section(self).is_some()
    }
}

/// The block these words are the whole of.
pub(super) fn of_block(doc: &AnswerView, words: &[Span]) -> Option<u16> {
    let is = |b: &&Block| matches!(section(b), Some(Section::Text { words: w }) if w == words);
    doc.blocks.iter().find(is).map(|b| b.id)
}

pub(super) fn section(block: &Block) -> Option<&Section> {
    match &block.part {
        Part::Written(section) => Some(section),
        _ => None,
    }
}

/// Things that are each on a page of their own, not what decides between
/// them.
fn things(rows: &[zephium_host::cards::runs::Row]) -> bool {
    let own = rows.iter().filter(|r| r.source > 0).count();
    rows.len() > 1 && own * 2 > rows.len()
}

/// What a chart's amounts are, told once above it, and the unit that stands
/// at each of them: "Remaining capacity in %" is told, and "%" stands.
fn measure(unit: &str) -> (&str, &str) {
    if unit.chars().count() <= 12 {
        return ("", unit);
    }
    let last = unit.split_whitespace().last().unwrap_or_default();
    let last = last.trim_matches(['(', ')']);
    (unit, if last.chars().count() <= 6 { last } else { "" })
}

/// Pictures and films, which stand side by side.
fn shows(block: &Block) -> bool {
    matches!(
        section(block),
        Some(Section::Pictures { .. } | Section::Video { .. })
    )
}

/// How the words of a stretch are set.
#[derive(Clone, Copy)]
enum Voice {
    Glance,
    Opens,
    Goes,
    /// What is said after the things, as quiet as the words before them.
    After,
}

impl AnswerView {
    /// Whether it is written as a page, and not made of parts.
    pub(in crate::shell) fn written(&self) -> bool {
        self.blocks.iter().any(Block::written)
    }

    /// The page's own words that a mark of it carries.
    pub(in crate::shell) fn own_words(&self, n: Cite) -> Option<&str> {
        let told = self.stands.iter().flat_map(|layout| &layout.words);
        let sections = self.blocks.iter().filter_map(section);
        let written = sections.flat_map(|section| match section {
            Section::Text { words } => std::slice::from_ref(words),
            Section::List { items, .. } => items,
            _ => &[],
        });
        told.chain(written).flatten().find_map(|span| match span {
            Span::Says { page, words } if *page == n && !words.is_empty() => Some(words.as_str()),
            _ => None,
        })
    }

    /// What could be asked next, in the words of the answer.
    pub(super) fn next_asks(&self) -> Vec<SharedString> {
        let next = self.blocks.iter().filter_map(|b| match section(b)? {
            Section::Next { items } => Some(items),
            _ => None,
        });
        next.flatten().take(4).map(|s| s.clone().into()).collect()
    }

    /// The page's own title.
    pub(in crate::shell) fn title_of(&self) -> Option<SharedString> {
        self.blocks.iter().find_map(|b| match section(b)? {
            Section::Title { text } => Some(text.clone().into()),
            _ => None,
        })
    }

    /// What it says first.
    pub(in crate::shell) fn opening(&self) -> Option<SharedString> {
        self.blocks.iter().find_map(|b| match section(b)? {
            Section::Text { words } => Some(spoken(words).into()),
            _ => None,
        })
    }
}

/// Blocks that stand as one: where they begin, and how many they are.
pub(in crate::shell) type Stretch = (usize, usize);

/// What of a written page stands below one another.
fn stretches(doc: &AnswerView) -> Vec<Stretch> {
    let mut out: Vec<Stretch> = vec![];
    for (i, block) in doc.blocks.iter().enumerate() {
        if matches!(section(block), Some(Section::Next { .. })) {
            continue;
        }
        match out.last_mut() {
            Some((at, many)) if *at + *many == i && shows(block) && shows(&doc.blocks[*at]) => {
                *many += 1;
            }
            _ => out.push((i, 1)),
        }
    }
    out
}

/// What of an answer is told line by line where it is told in a conversation,
/// and whether something follows that stands as one thing.
pub(in crate::shell) fn told_parts(doc: &AnswerView) -> (Vec<Stretch>, bool) {
    if !doc.written() {
        return (vec![], true);
    }
    let all = stretches(doc);
    let Some(layout) = &doc.stands else {
        return (all, false);
    };
    match layout.stands {
        Stands::Page | Stands::Said if doc.road.is_none() => return (all, false),
        // Their head is a part of what they show.
        Stands::Work { .. } | Stands::Fact(_) => return (vec![], true),
        _ => {}
    }
    let of = |part: &Stretch| section(&doc.blocks[part.0]);
    let says = |s: &Section| matches!(s, Section::Title { .. } | Section::Text { .. });
    let lead: Vec<Stretch> = (all.into_iter())
        .take_while(|part| of(part).is_some_and(says))
        .collect();
    let words = |part: &&Stretch| matches!(of(part), Some(Section::Text { .. }));
    // What is said further below would be left out.
    match lead.iter().filter(words).count() == layout.words.len() {
        true => (lead, true),
        false => (vec![], true),
    }
}

/// How the block at `at` is said. A few words that are the whole answer are
/// read before anything.
fn voice(doc: &AnswerView, at: usize) -> Voice {
    let next = |b: &&Block| !matches!(section(b), Some(Section::Next { .. }));
    let titled = doc.title_of().is_some();
    let text = |b: &&Block| matches!(section(b), Some(Section::Text { .. }));
    let first = doc.blocks.iter().filter(next).position(|b| text(&b));
    let opens = first.is_some_and(|i| i <= usize::from(titled));
    let letters: usize = (doc.blocks.iter().filter(next))
        .map(|b| b.part.letters())
        .sum();
    match opens && doc.blocks.iter().position(|b| text(&b)) == Some(at) {
        true if !titled && letters <= GLANCE => Voice::Glance,
        true if titled || letters <= 320 => Voice::Opens,
        _ => Voice::Goes,
    }
}

/// The pages a section rests on.
pub(super) fn cites(section: &Section) -> Vec<Cite> {
    let of = |words: &Words| words.iter().filter_map(Span::page).collect::<Vec<_>>();
    let mut out: Vec<Cite> = match section {
        Section::Title { .. }
        | Section::Heading { .. }
        | Section::Video { .. }
        | Section::Code { .. }
        | Section::Note { .. }
        | Section::By { .. }
        | Section::Next { .. } => vec![],
        Section::Text { words } => of(words),
        Section::List { items, .. } => items.iter().flat_map(of).collect(),
        Section::Facts { items } => items.iter().flat_map(|i| of(&i.value)).collect(),
        Section::Grid { rows, heads, .. } => rows
            .iter()
            .flat_map(|r| std::iter::once(r.source).chain(r.cells.iter().flat_map(of)))
            .chain(heads.iter().copied())
            .collect(),
        Section::Items { items } => items.iter().flat_map(|i| of(&i.detail)).collect(),
        Section::Waits { items } => {
            let each = |i: &Wait| {
                let steps = i.steps.iter().flat_map(|s| of(&s.note));
                let own = of(&i.when).into_iter().chain(of(&i.why)).chain([i.from]);
                own.chain(steps).collect::<Vec<_>>()
            };
            items.iter().flat_map(each).collect()
        }
        Section::Days { days } => {
            let stops = days.iter().flat_map(|d| &d.stops);
            let stops = stops.flat_map(|s| of(&s.why).into_iter().chain([s.page]));
            let notes = days.iter().flat_map(|d| of(&d.note));
            stops.chain(notes).collect()
        }
        Section::Parts { parts } => {
            let own = |p: &Chapter| of(&p.words).into_iter().chain([p.picture]);
            parts.iter().flat_map(own).collect()
        }
        Section::Costs { costs } => costs.items.iter().map(|i| i.page).collect(),
        Section::Pictures { items } => items.iter().map(|f| f.source).collect(),
        Section::Chart { points, .. } => points.iter().map(|p| p.source).collect(),
        Section::Quote { source, .. } => vec![*source],
    };
    out.retain(|n| *n > 0);
    out
}

/// What a section has to open.
fn opening(section: &Section) -> Vec<Item> {
    match section {
        Section::Items { items } => items.clone(),
        Section::Waits { items } => {
            let there = |i: &&Wait| !i.url.is_empty();
            items.iter().filter(there).map(Wait::item).collect()
        }
        _ => vec![],
    }
}

/// How many letters a section has to read.
pub(super) fn letters(section: &Section) -> usize {
    match section {
        Section::Title { text } | Section::Heading { text } => text.chars().count(),
        Section::Text { words } => spoken(words).chars().count(),
        Section::By { parts } => parts.iter().map(|p| p.chars().count() + 2).sum(),
        Section::List { items, .. } => items.iter().map(|w| spoken(w).chars().count()).sum(),
        _ => 0,
    }
}

/// How high a section will be, near enough to find it a place.
pub(super) fn high(section: &Section) -> f32 {
    let lines = |letters: usize| (letters as f32 / 76.).ceil().max(1.) * 22.;
    match section {
        Section::Title { text } => (text.chars().count() as f32 / 46.).ceil().max(1.) * 28.,
        Section::Heading { .. } | Section::Next { .. } => 26.,
        Section::Text { .. } | Section::By { .. } => lines(letters(section)),
        Section::List { items, .. } => {
            let each = items.iter().map(|w| lines(spoken(w).chars().count()) + 8.);
            each.sum()
        }
        Section::Facts { items } => items.len() as f32 * 20.,
        Section::Grid { rows, .. } => 40. + rows.len() as f32 * 82.,
        Section::Items { items } => items.len() as f32 * 60.,
        Section::Waits { items } => items.len() as f32 * 60.,
        Section::Days { days } => days.iter().map(|d| 40. + d.stops.len() as f32 * 44.).sum(),
        Section::Parts { parts } => {
            let each = |p: &Chapter| 48. + lines(spoken(&p.words).chars().count());
            parts.iter().map(each).sum()
        }
        Section::Costs { .. } => 52.,
        Section::Pictures { .. } | Section::Video { .. } => 250.,
        Section::Chart { points, course, .. } => match course {
            true => 180.,
            false => points.len() as f32 * 34.,
        },
        Section::Quote { text, .. } => lines(text.chars().count()) + 20.,
        Section::Code { text, .. } => 50. + text.lines().count() as f32 * 18.,
        Section::Note { text, .. } => {
            let each = |line: &str| lines(line.chars().count()) + 12.;
            40. + text
                .lines()
                .filter(|l| !l.is_empty())
                .map(each)
                .sum::<f32>()
        }
    }
}

/// The page whose picture stands for it from far off.
pub(super) fn face(section: &Section) -> Option<Cite> {
    match section {
        Section::Grid { rows, .. } => {
            let picked = rows.iter().find(|r| r.picked);
            picked.or(rows.first()).map(|r| r.source).filter(|n| *n > 0)
        }
        Section::Pictures { items } => items.first().map(|f| f.source),
        _ => None,
    }
}

/// A section in plain words, for a note.
pub(super) fn kept(section: &Section) -> Option<String> {
    let lines: Vec<String> = match section {
        Section::Title { text } | Section::Heading { text } => vec![text.clone()],
        Section::Text { words } => vec![spoken(words)],
        Section::By { parts } => vec![super::stands::based_on(parts)],
        Section::List { style, items } => items
            .iter()
            .enumerate()
            .map(|(i, words)| match style {
                Style::Steps => format!("{}. {}", i + 1, spoken(words)),
                _ => format!("- {}", spoken(words)),
            })
            .collect(),
        Section::Facts { items } => items
            .iter()
            .map(|i| format!("{}: {}", i.label, spoken(&i.value)))
            .collect(),
        Section::Grid { columns, rows, .. } => rows
            .iter()
            .map(|row| {
                let mut cells = row.cells.iter();
                let name = cells.next().map(|c| spoken(c)).unwrap_or_default();
                let rest = columns.iter().skip(1).zip(cells);
                let rest = rest.map(|(head, cell)| format!("{head} {}", spoken(cell)));
                format!("{name}: {}", rest.collect::<Vec<_>>().join(", "))
            })
            .collect(),
        Section::Items { items } => items
            .iter()
            .map(|i| format!("{}: {}\n{}", i.name, spoken(&i.detail), i.url))
            .collect(),
        Section::Waits { items } => items
            .iter()
            .map(|i| {
                let from = [i.who.clone(), spoken(&i.when), i.name.clone()];
                let from: Vec<_> = from.into_iter().filter(|s| !s.is_empty()).collect();
                format!("{}: {}\n{}", from.join(", "), spoken(&i.why), i.url)
            })
            .collect(),
        Section::Days { days } => {
            let mut lines = Vec::new();
            for day in days {
                lines.push(format!("{} {}", day.name, spoken(&day.note)));
                lines.extend(day.stops.iter().map(|stop| {
                    let said = [stop.at.clone(), stop.name.clone(), spoken(&stop.why)];
                    let said: Vec<_> = said.into_iter().filter(|s| !s.is_empty()).collect();
                    said.join("  ")
                }));
            }
            lines
        }
        Section::Parts { parts } => parts
            .iter()
            .map(|part| {
                let head = format!("{}  {}", part.at, part.name);
                format!("{}\n{}", head.trim(), spoken(&part.words))
            })
            .collect(),
        Section::Costs { costs } => {
            let each = costs.items.iter();
            let each = each.map(|i| format!("{}: {}", i.name, costs.say(i.value)));
            each.chain([format!("Together: {}", costs.say(costs.sum()))])
                .collect()
        }
        Section::Video { url, title } => vec![format!("{title}\n{url}")],
        Section::Chart { unit, points, .. } => points
            .iter()
            .map(|p| format!("{}: {}", p.label, quantity(p.value as f64 / 1e6, unit)))
            .collect(),
        Section::Quote { text, .. } => vec![format!("“{text}”")],
        Section::Code { text, .. } => vec![text.clone()],
        Section::Note { title, text } => vec![title.clone(), text.clone()],
        Section::Pictures { .. } | Section::Next { .. } => return None,
    };
    (!lines.is_empty()).then(|| lines.join("\n"))
}

impl AnswerLayer {
    /// Opens an address the answer leads to: the page of it that is there,
    /// or a new one.
    pub(super) fn open_link(&mut self, url: &str, cx: &mut Context<Self>) {
        let Some((doc, _)) = &self.doc else { return };
        let known = (1..)
            .zip(&doc.sources)
            .find(|(_, s)| s.live && s.url.as_deref() == Some(url));
        match known {
            Some((n, _)) => self.open_source(n, cx),
            None => cx.emit(AnswerIntent::OpenLink(doc.card, url.to_owned())),
        }
    }

    pub(super) fn follows(&self, cx: &mut Context<Self>) -> Hears<SharedString> {
        let layer = cx.weak_entity();
        std::rc::Rc::new(move |url, _, cx| {
            let _ = layer.update(cx, |this, cx| this.open_link(&url, cx));
        })
    }

    pub(super) fn runs(&self, doc: &AnswerView, words: &[Span], sight: &Sight) -> Vec<Run> {
        words
            .iter()
            .enumerate()
            .filter_map(|(i, span)| {
                Some(match span {
                    Span::Plain(s) => Run::Plain(s.clone().into()),
                    Span::Strong(s) => Run::Strong(s.clone().into()),
                    Span::Soft(s) => Run::Soft(s.clone().into()),
                    Span::Code(s) => Run::Code(s.clone().into()),
                    Span::Link { words, url } => {
                        Run::Link(words.clone().into(), url.clone().into())
                    }
                    Span::Cite(n) | Span::Says { page: n, .. } => {
                        // One page that carries several sentences in a row
                        // is named after the last of them.
                        let next = words[i + 1..].iter().find_map(Span::page);
                        if next == Some(*n) {
                            return None;
                        }
                        let source = doc.source(*n)?;
                        Run::Mark(Cited {
                            source: *n,
                            site: source.site.clone(),
                            title: source.title.clone(),
                            page: doc.apart(*n),
                            icon: self.tuned(&source.icon, &sight.look),
                            says: match span {
                                Span::Says { words, .. } if !words.is_empty() => {
                                    Some(words.clone().into())
                                }
                                _ => None,
                            },
                            shy: false,
                        })
                    }
                })
            })
            .collect()
    }

    /// The page, `room` wide. `alone` leaves out what was asked, where that
    /// already stands over it.
    pub(super) fn paper_of(
        &mut self,
        doc: &AnswerView,
        room: f32,
        (sight, trace): (&Sight, &Trace),
        (live, asked): (bool, bool),
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let s = sight.scale;
        self.free = false;
        let mut page = div().flex().flex_col().w(s.at(room));
        if asked {
            let asked = zephium_host::cards::runs::regional(&super::after::first_line(&doc.asked));
            let asked = look::words(asked, text::small(), 2, sight.look.ink.tertiary, s);
            page = page.child(asked.pb(s.of(space::s6())));
        }
        let mut before = None;
        for part in stretches(doc) {
            let at = (part, before, None);
            if let Some(drawn) = self.stretch(doc, at, room, (sight, trace), live, cx) {
                page = page.child(drawn);
                before = Some(part.0);
            }
        }
        page.into_any_element()
    }

    /// One stretch of the page with the room before it, given the block that
    /// stands before. `last` is what there is so far of its only block.
    pub(super) fn stretch(
        &mut self,
        doc: &AnswerView,
        ((at, many), before, last): (Stretch, Option<usize>, Option<&Block>),
        room: f32,
        (sight, trace): (&Sight, &Trace),
        live: bool,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let blocks = doc.blocks.get(at..at + many)?;
        let drawn = if many > 1 {
            let id = blocks[0].id;
            self.strip(doc, id, blocks.iter(), (room, None), sight, cx)?
        } else {
            let block = last.unwrap_or(&blocks[0]);
            // In a narrow column nothing is said louder than the rest.
            let voice = match voice(doc, at) {
                Voice::Glance | Voice::Opens if room < NARROW => Voice::Goes,
                voice => voice,
            };
            self.piece(doc, block, room, voice, (sight, trace), live, cx)?
        };
        let before = before.and_then(|n| doc.blocks.get(n));
        let gap = before.map_or(gpui::px(0.), |b| between(b, &blocks[0]));
        let drawn = div().pt(sight.scale.of(gap)).child(drawn);
        Some(drawn.into_any_element())
    }

    /// What is known of one thing, each with the page it is from. Short ones
    /// stand in two columns where there is room.
    pub(super) fn facts(
        &mut self,
        doc: &AnswerView,
        items: &[(&String, &[Span])],
        width: f32,
        (sight, trace): (&Sight, &Trace),
        cx: &mut Context<Self>,
    ) -> Div {
        const TWO: f32 = 600.;
        const SHORT: usize = 40;
        let facts: Vec<found::Fact> = items
            .iter()
            .map(|(label, value)| found::Fact {
                name: (*label).clone().into(),
                value: capital(&spoken(value)).into(),
                page: value
                    .iter()
                    .find_map(|span| self.source_of(doc, span, sight)),
            })
            .collect();
        let short = |f: &found::Fact| f.value.chars().count() <= SHORT;
        let half = match width >= TWO && facts.len() > 3 && facts.iter().all(short) {
            true => facts.len().div_ceil(2),
            false => facts.len().max(1),
        };
        let pages: HashMap<SharedString, Cite> = (1..)
            .zip(&doc.sources)
            .filter_map(|(n, s)| Some((s.url.clone()?, n)))
            .collect();
        let (follow, turn) = (self.follows(cx), trace.open.clone());
        let open: Hears<SharedString> =
            std::rc::Rc::new(move |url, window, cx| match pages.get(&url) {
                Some(n) => turn(*n, window, cx),
                None => follow(url, window, cx),
            });
        let columns = facts.chunks(half).map(|facts| {
            div().flex_1().min_w_0().child(found::Facts {
                facts: facts.to_vec(),
                rows: true,
                lines: 6,
                open: Some(open.clone()),
                trace: Some(trace.clone()),
                scale: sight.scale,
            })
        });
        div()
            .flex()
            .gap(sight.scale.of(space::s32()))
            .children(columns)
    }

    /// The page a value is from, or the one it leads to.
    fn source_of(&self, doc: &AnswerView, span: &Span, sight: &Sight) -> Option<found::Source> {
        let says = match span {
            Span::Says { words, .. } => words.clone().into(),
            Span::Link { url, .. } => {
                return Some(found::Source {
                    whose: Whose {
                        name: crate::media::site_name(url).unwrap_or_default().into(),
                        icon: None,
                    },
                    url: url.clone().into(),
                    says: SharedString::default(),
                })
            }
            _ => SharedString::default(),
        };
        let source = doc.source(span.page()?)?;
        Some(found::Source {
            whose: Whose {
                name: source.site.clone(),
                icon: self.tuned(&source.icon, &sight.look),
            },
            url: source.url.clone()?,
            says,
        })
    }

    /// One part of the page where it stands by itself.
    pub(super) fn said(
        &mut self,
        doc: &AnswerView,
        block: &Block,
        width: f32,
        from: (&Sight, &Trace),
        live: bool,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        self.piece(doc, block, width, Voice::Goes, from, live, cx)
    }

    /// The same after the things it is about.
    pub(super) fn said_after(
        &mut self,
        doc: &AnswerView,
        block: &Block,
        width: f32,
        from: (&Sight, &Trace),
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        self.piece(doc, block, width, Voice::After, from, true, cx)
    }

    /// One part of the page.
    #[allow(clippy::too_many_arguments)]
    fn piece(
        &mut self,
        doc: &AnswerView,
        block: &Block,
        width: f32,
        voice: Voice,
        (sight, trace): (&Sight, &Trace),
        live: bool,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (s, look, id) = (sight.scale, sight.look, block.id);
        let came = self
            .arrived
            .get(&id)
            .map_or(1., |at| super::layer::eased(*at));
        let Some(section) = section(block) else {
            return self.tool(doc, block, width, sight, live, cx);
        };
        let drawn = match section {
            Section::Title { text: words } => {
                let step = match width < NARROW {
                    true => text::title(),
                    false => text::heading(),
                };
                look::words(words.clone(), step, 4, look.ink.primary, s).into_any_element()
            }
            Section::Heading { text: words } => {
                let (step, ink) = (heading(), look.ink.primary);
                let drawn = look::words(words.clone(), step, 3, ink, s);
                let place = Where {
                    block: id,
                    at: Spot::All,
                    words: words.clone(),
                };
                self.open_to(doc, place, drawn, (step, ink), sight, cx)
            }
            Section::By { parts } => {
                let words = super::stands::based_on(parts);
                look::words(words, text::small(), 3, look.ink.secondary, s).into_any_element()
            }
            Section::Text { words } => {
                let step = match voice {
                    Voice::Glance => Step {
                        weight: text::label().weight,
                        ..text::heading()
                    },
                    Voice::Opens => text::lead(),
                    Voice::Goes | Voice::After => text::reading(),
                };
                let ink = match voice {
                    Voice::After => look.ink.secondary,
                    _ => look.ink.primary,
                };
                let drawn = Prose {
                    id: format!("text-{id}").into(),
                    runs: self.runs(doc, words, sight),
                    step,
                    ink,
                    lines: None,
                    trace: trace.clone(),
                    open: self.follows(cx),
                    scale: s,
                };
                let place = Where {
                    block: id,
                    at: Spot::All,
                    words: spoken(words),
                };
                self.open_to(doc, place, drawn, (step, ink), sight, cx)
            }
            Section::List {
                style: Style::Tasks,
                items,
            } => self.tasks(doc, id, items, (sight, trace), live, cx),
            Section::List { style, items } => Lines {
                items: self.lines_of(doc, id, items, (sight, trace), cx),
                mark: match style {
                    Style::Steps => Mark::Step,
                    _ => Mark::Point,
                },
                boxes: Vec::new(),
                scale: s,
            }
            .into_any_element(),
            Section::Facts { items } => {
                let items: Vec<_> = items
                    .iter()
                    .map(|i| (&i.label, i.value.as_slice()))
                    .collect();
                self.facts(doc, &items, width, (sight, trace), cx)
                    .into_any_element()
            }
            Section::Grid {
                columns,
                rows,
                pick,
                ..
            } => self.grid(doc, id, (columns, rows, *pick), width, (sight, trace), cx),
            Section::Items { .. } | Section::Waits { .. } => look::Opens {
                id,
                items: opening(section)
                    .iter()
                    .map(|item| {
                        let site = crate::media::site_name(&item.url).unwrap_or_default();
                        let icon = doc
                            .sources
                            .iter()
                            .find(|s| s.site.as_ref() == site && s.icon.is_some())
                            .and_then(|s| self.tuned(&s.icon, &look));
                        // Its own site needs no second mark.
                        let mut detail = self.runs(doc, &item.detail, sight);
                        detail.retain(|r| !matches!(r, Run::Mark(c) if c.site == site));
                        if let Some(Run::Plain(first)) = detail.first_mut() {
                            *first = capital(first).into();
                        }
                        Way {
                            name: item.name.clone().into(),
                            detail,
                            site: site.into(),
                            icon,
                            url: item.url.clone().into(),
                        }
                    })
                    .collect(),
                trace: trace.clone(),
                open: self.follows(cx),
                scale: s,
            }
            .into_any_element(),
            Section::Days { days } => self.days_in((days, None), doc, width, (sight, trace), cx),
            Section::Parts { parts } => self.parts_in(parts, doc, width, (sight, trace), cx),
            Section::Costs { costs } => {
                self.days_in((&[], Some(costs)), doc, width, (sight, trace), cx)
            }
            Section::Pictures { .. } | Section::Video { .. } => {
                self.strip(doc, id, std::iter::once(block), (width, None), sight, cx)?
            }
            Section::Chart {
                unit,
                points,
                course: true,
            } => {
                let (told, unit) = measure(unit);
                Course {
                    id,
                    points: points
                        .iter()
                        .map(|p| {
                            let v = p.value as f64 / 1e6;
                            (p.label.clone().into(), quantity(v, unit).into(), v as f32)
                        })
                        .collect(),
                    unit: told.to_owned().into(),
                    scale: s,
                }
                .into_any_element()
            }
            Section::Chart { unit, points, .. } => {
                let (told, unit) = measure(unit);
                let longs: Vec<f32> = points.iter().map(|p| p.value as f32 / 1e6).collect();
                look::Bars {
                    id,
                    bars: points
                        .iter()
                        .zip(self.bars_now(id, &longs))
                        .enumerate()
                        .map(|(i, (p, long))| look::Bar {
                            name: p.label.clone().into(),
                            value: quantity(p.value as f64 / 1e6, unit).into(),
                            long,
                            source: Some(p.source).filter(|n| *n > 0),
                            picked: p.picked,
                            new: self.fresh(id, i),
                        })
                        .collect(),
                    unit: told.to_owned().into(),
                    dense: false,
                    trace: trace.clone(),
                    scale: s,
                }
                .into_any_element()
            }
            Section::Quote { text: said, source } => {
                let who = self.runs(doc, &[Span::Cite(*source)], sight);
                let site = doc.source(*source).map(|s| s.site.clone());
                div()
                    .flex()
                    .flex_col()
                    .gap(s.of(space::s4()))
                    .child(Quote {
                        words: said.clone().into(),
                        trace: trace.clone(),
                        scale: s,
                    })
                    .children(site.filter(|_| !who.is_empty()).map(|_| {
                        div()
                            .pl(s.of(space::s16() + space::s2()))
                            .child(self.origins(doc, &[*source], (sight, trace)))
                    }))
                    .into_any_element()
            }
            Section::Code {
                language,
                text: code,
            } => Snippet {
                id,
                language: language.clone().into(),
                words: code.clone().into(),
                wraps: false,
                scale: s,
            }
            .into_any_element(),
            Section::Note { title, text } => {
                self.note_in((title, text), doc, width, (sight, trace), cx)
            }
            Section::Next { .. } => return None,
        };
        Some(div().opacity(came).child(drawn).into_any_element())
    }

    /// The words of each line, which can be written over where they stand.
    fn lines_of(
        &self,
        doc: &AnswerView,
        id: u16,
        items: &[Words],
        (sight, trace): (&Sight, &Trace),
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let (step, ink) = (text::reading(), sight.look.ink.primary);
        let mut lines = Vec::with_capacity(items.len());
        for (i, words) in items.iter().enumerate() {
            let drawn = Prose {
                id: format!("line-{id}-{i}").into(),
                runs: self.runs(doc, words, sight),
                step,
                ink,
                lines: None,
                trace: trace.clone(),
                open: self.follows(cx),
                scale: sight.scale,
            };
            let said = spoken(words);
            let place = Where {
                block: id,
                at: Spot::One(said.clone()),
                words: said,
            };
            lines.push(self.open_to(doc, place, drawn, (step, ink), sight, cx));
        }
        lines
    }

    /// A clock, a sum or a control that stands in the page.
    fn tool(
        &mut self,
        doc: &AnswerView,
        block: &Block,
        width: f32,
        sight: &Sight,
        live: bool,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if let Part::Control {
            label,
            input,
            value,
        } = &block.part
            && !live
        {
            let (name, currency) = super::parts::named(label);
            let line = format!("{} · {}", name, input.reads(*value, currency));
            let ink = sight.look.ink.secondary;
            return Some(look::words(line, text::body(), 2, ink, sight.scale).into_any_element());
        }
        // The words over it already name the day.
        if let Part::Day { .. } = &block.part {
            let drawn = self.part(doc, block, width, sight, cx)?;
            let (ink, s) = (sight.look.ink.tertiary, sight.scale);
            let date = look::words(drawn.name, text::small(), 1, ink, s);
            let day = div().flex().flex_col().gap(s.of(space::s2()));
            return Some(day.child(date).child(drawn.body).into_any_element());
        }
        self.standing(doc, block, width, sight, cx)
    }

    pub(super) fn tasks(
        &mut self,
        doc: &AnswerView,
        id: u16,
        items: &[Words],
        (sight, trace): (&Sight, &Trace),
        live: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let s = sight.scale;
        let made = self.made.contains(&id);
        let ready = live && doc.next.is_none();
        let ticked = doc.stands.as_ref().map_or(&[][..], |l| &l.ticked);
        let mut open = 0;
        let mut boxes = Vec::with_capacity(items.len());
        for (i, line) in items.iter().map(|words| spoken(words)).enumerate() {
            let done = ticked.contains(&line);
            open += usize::from(!done);
            let checked = if done { Checked::Yes } else { Checked::No };
            let mut tick = Check::new(("tick", (id as usize) << 8 | i), line.clone(), checked)
                .bare()
                .near(Near(s.0));
            if ready {
                let layer = cx.weak_entity();
                tick = tick.on_change(move |_, _, cx| {
                    let hand = Hand::Tick(line.clone());
                    let _ = layer.update(cx, |this, cx| this.change(hand, cx));
                });
            }
            boxes.push((tick.into_any_element(), done));
        }
        let list = Lines {
            items: self.lines_of(doc, id, items, (sight, trace), cx),
            mark: if made { Mark::Made } else { Mark::ToDo },
            boxes: if made { Vec::new() } else { boxes },
            scale: s,
        };
        let act = if made {
            Act::done("In Tasks")
        } else {
            let (layer, card) = (cx.weak_entity(), doc.card);
            Act::new(
                match open {
                    1 => "Keep it as a task".to_owned(),
                    n => format!("Keep {n} as tasks"),
                },
                std::rc::Rc::new(move |_, cx| {
                    let _ = layer.update(cx, |this, cx| {
                        this.made.insert(id);
                        cx.emit(AnswerIntent::Tasks(card, id));
                        cx.notify();
                    });
                }),
            )
            .sign(Sign::Task)
        };
        let keeps = ready && (made || open > 0);
        div()
            .flex()
            .flex_col()
            .gap(s.of(space::s12()))
            .child(list)
            .when(keeps, |el| {
                el.child(
                    div()
                        .flex()
                        .child(act.draw(("plan-tasks", id as usize), &sight.look, s)),
                )
            })
            .into_any_element()
    }

    fn grid(
        &mut self,
        doc: &AnswerView,
        id: u16,
        (columns, rows, pick): (&[String], &[zephium_host::cards::runs::Row], Option<u8>),
        width: f32,
        (sight, trace): (&Sight, &Trace),
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if things(rows) {
            // Where one page speaks for all of them, it is named once.
            let first = rows[0].source;
            let one = rows.iter().all(|r| r.source == first).then_some(first);
            let things = rows
                .iter()
                .map(|row| {
                    let source = doc.source(row.source).cloned();
                    let mut cells = row.cells.iter();
                    Thing {
                        name: cells
                            .next()
                            .map(|w| self.runs(doc, w, sight))
                            .unwrap_or_default(),
                        cells: cells
                            .map(|w| match empty(&spoken(w)) {
                                true => vec![Run::Plain("Not stated".into())],
                                false => self.runs(doc, w, sight),
                            })
                            .collect(),
                        picture: match one {
                            Some(_) => Still::None,
                            None => self.page_look(source.as_ref(), cx),
                        },
                        icon: source
                            .as_ref()
                            .and_then(|s| self.tuned(&s.icon, &sight.look)),
                        site: match one {
                            Some(_) => SharedString::default(),
                            None => source.map(|s| s.site).unwrap_or_default(),
                        },
                        source: Some(row.source).filter(|n| *n > 0),
                        picked: row.picked,
                    }
                })
                .collect();
            let shelf = Shelf {
                id,
                heads: columns.iter().map(|c| c.clone().into()).collect(),
                things,
                pick: "Best fit".into(),
                width,
                trace: trace.clone(),
                open: self.follows(cx),
                scale: sight.scale,
            };
            let from = one.map(|n| self.origins(doc, &[n], (sight, trace)));
            return div()
                .flex()
                .flex_col()
                .gap(sight.scale.of(space::s8()))
                .child(shelf)
                .children(from)
                .into_any_element();
        }
        let grid = look::Grid {
            id,
            heads: columns.iter().map(|c| c.clone().into()).collect(),
            pictures: Vec::new(),
            rows: rows
                .iter()
                .map(|row| {
                    let mut cells = row.cells.iter();
                    let name = cells.next().map(|c| spoken(c)).unwrap_or_default();
                    let cells = cells.map(|words| {
                        let said = spoken(words);
                        let said = match empty(&said) {
                            true => String::new(),
                            false => capital(&said),
                        };
                        look::GridCell {
                            figure: None,
                            words: said.into(),
                            source: words.iter().find_map(Span::page),
                            new: 0.,
                        }
                    });
                    (name.into(), cells.collect())
                })
                .collect(),
            sums: rows.iter().map(|r| r.picked).collect(),
            pick: pick.map(usize::from),
            from: None,
            trace: trace.clone(),
            scale: sight.scale,
        };
        match look::Tight::fits(columns.len(), width) {
            true => look::Tight(grid).into_any_element(),
            false => look::Living::grid(grid).into_any_element(),
        }
    }

    /// Pictures and films that follow each other stand side by side.
    pub(super) fn strip<'a>(
        &mut self,
        doc: &AnswerView,
        id: u16,
        blocks: impl Iterator<Item = &'a Block>,
        (width, across): (f32, Option<usize>),
        sight: &Sight,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let mut shots = Vec::new();
        for block in blocks {
            match section(block) {
                Some(Section::Pictures { items }) => {
                    for item in items {
                        let source = doc.source(item.source).cloned();
                        let still = self.page_look(source.as_ref(), cx);
                        // One that never came leaves no empty frame behind.
                        if still.is_none() {
                            continue;
                        }
                        let (layer, n) = (cx.weak_entity(), item.source);
                        shots.push(Shot {
                            still,
                            says: item.text.clone().into(),
                            icon: source
                                .as_ref()
                                .and_then(|s| self.tuned(&s.icon, &sight.look)),
                            site: source.map(|s| s.site).unwrap_or_default(),
                            film: false,
                            press: std::rc::Rc::new(move |_, cx| {
                                let _ = layer.update(cx, |this, cx| this.open_source(n, cx));
                            }),
                        });
                    }
                }
                Some(Section::Video { url, title }) => {
                    let still = self.look_of(url, cx);
                    let site: SharedString =
                        crate::media::site_name(url).unwrap_or_default().into();
                    let icon = doc.sources.iter().find(|s| s.site == site);
                    let icon = icon.and_then(|s| self.tuned(&s.icon, &sight.look));
                    let (open, url) = (self.follows(cx), SharedString::from(url.clone()));
                    shots.push(Shot {
                        still,
                        says: title.clone().into(),
                        icon,
                        site,
                        film: true,
                        press: std::rc::Rc::new(move |window, cx| open(url.clone(), window, cx)),
                    });
                }
                _ => {}
            }
        }
        (!shots.is_empty()).then(|| {
            Strip {
                id,
                shots,
                across,
                width,
                scale: sight.scale,
            }
            .into_any_element()
        })
    }

    /// What could be asked next, each one press away.
    pub(super) fn next_of(
        &self,
        doc: &AnswerView,
        sight: &Sight,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let asks = doc.next_asks();
        let card = doc.card;
        let items = asks.into_iter().map(|words| {
            let (layer, ask) = (cx.weak_entity(), words.to_string());
            let press: zephium_ui::parts::Handler = std::rc::Rc::new(move |_, cx| {
                let _ = layer.update(cx, |_, cx| {
                    cx.emit(AnswerIntent::further(card, ask.clone()));
                });
            });
            (words, press)
        });
        let items: Vec<_> = items.collect();
        (!items.is_empty()).then(|| {
            Onward {
                id: 0,
                items,
                scale: sight.scale,
            }
            .into_any_element()
        })
    }
}

/// The name of a stretch of the page.
pub(super) fn heading() -> Step {
    Step {
        weight: text::title().weight,
        ..text::lead()
    }
}

/// The room between two parts: a heading belongs to what follows it.
pub(super) fn between(before: &Block, block: &Block) -> gpui::Pixels {
    match (section(before), section(block)) {
        (Some(Section::Title { .. } | Section::Heading { .. }), _) => space::s8(),
        (_, Some(Section::Heading { .. })) => space::s32(),
        // A table is named by its own head.
        (_, Some(Section::Grid { .. })) => space::s24(),
        (Some(Section::Grid { .. }), _) => space::s24(),
        (Some(Section::Text { .. }), Some(Section::Text { .. })) => space::s12(),
        (Some(Section::Text { .. }), Some(Section::List { .. })) => space::s12(),
        _ => space::s16(),
    }
}
