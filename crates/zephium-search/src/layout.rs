use crate::{Kind, Mode, Subject};
use std::collections::BTreeMap;
use zephium_canvas_model::{Card, Group, Id, Layout, LayoutError, Rect};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum Section {
    Subject,
    Pages,
    Voices,
    Pictures,
    Related,
    Products,
    People,
    Companies,
    Figures,
    Filings,
    Papers,
}

#[derive(Clone, Copy)]
pub enum Content<'a> {
    Subject,
    Result(&'a crate::Hit),
    Related(&'a crate::Related),
    Figure(&'a crate::Fact),
}

pub struct Map<'a> {
    pub layout: Layout,
    pub sections: Vec<Section>,
    entries: BTreeMap<Id, Content<'a>>,
}

impl<'a> Map<'a> {
    pub fn content(&self, id: Id) -> Option<Content<'a>> {
        self.entries.get(&id).copied()
    }
}

fn section(mode: Mode, kind: Kind) -> Section {
    use Section::*;
    match (mode, kind) {
        (Mode::Shopping, Kind::Product | Kind::Offer) => Products,
        (Mode::Companies | Mode::People, Kind::Person) => People,
        (Mode::Companies | Mode::People, Kind::Organization) => Companies,
        (Mode::Finance | Mode::Companies, Kind::Series) => Figures,
        (Mode::Finance, Kind::Filing) => Filings,
        (Mode::Research, Kind::Paper) => Papers,
        (_, Kind::Image | Kind::Video) => Pictures,
        (_, Kind::News | Kind::Discussion) => Voices,
        _ => Pages,
    }
}

// Each section grows into its own strip. Neither the final count nor
// classification that can arrive later (like the official site) sets a slot.
fn position(mode: Mode, section: Section, index: usize) -> Rect {
    use Section::*;
    let n = index as f32;
    let column = |x, y, w, h| Rect::new(x, y + n * (h + 20.), w, h);
    let above = |x, w, h| Rect::new(x, -148. - h - n * (h + 20.), w, h);
    let strip = |y, w, h| {
        let step = index.div_ceil(2) as f32 * if index % 2 == 1 { 1. } else { -1. };
        Rect::new(step * (w + 24.) - w / 2., y, w, h)
    };
    match (mode, section) {
        (_, Subject) => Rect::new(-188., -108., 376., 216.),
        (Mode::Shopping, Products) => strip(160., 288., 364.),
        (Mode::Finance, Figures) => strip(160., 520., 272.),
        (Mode::Finance, Filings) => strip(476., 292., 172.),
        (Mode::Research, Papers) => column(-144., 156., 288., 196.),
        (Mode::Shopping | Mode::Finance | Mode::Research, Pages) => above(-548., 332., 172.),
        (Mode::Shopping | Mode::Finance | Mode::Research, Voices) => above(216., 332., 172.),
        (Mode::Shopping | Mode::Finance | Mode::Research, Related) => above(-160., 320., 128.),
        (Mode::Research, Pictures) => above(584., 264., 196.),
        (Mode::Shopping | Mode::Finance, Pictures) => {
            let y = if mode == Mode::Shopping { 572. } else { 696. };
            wall(index, y)
        }
        (Mode::Companies, People) | (Mode::People, Companies) => column(-686., -108., 268., 192.),
        (Mode::People, People) | (Mode::Companies, Companies) => column(418., -108., 268., 192.),
        (Mode::Companies | Mode::People, Pages) => above(-682., 280., 164.),
        (Mode::Companies | Mode::People, Voices) => above(402., 280., 164.),
        (_, Figures) => above(-368., 352., 144.),
        (Mode::Companies, Related) => above(16., 352., 144.),
        (_, Related) => above(-154., 308., 140.),
        (_, Pages) => column(-736., -108., 320., 176.),
        (_, Voices) => column(416., -108., 320., 176.),
        (_, Pictures) => wall(index, 148.),
        _ => unreachable!("section is selected by mode"),
    }
}

fn wall(i: usize, y: f32) -> Rect {
    let col = [0., -1., 1.][i % 3];
    Rect::new(col * 264. - 126., y + (i / 3) as f32 * 200., 252., 188.)
}

pub fn layout(subject: &Subject) -> Result<Map<'_>, LayoutError> {
    layout_at(subject, 0., 0.)
}

/// Use the subject card's centre in workspace coordinates. Entry IDs are
/// local to the subject and stable as later results arrive.
pub fn layout_at<'a>(subject: &'a Subject, x: f32, y: f32) -> Result<Map<'a>, LayoutError> {
    let mode = subject.request().mode;
    let mut groups = BTreeMap::<Section, Vec<Card>>::new();
    let mut entries = BTreeMap::new();
    let mut years = BTreeMap::new();
    let mut anchor = None;
    let mut add = |id: Id, section: Section, content: Content<'a>| {
        let cards = groups.entry(section).or_default();
        let mut rect = position(mode, section, cards.len());
        if let (Section::Papers, Content::Result(hit)) = (section, content) {
            let year = hit
                .first
                .item
                .published
                .as_deref()
                .and_then(|d| d.get(..4))
                .and_then(|y| y.parse::<u16>().ok());
            let row = years.entry(year).or_insert(0_u16);
            if let Some(year) = year {
                let first = *anchor.get_or_insert(year);
                rect.origin.y = 156. + f32::from(*row) * 216.;
                rect.origin.x += (i32::from(year) - i32::from(first)) as f32 * 320.;
            } else {
                // Undated papers occupy their own column above the time axis.
                rect.origin.x = -876.;
                rect.origin.y = -344. - f32::from(*row) * 216.;
            }
            *row += 1;
        }
        rect.origin.x += x;
        rect.origin.y += y;
        cards.push(Card {
            id,
            opener: (id != 1).then_some(1),
            rect,
            placed: false,
        });
        entries.insert(id, content);
    };
    add(1, Section::Subject, Content::Subject);
    if !subject.folded() {
        let (before, after) = subject.hits().split_at(subject.entity_at);
        for (i, hit) in before.iter().enumerate() {
            add(
                i as Id + 2,
                section(mode, hit.first.item.kind),
                Content::Result(hit),
            );
        }
        if let Some(entity) = subject.entity() {
            for (i, r) in entity.related.iter().enumerate() {
                add(1024 + i as Id, Section::Related, Content::Related(r));
            }
            if matches!(mode, Mode::Companies | Mode::Finance) {
                for (i, f) in entity.facts.iter().enumerate() {
                    add(2048 + i as Id, Section::Figures, Content::Figure(f));
                }
            }
        }
        for (i, hit) in after.iter().enumerate() {
            add(
                (i + before.len()) as Id + 2,
                section(mode, hit.first.item.kind),
                Content::Result(hit),
            );
        }
    }
    let sections = groups.keys().copied().collect();
    let layout = Layout::restore(
        groups
            .into_iter()
            .map(|(s, cards)| Group {
                id: s as Id + 1,
                cards,
            })
            .collect(),
    )?;
    Ok(Map {
        layout,
        sections,
        entries,
    })
}
