//! What there is at hand: the pages of today as the questions they came from,
//! the page last read elsewhere, the last file and the last note.

use std::cmp::Reverse;
use std::collections::HashMap;
use std::sync::Arc;

use gpui::{Context, RenderImage, SharedString};

use super::super::places::library::Seen;
use zephium_core::product::Canvas;

use crate::model::{Card, CardId, CardKind, ResourceId, WorkspaceId};
use crate::shell::downloads::Got;
use crate::shell::Shell;

/// The most questions of today, and the most other workspaces that are asked
/// for their last page.
const STRANDS: usize = 4;
const ELSEWHERE: usize = 2;
/// The most pages one of them brings.
const PAGES: usize = 8;
/// How many of them are seen at once.
const SEEN: usize = 3;
/// The most that is laid out at once.
pub(super) const MOST: usize = 4;

#[derive(Clone)]
pub(super) struct Page {
    pub card: CardId,
    /// The workspace it is in now.
    pub from: WorkspaceId,
    pub url: String,
    pub name: SharedString,
    pub picture: Option<Arc<RenderImage>>,
    pub icon: Option<Arc<RenderImage>>,
}

#[derive(Clone)]
pub(super) enum What {
    Pages(Vec<Page>),
    File(SharedString, Seen),
    Note(ResourceId, SharedString),
}

/// One thing that can be put in.
#[derive(Clone)]
pub(super) struct Thing {
    pub what: What,
    pub name: SharedString,
    /// Where it comes from.
    pub about: SharedString,
    /// Its name is what they asked for.
    pub asked: bool,
}

impl Thing {
    pub fn pages(&self) -> &[Page] {
        match &self.what {
            What::Pages(pages) => pages,
            _ => &[],
        }
    }
}

/// What a page is called, without its site, and once where it says it twice.
fn plain(title: &str, site: &str) -> SharedString {
    let title = zephium_core::item::title_without_site(title, site);
    // "Tokyo – Travel guide at Wikivoyage" is Tokyo there.
    let named = site.rsplit('.').nth(1).filter(|name| name.len() > 3);
    let title = match (title.rsplit_once(" – "), named) {
        (Some((name, tail)), Some(site)) if tail.to_lowercase().ends_with(site) => name,
        _ => title,
    };
    match title.split_once(" - ") {
        Some((name, again)) if name == again => name.to_owned().into(),
        _ => title.to_owned().into(),
    }
}

/// The card the others of its kind began with.
fn root(cards: &HashMap<CardId, &Card>, mut id: CardId) -> CardId {
    // A chain of its own making has an end; a broken one is left here.
    for _ in 0..32 {
        let parent = cards.get(&id).and_then(|card| card.origin.parent());
        match parent.filter(|parent| cards.contains_key(parent)) {
            Some(parent) => id = parent,
            None => break,
        }
    }
    id
}

impl Shell {
    fn page_of(&self, canvas: &Canvas, card: &Card) -> Option<Page> {
        let page = canvas.pages.get(&card.id).filter(|page| !page.anonymous)?;
        let site = crate::media::site(&page.url)?;
        let board = self.board.borrow();
        let shown = board.faces.get(&card.id).map(|face| face.title.clone());
        let name = shown
            .filter(|title| !title.is_empty())
            .or_else(|| (!card.title.is_empty()).then(|| card.title.clone().into()))
            .map_or_else(|| site.clone().into(), |title| plain(&title, &site));
        Some(Page {
            card: card.id,
            from: canvas.workspace.id,
            url: page.url.clone(),
            name,
            picture: board.media.clear_picture(card.id),
            icon: board.icon(card.id, Some(&site)),
        })
    }

    /// The pages of a day, each question with what was opened from it. The
    /// latest comes first.
    fn strands(&self, canvas: &Canvas) -> Vec<Thing> {
        let cards: HashMap<_, _> = canvas.cards.iter().map(|card| (card.id, card)).collect();
        let mut strands: Vec<(CardId, Vec<&Card>)> = Vec::new();
        let mut pages: Vec<_> = canvas
            .cards
            .iter()
            .filter(|card| matches!(card.kind, CardKind::Page(_)))
            .collect();
        pages.sort_by_key(|card| Reverse(card.changed));
        for card in pages {
            let from = root(&cards, card.id);
            match strands.iter_mut().find(|(root, _)| *root == from) {
                Some((_, pages)) => pages.push(card),
                None => strands.push((from, vec![card])),
            }
        }
        strands
            .into_iter()
            .filter_map(|(from, pages)| {
                // As they were read, one after the other.
                let mut pages = pages;
                pages.truncate(PAGES);
                pages.reverse();
                // Where it began gives a pile its name and its face.
                if let Some(at) = pages.iter().position(|card| card.id == from) {
                    let began = pages.remove(at);
                    pages.insert(0, began);
                }
                let pages: Vec<_> = pages
                    .into_iter()
                    .filter_map(|card| self.page_of(canvas, card))
                    .collect();
                let first = pages.first()?;
                let question = cards.get(&from).filter(|card| {
                    matches!(card.kind, CardKind::Search(_)) && !card.title.is_empty()
                });
                Some(Thing {
                    asked: question.is_some(),
                    name: question
                        .map_or_else(|| first.name.clone(), |card| card.title.clone().into()),
                    about: match pages.len() {
                        1 => crate::media::site(&first.url).unwrap_or_default().into(),
                        many => format!("{many} pages").into(),
                    },
                    what: What::Pages(pages),
                })
            })
            .collect()
    }

    /// Today, and yesterday for as long as nothing was opened today.
    fn today_at_hand(&self) -> Vec<Thing> {
        let places = &self.store.state.places;
        let today = self.today();
        let day = |day| {
            let mut rows = places.active.iter();
            rows.find(|row| row.day == Some(day) && row.space == places.space)
        };
        for day in [Some(today), today.add_days(-1)]
            .into_iter()
            .flatten()
            .filter_map(day)
        {
            if Some(day.id) == self.workspace() {
                continue;
            }
            let found = self
                .preview(day.id)
                .map(|canvas| self.strands(canvas))
                .unwrap_or_default();
            if !found.is_empty() {
                return found.into_iter().take(STRANDS).collect();
            }
        }
        Vec::new()
    }

    /// The page last seen in each of the workspaces they were in last.
    fn left_elsewhere(&self) -> Vec<Thing> {
        let places = &self.store.state.places;
        let here = self.workspace();
        let mut rows: Vec<_> = places
            .active
            .iter()
            .filter(|row| row.day.is_none() && Some(row.id) != here && row.space == places.space)
            .collect();
        rows.sort_by_key(|row| Reverse((places.visits.get(&row.id), row.changed)));
        rows.into_iter()
            .take(ELSEWHERE)
            .filter_map(|row| {
                let canvas = self.preview(row.id)?;
                let mut last = self.strands(canvas).into_iter().next()?;
                if let What::Pages(pages) = &mut last.what {
                    pages.truncate(1);
                    last.name = pages.first()?.name.clone();
                }
                last.about = self.name_of(row);
                Some(last)
            })
            .collect()
    }

    fn last_file(&mut self, cx: &mut Context<Self>) -> Option<Thing> {
        let got = self.downloads.iter().filter(|d| d.got == Got::Done);
        let last = got.max_by_key(|d| d.at)?;
        let (id, name, about) = (last.id.clone(), last.name.clone(), last.site.clone());
        let face = self.file_face(&id, false, cx);
        (!matches!(face, Seen::Gone)).then_some(Thing {
            what: What::File(id, face),
            name,
            about,
            asked: false,
        })
    }

    fn last_note(&self) -> Option<Thing> {
        let here: Option<WorkspaceId> = self.workspace();
        let (at, notes) = self.blank.notes.as_ref()?;
        let note = notes.first().filter(|_| Some(*at) == here)?;
        Some(Thing {
            what: What::Note(ResourceId::parse(&note.id)?, note.preview.clone().into()),
            // One without a heading begins with its words.
            name: if note.title == "Untitled" {
                "".into()
            } else {
                note.title.clone().into()
            },
            about: "Note".into(),
            asked: false,
        })
    }

    /// Everything, in the order the arrow keys walk it: what they were at,
    /// the file and the note, then pages that belong elsewhere.
    pub(super) fn at_hand(&mut self, cx: &mut Context<Self>) -> Vec<Thing> {
        if self.store.link.private {
            return Vec::new();
        }
        self.list_last_notes(cx);
        let file = self.last_file(cx);
        let note = self.last_note();
        let mut all = self.today_at_hand();
        let others = self.left_elsewhere();
        all.truncate(MOST - usize::from(file.is_some()) - usize::from(note.is_some()));
        all.extend(file);
        all.extend(note);
        for other in others {
            let known = |url: &str| {
                all.iter()
                    .flat_map(|thing: &Thing| thing.pages())
                    .any(|page| page.url == url)
            };
            if all.len() < MOST && !other.pages().iter().any(|page| known(&page.url)) {
                all.push(other);
            }
        }
        // One not seen since the start is shown as it was kept.
        for thing in &mut all {
            if let What::Pages(pages) = &mut thing.what {
                for page in pages.iter_mut().take(SEEN) {
                    if page.picture.is_none() {
                        page.picture = self.kept_picture(&page.url, false, cx);
                    }
                }
            }
        }
        all
    }
}
