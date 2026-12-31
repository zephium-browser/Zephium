//! What belongs to the thing above it, each on a sheet under its own name:
//! films to see, pictures to use, the table the words rest on.
use zephium_host::cards::runs::{Item, Section};
use zephium_ui::parts::answer::{Seen, Sheet, INSET};

use super::*;

const GAP: f32 = 12.;
/// Under so little width a sheet has a row of its own.
const LEAST: f32 = 300.;
/// So many of a list are shown on a sheet.
const SHOWN: usize = 4;

/// The blocks of a sheet, and the heading over them.
struct Held<'a> {
    title: Option<&'a Block>,
    blocks: Vec<&'a Block>,
}

fn written(block: &Block) -> Option<&Section> {
    match &block.part {
        Part::Written(section) => Some(section),
        _ => None,
    }
}

pub(super) fn pictured(block: &Block) -> bool {
    matches!(
        written(block),
        Some(Section::Pictures { .. } | Section::Video { .. })
    )
}

/// What stands together, and the words that stand by themselves.
fn sorted<'a>(blocks: &[&'a Block]) -> (Vec<Held<'a>>, Vec<&'a Block>) {
    let (mut sheets, mut words): (Vec<Held>, Vec<&Block>) = (vec![], vec![]);
    let mut title = None;
    for block in blocks.iter().copied() {
        match written(block) {
            Some(Section::Heading { .. }) => {
                words.extend(title.replace(block));
            }
            Some(Section::Text { .. } | Section::Title { .. } | Section::Next { .. }) => {
                words.extend(title.take());
                words.push(block);
            }
            _ => match sheets.last_mut() {
                // Pictures and films that follow each other lie on one.
                Some(held) if title.is_none() && pictured(block) && pictured(held.blocks[0]) => {
                    held.blocks.push(block);
                }
                _ => sheets.push(Held {
                    title: title.take(),
                    blocks: vec![block],
                }),
            },
        }
    }
    words.extend(title);
    (sheets, words)
}

impl AnswerLayer {
    pub(super) fn sheets(
        &mut self,
        ids: &[u16],
        on: On,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let s = on.sight.scale;
        let blocks: Vec<&Block> = on
            .doc
            .blocks
            .iter()
            .filter(|b| ids.contains(&b.id))
            .collect();
        let (sheets, words) = sorted(&blocks);
        let most = (((on.width + GAP) / (LEAST + GAP)) as usize).clamp(1, 3);
        let across = sheets
            .len()
            .div_ceil(sheets.len().div_ceil(most).max(1))
            .max(1);
        let each = ((on.width - GAP * (across as f32 - 1.)) / across as f32).floor();
        let mut lines: Vec<Vec<AnyElement>> = vec![];
        for (i, held) in sheets.iter().enumerate() {
            let drawn = self.sheet(held, on.wide(each - INSET * 2.), cx);
            let Some(drawn) = drawn else { continue };
            let drawn = self.coming(("sheet", i), drawn, on.sight).size_full();
            let drawn = div().flex_none().w(s.at(each)).child(drawn);
            match lines.last_mut() {
                Some(line) if line.len() < across => line.push(drawn.into_any_element()),
                _ => lines.push(vec![drawn.into_any_element()]),
            }
        }
        let ids: Vec<u16> = words.iter().map(|b| b.id).collect();
        let words = self.others(&ids, true, on, cx);
        (!lines.is_empty() || words.is_some()).then(|| {
            let line = |line| div().flex().items_stretch().gap(s.at(GAP)).children(line);
            div()
                .flex()
                .flex_col()
                .gap(s.at(GAP))
                .children(lines.into_iter().map(line))
                .children(words.map(|words| div().pt(s.of(space::s16())).child(words)))
                .into_any_element()
        })
    }

    fn sheet(&mut self, held: &Held, on: On, cx: &mut Context<Self>) -> Option<AnyElement> {
        let from = (on.sight, on.trace);
        let first = *held.blocks.first()?;
        let drawn = match written(first) {
            Some(Section::Items { items }) => {
                let rows: Vec<_> = items
                    .iter()
                    .take(SHOWN)
                    .enumerate()
                    .map(|(i, item)| self.seen((first.id, i), item, on, cx))
                    .collect();
                div()
                    .flex()
                    .flex_col()
                    .gap(on.sight.scale.of(space::s16()))
                    .children(rows)
                    .into_any_element()
            }
            _ if pictured(first) => {
                let blocks = held.blocks.iter().copied();
                self.strip(on.doc, first.id, blocks, (on.width, Some(2)), on.sight, cx)?
            }
            _ => self.said_after(on.doc, first, on.width, from, cx)?,
        };
        let title = held
            .title
            .and_then(|title| self.said_after(on.doc, title, on.width, from, cx));
        let scale = on.sight.scale;
        let sheet = Sheet {
            title,
            held: drawn,
            scale,
        };
        Some(sheet.into_any_element())
    }

    fn seen(&mut self, id: (u16, usize), item: &Item, on: On, cx: &mut Context<Self>) -> Seen {
        let site = crate::media::site_name(&item.url).unwrap_or_default();
        let sources = &on.doc.sources;
        let icon = sources
            .iter()
            .find(|s| s.site.as_ref() == site && s.icon.is_some());
        Seen {
            id: format!("seen-{}-{}", id.0, id.1).into(),
            still: self.look_of(&item.url, cx),
            icon: icon.and_then(|s| self.tuned(&s.icon, &on.sight.look)),
            site: site.into(),
            name: item.name.clone().into(),
            line: super::super::parts::capital(&spoken(&item.detail)).into(),
            press: self.lead_to(item.url.clone(), cx),
            scale: on.sight.scale,
        }
    }
}
