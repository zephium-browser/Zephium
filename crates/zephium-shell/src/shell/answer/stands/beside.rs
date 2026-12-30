//! What an answer says beyond its first part: each thing in a place of its
//! own at the right of that, in the form it wants. They fill columns from the
//! top down, and none changes its place while more of them come.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    point, px, size, App, AvailableSpace, Bounds, Element, ElementId, GlobalElementId, Hsla,
    InspectorElementId, LayoutId, Pixels, Size, Style as Laid,
};
use zephium_host::cards::runs::{Span, Style};
use zephium_ui::parts::answer::Scale;
use zephium_ui::parts::found::{paint_cable, width, Cable};

use super::super::road::RoadView;
use super::super::written::{between, heading, section};
use super::glide::Spots;
use super::*;

/// How wide a thing stands there, and one with more beside each other.
pub(super) const PLACE: f32 = 344.;
const LARGE: f32 = 560.;
/// The steps to something, each with who does it.
pub(super) const STEPS: f32 = 400.;
/// From the first part to them and from one column to the next, and between
/// two of them.
pub(super) const BETWEEN: f32 = 52.;
const UNDER: f32 = 40.;
/// So far down a column goes before the next begins.
const HIGH: f32 = 880.;
/// The line that leads to a column keeps this far from what it joins.
const OFF: f32 = 14.;
/// So much is said before the things: two sentences, and no more letters.
const SENTENCES: usize = 2;
const LETTERS: usize = 240;

/// One of them.
pub(super) struct Own {
    pub key: u64,
    pub wide: f32,
    /// It needs at least this much of a column to begin in it.
    pub least: f32,
    /// It is words alone.
    pub said: bool,
    /// How wide the name over it is.
    pub name: Option<f32>,
    /// How high its first line is, which the line that leads to it meets.
    pub line: Option<f32>,
    /// How far it has come.
    pub part: f32,
    pub drawn: AnyElement,
}

/// Where each of them stands, by how wide and high it is and what it needs,
/// and how large all of them are together.
fn placed(all: &[(f32, f32, f32)]) -> (Vec<Point>, Point) {
    let (mut at, mut wide, mut whole) = (Point::default(), 0f32, Point::default());
    let mut places = Vec::with_capacity(all.len());
    for (own, high, least) in all {
        if at.y > 0. && at.y + UNDER + least > HIGH {
            at = Point::new(at.x + wide + BETWEEN, 0.);
            wide = 0.;
        }
        if at.y > 0. {
            at.y += UNDER;
        }
        places.push(at);
        at.y += high;
        wide = wide.max(*own);
        whole = Point::new(at.x + wide, whole.y.max(at.y));
    }
    (places, whole)
}

/// They stand beside each other, and one line leads through them.
pub(super) struct Beside {
    pub all: Vec<Own>,
    /// So far before the first of them the line begins.
    pub from: f32,
    /// How far down it runs.
    pub level: f32,
    pub ink: Hsla,
    pub spots: Rc<RefCell<Spots>>,
    pub sight: (Camera, Rect),
    pub still: bool,
    /// Notes how far each column reaches, `before` being what stands at its
    /// left.
    pub ends: Rc<RefCell<Vec<f32>>>,
    pub before: f32,
    pub scale: Scale,
}

impl Element for Beside {
    type RequestLayoutState = Vec<(Point, Size<Pixels>)>;
    type PrepaintState = Vec<Cable>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let s = self.scale;
        let mut sizes = Vec::with_capacity(self.all.len());
        for own in &mut self.all {
            let room = size(
                AvailableSpace::Definite(s.at(own.wide)),
                AvailableSpace::MinContent,
            );
            sizes.push(own.drawn.layout_as_root(room, window, cx));
        }
        let high = |size: &Size<Pixels>| f32::from(size.height) / s.0;
        let all = self.all.iter().zip(&sizes);
        let all: Vec<_> = all
            .map(|(own, size)| (own.wide, high(size), own.least))
            .collect();
        let (places, whole) = placed(&all);
        let style = Laid {
            flex_shrink: 0.,
            size: size(s.at(whole.x).into(), s.at(whole.y + self.level).into()),
            ..Laid::default()
        };
        let id = window.request_layout(style, None, cx);
        (id, places.into_iter().zip(sizes).collect())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        places: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Vec<Cable> {
        let (s, (camera, view)) = (self.scale, self.sight);
        let mut lines = Vec::new();
        let mut ends: Vec<f32> = Vec::new();
        let mut from = -self.from;
        for (own, (place, size)) in self.all.iter_mut().zip(places) {
            let top = place.y == 0.;
            // The first line of each column is on the one that leads to it.
            let down = match own.line.filter(|_| top) {
                Some(line) => (self.level - line / 2.).max(0.),
                None => 0.,
            };
            let at = bounds.origin + point(s.at(place.x), s.at(place.y + down));
            let world = |p: gpui::Point<Pixels>| Point::new(p.x.into(), p.y.into());
            let to = Rect {
                origin: camera.world(world(at), view),
                size: world(point(size.width, size.height)).scaled(camera.zoom().recip()),
            };
            let now = self.spots.borrow_mut().go(own.key, to, self.still);
            let at = if now == to {
                at
            } else {
                let now = camera.project(now, view);
                point(px(now.origin.x), px(now.origin.y))
            };
            own.drawn.prepaint_at(at, window, cx);
            let end = self.before + place.x + own.wide;
            match ends.last_mut().filter(|_| !top) {
                Some(last) => *last = last.max(end),
                None => ends.push(end),
            }
            if top {
                let on = |x: f32| bounds.origin + point(s.at(x), s.at(self.level));
                let end = place.x - OFF;
                let end = from + (end - from) * own.part;
                if end - from > OFF {
                    lines.push(Cable {
                        points: vec![on(from), on(end)],
                        ink: self.ink,
                        dot: own.part >= 1.,
                    });
                }
                from = place.x + own.name.unwrap_or(own.wide) + OFF;
            }
        }
        *self.ends.borrow_mut() = ends;
        lines
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        lines: &mut Vec<Cable>,
        window: &mut Window,
        cx: &mut App,
    ) {
        for line in lines.iter() {
            paint_cable(line, self.scale, window);
        }
        for own in &mut self.all {
            own.drawn.paint(window, cx);
        }
    }
}

/// The words before the things, and what goes on beside them.
pub(super) fn brief(words: &[Words]) -> (Vec<Words>, Vec<Words>) {
    let mut first: Vec<Words> = Vec::new();
    let (mut said, mut letters) = (0, 0);
    for (i, paragraph) in words.iter().enumerate() {
        let mut from = 0;
        let mut cut = None;
        let text = spoken(paragraph);
        let ends = sentences(paragraph);
        let long = text.chars().count();
        for (at, end) in ends.iter().map(|(at, end)| (Some(*at), *end)) {
            if said >= SENTENCES || said > 0 && letters + (end - from) > LETTERS {
                break;
            }
            (said, letters) = (said + 1, letters + end - from);
            (from, cut) = (end, at);
        }
        let left = long.saturating_sub(from);
        let fits = said < SENTENCES && (said == 0 || letters + left <= LETTERS);
        if fits {
            (said, letters) = (said + 1, letters + left);
            first.push(paragraph.clone());
            continue;
        }
        let mut rest = Vec::new();
        match cut {
            Some(at) => {
                let (before, after) = parted(paragraph, at);
                first.push(before);
                rest.push(after);
            }
            None => rest.push(paragraph.clone()),
        }
        rest.extend_from_slice(&words[i + 1..]);
        return (first, rest);
    }
    (first, Vec::new())
}

/// These stand before a name and end no sentence.
const SHORT: [&str; 12] = [
    "dr", "mr", "mrs", "ms", "prof", "st", "no", "nr", "vs", "mt", "ing", "jr",
];

/// Where each sentence of a paragraph but the last ends: the span and the
/// place in it at which the next begins, and how many letters that is.
fn sentences(words: &[Span]) -> Vec<((usize, usize), usize)> {
    const MARK: char = '\u{fffc}';
    let mut all: Vec<(char, usize, usize)> = Vec::new();
    for (i, span) in words.iter().enumerate() {
        match span {
            Span::Plain(text) | Span::Strong(text) | Span::Soft(text) | Span::Code(text) => {
                all.extend(text.char_indices().map(|(at, c)| (c, i, at)));
            }
            Span::Link { words, .. } => all.extend(words.chars().map(|c| (c, i, 0))),
            Span::Cite(_) | Span::Says { .. } => all.push((MARK, i, 0)),
        }
    }
    let mut ends = Vec::new();
    let mut letters = 0;
    for k in 0..all.len() {
        let c = all[k].0;
        letters += usize::from(c != MARK);
        let whole = matches!(c, '。' | '！' | '？');
        if !(whole || matches!(c, '.' | '!' | '?' | '…')) {
            continue;
        }
        let before = all[..k].iter().rev().map(|(c, ..)| *c);
        let word: String = before.take_while(|c| c.is_alphanumeric()).collect();
        let word: String = word.chars().rev().collect();
        // "Dr. A. Meyer" and "No. 5" end nothing.
        if c == '.' && (word.chars().count() == 1 || SHORT.contains(&&*word.to_lowercase())) {
            continue;
        }
        let closes = |c: char| matches!(c, MARK | '”' | '"' | '’' | ')' | '»');
        let mut next = k + 1;
        let mut air = false;
        while let Some((c, ..)) = all.get(next)
            && (closes(*c) || c.is_whitespace())
        {
            air |= c.is_whitespace();
            next += 1;
        }
        let Some((begins, span, at)) = all.get(next).copied() else {
            break;
        };
        let opens = begins.is_uppercase() || matches!(begins, '“' | '„' | '«');
        let link = matches!(words[span], Span::Link { .. });
        if (whole || air && opens) && !link {
            ends.push(((span, at), letters));
        }
    }
    ends
}

fn parted(words: &[Span], (span, at): (usize, usize)) -> (Words, Words) {
    let (mut before, mut after) = (words[..span].to_vec(), Vec::new());
    let halves = |text: &str| {
        let (a, b) = text.split_at(at);
        (a.trim_end().to_owned(), b.to_owned())
    };
    let kept = |text: &String| (!text.is_empty()).then(|| text.clone());
    let (a, b) = match &words[span] {
        Span::Plain(text) => {
            let (a, b) = halves(text);
            (kept(&a).map(Span::Plain), Span::Plain(b))
        }
        Span::Strong(text) => {
            let (a, b) = halves(text);
            (kept(&a).map(Span::Strong), Span::Strong(b))
        }
        Span::Soft(text) => {
            let (a, b) = halves(text);
            (kept(&a).map(Span::Soft), Span::Soft(b))
        }
        Span::Code(text) => {
            let (a, b) = halves(text);
            (kept(&a).map(Span::Code), Span::Code(b))
        }
        other => (None, other.clone()),
    };
    before.extend(a);
    after.push(b);
    after.extend_from_slice(&words[span + 1..]);
    (before, after)
}

fn is_text(block: &Block) -> bool {
    matches!(section(block), Some(Section::Text { .. })) || matches!(block.part, Part::Text { .. })
}

fn is_tasks(block: &Block) -> bool {
    let style = match section(block) {
        Some(Section::List { style, .. }) => style,
        _ => return false,
    };
    matches!(style, Style::Tasks)
}

fn is_name(block: &Block) -> bool {
    matches!(section(block), Some(Section::Heading { .. }))
}

/// It says itself what it is of, so it can stand without a name.
fn is_own(block: &Block) -> bool {
    match section(block) {
        Some(Section::Grid { columns, .. }) => {
            let first = columns.first().map_or("", String::as_str);
            columns.len() > 2 && first.split_whitespace().nth(1).is_some()
        }
        _ => false,
    }
}

/// What belongs together: a name and all that follows it, or a thing and the
/// words before it.
fn grouped<'a>(blocks: &[&'a Block]) -> Vec<Vec<&'a Block>> {
    let mut groups: Vec<Vec<&Block>> = Vec::new();
    for block in blocks.iter().copied() {
        let anew = match groups.last() {
            None => true,
            Some(_) if is_name(block) => true,
            // One that says itself what it is of goes its own way, with what is
            // said about it, and so does what is left to do after it.
            Some(group) if is_name(group[0]) && is_own(block) => group.len() > 1,
            Some(group) if is_own(group[0]) && is_text(block) => group.len() > 1,
            Some(group) if is_tasks(block) => !group.iter().all(|b| is_said(b)),
            Some(group) if is_name(group[0]) => false,
            // What is shown goes on with what was shown before it.
            Some(group) if super::sheets::pictured(block) => {
                !group.iter().all(|b| super::sheets::pictured(b))
                    && !group.iter().all(|b| is_text(b))
            }
            Some(group) => group.iter().any(|b| !is_text(b)),
        };
        match groups.last_mut() {
            Some(group) if !anew => group.push(block),
            _ => groups.push(vec![block]),
        }
    }
    groups
}

/// Words, or the name over some.
fn is_said(block: &Block) -> bool {
    is_text(block) || is_name(block)
}

/// The groups in the order they stand in beside things that were chosen
/// between: first those with something to see or to do, that before its
/// words, and then those of words alone. While it is written the last one
/// may still become the one or the other, and words wait for the end, so that
/// nothing that stands is moved.
fn seen_first<'a>(groups: Vec<Vec<&'a Block>>, open: bool) -> Vec<Vec<&'a Block>> {
    let (seen, said): (Vec<_>, Vec<_>) = groups
        .into_iter()
        .partition(|group| !group.iter().all(|b| is_said(b)));
    let seen = seen.into_iter().map(|group| {
        let (names, rest): (Vec<_>, Vec<_>) = group.into_iter().partition(|b| is_name(b));
        let (words, things): (Vec<_>, Vec<_>) = rest.into_iter().partition(|b| is_text(b));
        names.into_iter().chain(things).chain(words).collect()
    });
    let said = said.into_iter().filter(|_| !open);
    seen.chain(said).collect()
}

/// How many of these stand under the first words, where nothing is held
/// against anything: those before the first that has a name.
pub(super) fn led(doc: &AnswerView, ids: &[u16]) -> usize {
    let blocks = doc.blocks.iter().filter(|b| ids.contains(&b.id));
    let blocks: Vec<&Block> = blocks.collect();
    match grouped(&blocks).first() {
        Some(first) if !is_name(first[0]) => first.len(),
        _ => 0,
    }
}

/// How wide a group stands, and how much of a column it needs to begin there.
fn measures(group: &[&Block]) -> (f32, f32) {
    let wide = |block: &&Block| match section(block) {
        Some(Section::Grid { columns, .. }) => columns.len() > 2,
        Some(Section::Parts { .. } | Section::Days { .. } | Section::Note { .. }) => true,
        None => matches!(
            block.part,
            Part::Table { .. } | Part::Comparison { .. } | Part::Diagram { .. }
        ),
        _ => false,
    };
    let least = |block: &&Block| match section(block) {
        Some(Section::Heading { .. }) => 34.,
        Some(Section::Text { .. }) => 66.,
        Some(Section::Pictures { .. } | Section::Video { .. }) => 220.,
        _ => 160.,
    };
    let needs = group.iter().take(3).map(least).sum();
    (if group.iter().any(wide) { LARGE } else { PLACE }, needs)
}

/// About how high this stands, before it is laid out.
fn guess(block: &Block) -> f32 {
    match section(block) {
        Some(Section::Heading { .. }) => 34.,
        Some(Section::Text { .. }) => 88.,
        Some(Section::List { items, .. }) => 34. * items.len() as f32,
        Some(Section::Facts { items }) => 24. * items.len() as f32,
        Some(Section::Grid { rows, .. }) => 40. + 46. * rows.len() as f32,
        _ => 240.,
    }
}

/// What needs more room across than a column has stands under the first part,
/// where that ends early: the ids of the first such group. What `stood` there
/// once stays, however long it gets.
pub(super) fn under(
    doc: &AnswerView,
    layout: &Layout,
    (led, rest): (&[u16], &[u16]),
    stood: impl Fn(u16) -> bool,
) -> Vec<u16> {
    /// The headline with its two sentences, and the way to ask on.
    const ALWAYS: f32 = 200. + 170.;
    let find = |id: &u16| doc.blocks.iter().find(|block| block.id == *id);
    let first: f32 = match &layout.stands {
        Stands::Choice { things, table, .. } => {
            let rows = find(table).map_or(200., guess);
            let has_pictures = things.iter().any(|thing| thing.own);
            rows + if has_pictures { 130. } else { 40. }
        }
        Stands::Coming | Stands::Page => led.iter().filter_map(find).map(guess).sum(),
        _ => return Vec::new(),
    };
    let blocks: Vec<&Block> = rest.iter().filter_map(find).collect();
    let mut groups = grouped(&blocks).into_iter();
    let fits = |group: &Vec<&Block>| {
        let high: f32 = group.iter().map(|block| guess(block)).sum();
        measures(group).0 > PLACE && (stood(group[0].id) || ALWAYS + first + UNDER + high <= HIGH)
    };
    let group = groups.find(fits).unwrap_or_default();
    group.iter().map(|block| block.id).collect()
}

/// What is left to see to: a list alone under its name at the very end.
fn to_do(doc: &AnswerView, rest: &[u16]) -> Option<u16> {
    let blocks = doc.blocks.iter().filter(|b| rest.contains(&b.id));
    let blocks: Vec<&Block> = blocks.collect();
    let last = grouped(&blocks).pop()?;
    let is_left = matches!(last[..], [name, _] if is_name(name));
    (doc.next.is_none() && is_left).then_some(last[0].id)
}

impl AnswerLayer {
    /// One group under the first part, as wide as that.
    pub(super) fn group_under(
        &mut self,
        ids: &[u16],
        on: On,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        // Notes that it stands here.
        self.came(("under", *ids.first()?));
        let full = Some(on.width);
        let group = self.groups_of(ids, (true, None, full), on, cx).pop()?;
        Some(group.drawn)
    }

    /// All that stands beside the first part, in its order.
    pub(super) fn beyond(
        &mut self,
        layout: &Layout,
        rest: &[u16],
        on: On,
        cx: &mut Context<Self>,
    ) -> Vec<Own> {
        let mut all = Vec::new();
        let told = on.told();
        if told {
            all.extend(self.more_words(layout, rest, on, cx));
        }
        if let Stands::Choice {
            drawn: Some(id), ..
        } = layout.stands
        {
            all.extend(self.groups_of(&[id], (told, None, None), on, cx));
        }
        let left = to_do(on.doc, rest);
        let groups = self.groups_of(rest, (told, left, None), on, cx);
        if told {
            all.extend(groups);
            return all;
        }
        let words = |own: &Own| own.said;
        let (said, seen): (Vec<Own>, Vec<Own>) = groups.into_iter().partition(words);
        all.extend(seen);
        if !on.open() {
            all.extend(self.more_words(layout, rest, on, cx));
        }
        all.extend(said);
        all
    }

    /// What was said before the things and is more than fits there.
    fn more_words(
        &mut self,
        layout: &Layout,
        rest: &[u16],
        on: On,
        cx: &mut Context<Self>,
    ) -> Option<Own> {
        let (_, more) = brief(&layout.words);
        // While nothing but words is there, what they lead to is still open.
        let waits = on.open() && matches!(layout.stands, Stands::Coming) && rest.is_empty();
        if more.is_empty() || waits {
            return None;
        }
        let drawn = self.goes_on_in_words(&more, on.wide(PLACE), cx);
        Some(Own {
            key: key("more-words"),
            wide: PLACE,
            least: 120.,
            said: true,
            name: None,
            line: Some(text::reading().line.into()),
            part: self.came("more-words"),
            drawn,
        })
    }

    fn groups_of(
        &mut self,
        ids: &[u16],
        (told, left, full): (bool, Option<u16>, Option<f32>),
        on: On,
        cx: &mut Context<Self>,
    ) -> Vec<Own> {
        let s = on.sight.scale;
        let blocks = on.doc.blocks.iter().filter(|b| ids.contains(&b.id));
        let blocks: Vec<&Block> = blocks.collect();
        let mut groups = grouped(&blocks);
        if !told {
            groups = seen_first(groups, on.open());
        }
        let mut out = Vec::with_capacity(groups.len());
        for group in &groups {
            let (wide, least) = measures(group);
            let wide = full.unwrap_or(wide);
            let from = (on.sight, on.trace);
            let mut column = div().w(s.at(wide)).flex().flex_col();
            let mut before: Option<&Block> = None;
            let to_do = left == Some(group[0].id);
            let mut empty = true;
            let mut shown = group.iter().copied().peekable();
            while let Some(block) = shown.next() {
                let drawn = match section(block) {
                    _ if super::sheets::pictured(block) => {
                        let mut row = vec![block];
                        while let Some(next) = shown.next_if(|b| super::sheets::pictured(b)) {
                            row.push(next);
                        }
                        let row = row.into_iter();
                        self.strip(on.doc, block.id, row, (wide, Some(2)), on.sight, cx)
                    }
                    Some(Section::List {
                        style: Style::Points,
                        items,
                    }) if to_do => {
                        let live = on.free;
                        Some(self.tasks(on.doc, block.id, items, from, live, cx))
                    }
                    _ => self.said_after(on.doc, block, wide, from, cx),
                };
                let Some(drawn) = drawn else { continue };
                empty &= is_name(block);
                let air = before.map(|before| between(before, block));
                column = column.child(
                    div()
                        .when_some(air, |el, air| el.pt(s.of(air)))
                        .child(drawn),
                );
                before = Some(block);
            }
            if empty {
                continue;
            }
            let name = group.first().and_then(|b| match section(b) {
                Some(Section::Heading { text }) => Some(text),
                _ => None,
            });
            let key = key(("own", group[0].id));
            let line = match (name, group.first()) {
                (Some(_), _) => Some(heading().line),
                (_, Some(first)) if is_text(first) => Some(text::reading().line),
                _ => None,
            };
            let part = self.came(("own", group[0].id));
            out.push(Own {
                key,
                wide,
                least,
                said: group.iter().all(|b| is_said(b)),
                name: name.map(|name| width(name, heading(), cx).min(wide)),
                line: line.map(f32::from),
                part,
                drawn: self
                    .coming(("own", group[0].id), column, on.sight)
                    .into_any_element(),
            });
        }
        out
    }

    /// The steps there, under a view of what they lead to, and the places of
    /// what they make.
    pub(super) fn steps(
        &mut self,
        (card, road): (CardId, &RoadView),
        shown: Option<(Cite, String)>,
        on: On,
        cx: &mut Context<Self>,
    ) -> Vec<Own> {
        const VIEW: f32 = 0.5;
        let s = on.sight.scale;
        let road = (card, road);
        let shown = shown.map(|shown| {
            let high = (on.width * VIEW).round();
            let shown = self.shows(shown, (on.width, Some(high)), on, cx);
            div().pb(s.of(space::s16())).child(shown)
        });
        let least = 200. + if shown.is_some() { on.width * VIEW } else { 0. };
        let steps = self.road(road, on.width, on.sight, cx);
        let steps = div()
            .w(s.at(on.width))
            .flex()
            .flex_col()
            .children(shown)
            .child(steps);
        let places = self.places(road, on.width, on.sight, cx);
        let of = |this: &mut Self, what: &'static str, least: f32, drawn: AnyElement| Own {
            key: key(what),
            wide: on.width,
            least,
            said: false,
            name: None,
            line: None,
            part: this.came(what),
            drawn,
        };
        let steps = self.coming("own-steps", steps, on.sight).into_any_element();
        let mut all = vec![of(self, "own-steps", least, steps)];
        if let Some(places) = places {
            all.push(of(self, "own-places", 240., places.into_any_element()));
        }
        all
    }

    /// The words that go on where the first of them ended.
    fn goes_on_in_words(&mut self, words: &[Words], on: On, cx: &mut Context<Self>) -> AnyElement {
        let s = on.sight.scale;
        let told: Vec<_> = words
            .iter()
            .enumerate()
            .map(|(i, words)| Prose {
                id: format!("more-{i}").into(),
                runs: self.runs(on.doc, words, on.sight),
                step: text::reading(),
                ink: on.sight.look.ink.secondary,
                lines: None,
                trace: on.trace.clone(),
                open: self.follows(cx),
                scale: s,
            })
            .collect();
        let told = div()
            .w(s.at(on.width))
            .flex()
            .flex_col()
            .gap(s.of(space::s12()))
            .children(told);
        self.coming("more-words", told, on.sight).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(words: &[Words]) -> Vec<String> {
        words.iter().map(|w| spoken(w)).collect()
    }

    #[test]
    fn two_sentences_stand_before_the_things() {
        let words = vec![vec![
            Span::Plain("Two things decide it. ".into()),
            Span::Strong("Memory".into()),
            Span::Plain(" decides what fits, approx. 16 GB.".into()),
            Span::Cite(2),
            Span::Plain(" The trap is the price.".into()),
        ]];
        let (first, rest) = brief(&words);
        assert_eq!(
            said(&first),
            ["Two things decide it. Memory decides what fits, approx. 16 GB."]
        );
        assert!(first[0].contains(&Span::Cite(2)));
        assert_eq!(said(&rest), ["The trap is the price."]);
        // What is still being written begins in the same place.
        let (first, rest) = brief(&[vec![Span::Plain("Two things decide it. Mem".into())]]);
        assert_eq!((first.len(), rest.len()), (1, 0));
        let one = vec![Span::Plain("Dr. A. Meyer says so.".into())];
        assert!(sentences(&one).is_empty());
    }

    #[test]
    fn paragraphs_after_two_sentences_go_on_beside() {
        let line = |s: &str| vec![Span::Plain(s.into())];
        let (first, rest) = brief(&[line("One."), line("Two."), line("Three.")]);
        assert_eq!(said(&first), ["One.", "Two."]);
        assert_eq!(said(&rest), ["Three."]);
        let long = "a".repeat(300);
        let (first, rest) = brief(&[line(&long), line("More.")]);
        assert_eq!((first.len(), rest.len()), (1, 1));
    }

    #[test]
    fn a_grid_that_says_what_it_is_of_goes_its_own_way() {
        let block = |id: u16, section: Section| Block {
            id,
            part: Part::Written(section),
        };
        let text = |id| block(id, Section::Text { words: vec![] });
        let grid = |id, first: &str| {
            let columns = [first, "Guests say", "A night"].map(String::from).into();
            block(
                id,
                Section::Grid {
                    columns,
                    rows: vec![],
                    pick: None,
                    heads: vec![],
                    told: None,
                    named: false,
                    measures: vec![],
                },
            )
        };
        let tasks = |id| {
            let (style, items) = (Style::Tasks, vec![]);
            block(id, Section::List { style, items })
        };
        let name = |id| {
            let text = "Sunday".into();
            block(id, Section::Heading { text })
        };
        let ids = |first: &str| {
            let blocks = [name(1), text(2), grid(3, first), text(4), tasks(5)];
            let blocks: Vec<&Block> = blocks.iter().collect();
            let groups = grouped(&blocks).into_iter();
            let ids = groups.map(|group| group.iter().map(|b| b.id).collect::<Vec<_>>());
            ids.collect::<Vec<_>>()
        };
        assert_eq!(ids("Where to stay"), [vec![1, 2], vec![3, 4], vec![5]]);
        assert_eq!(ids("Hotel"), [vec![1, 2, 3, 4], vec![5]]);
    }

    #[test]
    fn what_can_be_seen_stands_before_what_is_only_said() {
        let block = |id: u16, section: Section| Block {
            id,
            part: Part::Written(section),
        };
        let name = |id, text: &str| block(id, Section::Heading { text: text.into() });
        let text = |id, words: &str| {
            let words = vec![Span::Plain(words.into())];
            block(id, Section::Text { words })
        };
        let list = |id| {
            block(
                id,
                Section::List {
                    style: Style::Points,
                    items: vec![],
                },
            )
        };
        let all = [
            name(1, "What it gets you"),
            text(2, "A model of 20 billion."),
            name(3, "How fast"),
            text(4, "It follows the memory."),
            list(5),
            name(6, "Before you order"),
            list(7),
        ];
        let ids = |open: bool, most: usize| -> Vec<Vec<u16>> {
            let all: Vec<&Block> = all.iter().take(most).collect();
            let groups = seen_first(grouped(&all), open);
            groups
                .iter()
                .map(|g| g.iter().map(|b| b.id).collect())
                .collect()
        };
        assert_eq!(ids(false, 7), [vec![3, 5, 4], vec![6, 7], vec![1, 2]]);
        // While it is written every one that stands keeps its place.
        assert_eq!(ids(true, 4), Vec::<Vec<u16>>::new());
        assert_eq!(ids(true, 5), [vec![3, 5, 4]]);
        assert_eq!(ids(true, 7), [vec![3, 5, 4], vec![6, 7]]);
    }

    #[test]
    fn a_thing_keeps_its_place_while_more_come() {
        let all = [(380., 200., 100.), (380., 520., 160.), (380., 90., 160.)];
        let (places, whole) = placed(&all);
        assert_eq!(places[1], Point::new(0., 240.));
        assert_eq!(places[2], Point::new(380. + BETWEEN, 0.));
        assert_eq!(whole.x, 380. * 2. + BETWEEN);
        assert_eq!(placed(&all[..2]).0, places[..2]);
        // The last one may grow as long as it likes.
        let grown = [all[0], (380., 900., 160.)];
        assert_eq!(placed(&grown).0, places[..2]);
    }
}
