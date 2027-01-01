//! What a subject is known by from far away, taken from what stands in its
//! row.

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::sync::Arc;

use gpui::{Context, RenderImage, SharedString, Task, WeakEntity};
use zephium_canvas::model::rows::Row;
use zephium_canvas::model::{Id, Rect};
use zephium_core::notes::table::Table;
use zephium_core::product::{Canvas, Group, PastDay, Took, TookPlace};
use zephium_host::contract::Content;
use zephium_ui::parts::cover::{Inside, Seen};
use zephium_ui::parts::table::TableData;
use zephium_ui::sign::Sign;

use crate::media;
use crate::model::{Card, CardId, CardKind, GroupId, WorkspaceId};
use crate::shell::board::Board;
use crate::shell::note::table::data_of;
use crate::shell::search::{self, unpacked, First};
use crate::shell::{canvas_id, work, Shell};

/// So many pictures one cover has at the most, and so many places are asked
/// for them.
pub(super) const PICTURES: usize = 3;
const ASKED: usize = 8;
/// So many marks of sites stand before what came of it.
const MARKS: usize = 4;
/// So many of the things it holds say what it is about.
const HOLDS: usize = 3;
/// So many names of what was found.
const NAMES: usize = 8;

/// One subject of the canvas.
#[derive(Clone, Default)]
pub(in crate::shell) struct Subject {
    pub id: Id,
    /// Where that page or picture stands on the canvas which is large on it.
    pub from: Option<Rect>,
    /// A picture that is there already.
    pub there: Option<Seen>,
    pub name: SharedString,
    pub said: SharedString,
    pub when: SharedString,
    pub marks: Vec<Arc<RenderImage>>,
    /// How much there is of it.
    pub things: usize,
    /// What was found, where there is nothing else to be seen.
    pub names: Vec<(Option<Arc<RenderImage>>, SharedString)>,
    /// What else it holds, by its name.
    pub holds: Vec<SharedString>,
    /// What came of it in a sentence, or what the day says of it.
    pub words: Option<SharedString>,
    /// It was looked for.
    pub sought: bool,
    /// It was asked, and is its question where nothing came of it.
    pub asked: bool,
    /// How that stands: it works, it waits, or it came to nothing.
    pub state: Option<SharedString>,
    /// It stands on another canvas than this one.
    pub goes: Option<Goes>,
    asks: Vec<Asks>,
}

/// Where something of another day stands.
#[derive(Clone, Copy)]
pub(in crate::shell) enum Goes {
    Workspace(WorkspaceId),
    Row(WorkspaceId, GroupId),
}

#[derive(Clone)]
enum Asks {
    There(Seen),
    /// What was seen of a page.
    Page(String),
    Picture(CardId),
    /// The first pictures a search showed.
    Found(CardId),
    Note(CardId),
    Answer(CardId),
}

/// What had to be read for it.
#[derive(Clone, Default)]
pub(in crate::shell) struct Read {
    pub pictures: Vec<Seen>,
    pub words: Option<SharedString>,
    pub table: Option<TableData>,
    /// What it waits to hear.
    pub asks: Option<SharedString>,
}

/// What was read for the covers that are seen.
#[derive(Default)]
pub(in crate::shell) struct Reads {
    got: HashMap<Id, Read>,
    works: HashMap<Id, Task<()>>,
}

/// So many of them are kept.
pub(super) const READ: usize = 48;

impl Reads {
    /// A long way through them leaves nothing behind.
    pub fn is_full(&self) -> bool {
        self.got.len() > READ
    }

    pub fn keep(&mut self, near: impl Iterator<Item = Id>) {
        let near: HashSet<Id> = near.collect();
        self.got.retain(|id, _| near.contains(id));
        self.works.retain(|id, _| near.contains(id));
    }

    /// All of it is known already.
    pub fn knows(&mut self, id: Id, pictures: Vec<Arc<RenderImage>>) {
        let read = Read {
            pictures: pictures.into_iter().map(Seen::picture).collect(),
            ..Read::default()
        };
        self.got.insert(id, read);
    }

    /// There is something better to be seen of it now.
    pub fn again(&mut self, id: Id) {
        self.works.remove(&id);
    }

    pub fn get(&self, id: Id) -> Option<&Read> {
        self.got.get(&id)
    }

    /// Reads for whoever shows it, once.
    pub fn read<T: 'static>(
        of: &mut T,
        own: fn(&mut T) -> &mut Self,
        shell: &WeakEntity<Shell>,
        subject: Subject,
        side: u32,
        cx: &mut Context<T>,
    ) {
        let id = subject.id;
        if own(of).works.contains_key(&id) {
            return;
        }
        let shell = shell.clone();
        let works = cx.spawn(async move |this, cx| {
            let read = shell.update(cx, |s, cx| s.read_subject(&subject, side, cx));
            let Ok(read) = read else { return };
            let read = read.await;
            let _ = this.update(cx, |this, cx| {
                own(this).got.insert(id, read);
                cx.notify();
            });
        });
        own(of).works.insert(id, works);
    }

    /// What one sees of it, and what is said under that. A question that
    /// waits comes before everything that was said.
    pub fn inside(&self, subject: &Subject) -> (Inside, SharedString) {
        let read = self.got.get(&subject.id);
        let asks = read.and_then(|read| read.asks.clone());
        let words = read.and_then(|read| read.words.clone());
        let words = words.or_else(|| subject.words.clone());
        let pictures = match read {
            Some(read) => read.pictures.clone(),
            None => subject.there.clone().into_iter().collect(),
        };
        if !pictures.is_empty() {
            let first = |words: SharedString| -> SharedString {
                words.lines().next().unwrap_or_default().to_owned().into()
            };
            let said = asks.or_else(|| subject.state.clone());
            let said = said.or_else(|| words.map(first));
            return (
                Inside::Pictures(pictures),
                said.unwrap_or_else(|| subject.said.clone()),
            );
        }
        let state = subject.state.clone();
        let table = read.and_then(|read| read.table.clone());
        if let Some(table) = table.filter(|_| asks.is_none()) {
            return (
                Inside::Table(table),
                state.unwrap_or_else(|| "A table".into()),
            );
        }
        let inside = match (asks.or(words), read) {
            (Some(words), _) => Inside::Words(words),
            // What was asked says more than that nothing came of it.
            (None, _) if subject.asked => Inside::Words(subject.name.clone()),
            (None, Some(_)) if subject.names.iter().any(|(_, n)| *n != subject.name) => {
                Inside::Names(subject.names.clone())
            }
            // Only a page nobody has seen yet goes by a sign.
            (None, Some(_)) => match subject.marks.first() {
                Some(mark) => Inside::Mark(Some(mark.clone())),
                None if subject.sought => Inside::Bare(Sign::Search),
                None if subject.is_page() => Inside::Mark(None),
                None => Inside::Words(subject.name.clone()),
            },
            (None, None) => Inside::Waits,
        };
        (inside, state.unwrap_or_else(|| subject.said.clone()))
    }
}

impl Subject {
    /// Its name stands under it already, and its site is all there is of it.
    fn is_page(&self) -> bool {
        self.asks.iter().any(|asks| matches!(asks, Asks::Page(_)))
    }
}

impl Shell {
    /// Every subject of this canvas, in the order they stand.
    pub(in crate::shell) fn subjects(&self, cx: &gpui::App) -> Vec<Subject> {
        let rows = self.rows.order.iter();
        rows.filter_map(|row| self.cover_of(row, cx)).collect()
    }

    pub(in crate::shell) fn cards_in(&self, row: &Row) -> Vec<&Card> {
        let things = row.things.iter().map(|thing| CardId::from(thing.id));
        let cards = things.filter_map(|id| self.card(id).or_else(|| self.run_cards().get(&id)));
        cards.collect()
    }

    /// What a subject is called: the name it was given, what was looked for,
    /// or what it began with.
    pub(in crate::shell) fn row_called(&self, row: &Row, cx: &gpui::App) -> Option<SharedString> {
        let cards = self.cards_in(row);
        let group = cards.first().map(|card| card.group);
        let groups = self.store.state.canvas.groups.iter();
        let mut named = groups.filter(|g| Some(g.id) == group);
        let named = named.find_map(|g| {
            let name = g.name.trim();
            (!name.is_empty() && name != "Group").then(|| SharedString::from(name.to_owned()))
        });
        let asked = || {
            let mut cards = cards.iter();
            let search = cards.find(|card| matches!(card.kind, CardKind::Search(_)))?;
            Some(self.search_name(search, cx))
        };
        let first = || Some(self.thing_called(cards.first()?, cx));
        named.or_else(asked).or_else(first)
    }

    /// What stands large on the cover of a row: the last picture somebody took
    /// of it, or else the last page.
    pub(in crate::shell) fn cover_lead(&self, row: &Row) -> Option<Id> {
        let cards = self.cards_in(row);
        let last = |is: fn(&CardKind) -> bool| cards.iter().rfind(|card| is(&card.kind));
        let picture = last(|kind| matches!(kind, CardKind::Image(_) | CardKind::Piece(_)));
        let lead = picture.or_else(|| last(|kind| matches!(kind, CardKind::Page(_))));
        lead.map(|card| canvas_id(card.id))
    }

    pub(in crate::shell) fn cover_of(&self, row: &Row, cx: &gpui::App) -> Option<Subject> {
        let cards = self.cards_in(row);
        let newest = cards.iter().map(|card| card.id).max_by_key(|id| id.bytes());
        let of = |is: fn(&CardKind) -> bool| cards.iter().filter(move |card| is(&card.kind));
        let pages = of(|kind| matches!(kind, CardKind::Page(_)));
        let searches = of(|kind| matches!(kind, CardKind::Search(_)));
        let notes = of(|kind| matches!(kind, CardKind::Note(_)));
        let pictures = of(|kind| matches!(kind, CardKind::Image(_) | CardKind::Piece(_)));
        let runs = cards.iter().filter_map(|card| match card.kind {
            CardKind::AgentSession(run) | CardKind::Answer(run) => self.job_of(run),
            _ => None,
        });
        let run = runs.last();

        let name = self.row_called(row, cx)?;

        // The picture somebody took, what they opened, and what they found.
        // What came last says most, and one goes on with it.
        let mut asks = Vec::new();
        let board = self.board.borrow();
        for card in pictures.clone().rev().chain(pages.clone().rev()) {
            let is_page = matches!(card.kind, CardKind::Page(_));
            asks.extend(match (board.media.plain_picture(card.id), is_page) {
                (Some(picture), true) => Some(Asks::There(Seen::page(picture))),
                (Some(picture), false) => Some(Asks::There(Seen::picture(picture))),
                (None, true) => self
                    .store
                    .address(card.id)
                    .map(|url| Asks::Page(url.to_owned())),
                (None, false) => Some(Asks::Picture(card.id)),
            });
        }
        let found = searches
            .clone()
            .filter_map(|card| self.store.subject(card.id));
        let found: Vec<_> = found.flat_map(|subject| subject.hits()).collect();
        for card in searches.clone() {
            asks.push(Asks::Found(card.id));
        }
        let address = |hit: &&zephium_search::Hit| hit.first.item.url.to_string();
        asks.extend(found.iter().take(ASKED).map(|hit| Asks::Page(address(hit))));
        asks.truncate(ASKED);
        let lead = self.cover_lead(row);
        let from = lead.and_then(|id| self.rows.laid.things.get(&id).copied());
        let there = asks.first().and_then(|asks| match asks {
            Asks::There(picture) => Some(picture.clone()),
            _ => None,
        });
        asks.extend(notes.clone().next_back().map(|card| Asks::Note(card.id)));
        let is_run =
            |kind: &CardKind| matches!(kind, CardKind::AgentSession(_) | CardKind::Answer(_));
        let answers = cards.iter().rfind(|card| is_run(&card.kind));
        asks.extend(answers.map(|card| Asks::Answer(card.id)));

        // Whose it is.
        let own = pages.clone().filter_map(|card| self.store.address(card.id));
        let sites = own.filter_map(media::site);
        let sites = sites.chain(
            found
                .iter()
                .filter_map(|hit| media::site(hit.first.item.home()?.as_str())),
        );
        let marks = marks_of(sites, &board);
        let names = found.iter().take(NAMES).map(|hit| {
            let item = &hit.first.item;
            let site = item.home().and_then(|home| media::site(home.as_str()));
            let mark = site.and_then(|site| board.site_icon(&site));
            (mark, SharedString::from(item.title.clone()))
        });

        let count = |n: usize, one: &str, many: &str| match n {
            0 => None,
            1 => Some(one.to_owned()),
            n => Some(format!("{n} {many}")),
        };
        // The signs of its sites say where it is from. One name does where
        // none of them has a sign.
        let named = || {
            let mut addresses = pages.clone().filter_map(|card| self.store.address(card.id));
            let own = addresses.find_map(media::site_name);
            let hit = || found.first().map(|hit| hit.first.item.site.name.clone());
            own.or_else(hit).filter(|name| !name.is_empty())
        };
        let runs = cards.iter().filter(|card| is_run(&card.kind)).count();
        let asked = runs > 0;
        let parts = [
            named().filter(|_| marks.is_empty()),
            count(notes.count(), "A note", "notes"),
            count(pictures.count(), "A picture", "pictures"),
            count(runs, "An answer", "answers"),
        ];
        let said = parts.into_iter().flatten().collect::<Vec<_>>().join(", ");
        let state = run.as_ref().and_then(|job| match job.at {
            work::At::Asks => Some("Asks you".into()),
            work::At::Working => Some("At work".into()),
            work::At::Failed => Some(work::FAILED.into()),
            _ => None,
        });
        let words = run.filter(|job| state.is_none() && !job.line.is_empty());
        let words = words.map(|job| job.line);
        // Three of them say what it was about.
        let titles = cards.iter().filter(|card| !is_run(&card.kind));
        let titles = titles.map(|card| self.card_row(card).name);
        let mut holds: Vec<SharedString> = Vec::new();
        for title in titles.filter(|title| !title.is_empty() && *title != name) {
            if holds.len() < HOLDS && !holds.contains(&title) {
                holds.push(title);
            }
        }
        Some(Subject {
            id: row.id,
            holds,
            from,
            there,
            name,
            said: said.into(),
            when: newest.map(search::made_when).unwrap_or_default(),
            marks,
            things: cards.len(),
            names: names.collect(),
            words,
            sought: searches.clone().next().is_some(),
            asked,
            state,
            goes: None,
            asks,
        })
    }

    /// The same for something that took a good part of another day, from what
    /// the day itself says of it.
    pub(super) fn took(&self, day: &PastDay, took: &Took) -> Option<Subject> {
        let (id, goes, of) = match took.of {
            TookPlace::Workspace(id) => {
                let mut rows = self.store.state.places.active.iter();
                let row = rows.find(|row| row.id == id)?;
                (id.bytes(), Goes::Workspace(id), Some(row))
            }
            TookPlace::Row(row) => (row.bytes(), Goes::Row(day.workspace, row), None),
        };
        let page = took.page.clone();
        let page = page.or_else(|| of.and_then(|row| row.page.clone()));
        let mark = page.as_deref().and_then(media::site);
        let mark = mark.and_then(|site| self.board.borrow().site_icon(&site));
        let mut asks: Vec<_> = page.iter().cloned().map(Asks::Page).collect();
        asks.extend(took.began.map(Asks::Found));
        let name = SharedString::from(took.name.clone());
        let pages = of.map(|row| row.pages.iter().take(2).map(|p| &**p).collect::<Vec<_>>());
        let said = pages.map(|pages| pages.join(", "));
        let said = said.or_else(|| Some(plain_words(took.said.as_deref()?.lines()).to_string()));
        let said = said.or_else(|| page.as_deref().and_then(media::site_name));
        let said = SharedString::from(said.unwrap_or_default());
        Some(Subject {
            id: Id::from_be_bytes(id),
            words: (page.is_none() && !said.is_empty()).then(|| said.clone()),
            said: said.lines().next().unwrap_or_default().to_owned().into(),
            marks: mark.clone().into_iter().collect(),
            things: took.things as usize,
            names: vec![(mark, name.clone())],
            name,
            goes: Some(goes),
            asks,
            ..Subject::default()
        })
    }

    /// What one thing is called by itself.
    pub(super) fn thing_called(&self, card: &Card, cx: &gpui::App) -> SharedString {
        let job = match card.kind {
            CardKind::Search(_) => return self.search_name(card, cx),
            CardKind::AgentSession(run) | CardKind::Answer(run) => self.job_of(run),
            _ => None,
        };
        job.map_or_else(|| self.card_row(card).name, |job| job.title)
    }

    fn search_name(&self, card: &Card, cx: &gpui::App) -> SharedString {
        let there = self.search_of(card.id, cx);
        let there = there.and_then(|layer| layer.read(cx).called());
        there.unwrap_or_else(|| zephium_search::search_name(&self.card_row(card).name, "").into())
    }

    /// Reads what a cover shows: as many pictures as it has room for, as large
    /// as they are drawn.
    pub(super) fn read_subject(
        &self,
        subject: &Subject,
        side: u32,
        cx: &Context<Self>,
    ) -> impl Future<Output = Read> + 'static + use<> {
        type Work = std::pin::Pin<Box<dyn Future<Output = Vec<Got>>>>;
        let link = &self.store.link;
        let pages = cx.background_executor().clone();
        let works: Vec<Work> = (subject.asks.iter().cloned())
            .map(|asks| -> Work {
                match asks {
                    Asks::There(picture) => Box::pin(async move { vec![Got::Picture(picture)] }),
                    Asks::Page(url) => {
                        let read = link.page_picture(url, side);
                        let pages = pages.clone();
                        Box::pin(async move {
                            let Some(picture) = read.await else {
                                return Vec::new();
                            };
                            let draws = pages.spawn(async move {
                                (!media::blank(&picture)).then(|| media::render(picture))
                            });
                            let drawn = draws.await.map(|p| Got::Picture(Seen::page(Arc::new(p))));
                            drawn.into_iter().collect()
                        })
                    }
                    Asks::Picture(card) => {
                        let read = link.content(card);
                        let pages = pages.clone();
                        Box::pin(async move {
                            let Ok(Content::Media(bytes)) = read.await else {
                                return Vec::new();
                            };
                            let draws = pages.spawn(async move { media::decode(&bytes, side) });
                            let drawn = draws
                                .await
                                .map(|p| Got::Picture(Seen::picture(Arc::new(p))));
                            drawn.into_iter().collect()
                        })
                    }
                    Asks::Found(card) => {
                        let there = self.layer_of(card, cx);
                        let there = there.map(|layer| layer.read(cx).covers(PICTURES));
                        let there = there.filter(|all| !all.is_empty());
                        let known = there.is_some();
                        let kept = match there {
                            Some(all) => First::Drawn(all),
                            None => self.found.first(card, PICTURES),
                        };
                        let pages = pages.clone();
                        // After the app was closed, only the first are left.
                        let first = !known && self.found.back(card).is_none();
                        let first = first.then(|| link.found_pictures(card));
                        Box::pin(async move {
                            let first = match first {
                                Some(first) => first.await,
                                None => Vec::new(),
                            };
                            let draws = pages.spawn(async move {
                                let first = first.into_iter().take(PICTURES);
                                let first = first.map(|(.., picture)| media::render(picture));
                                let first: Vec<_> = first.map(Arc::new).collect();
                                unpacked(kept, side).into_iter().chain(first).collect()
                            });
                            let all: Vec<_> = draws.await;
                            all.into_iter()
                                .map(|picture| Got::Picture(Seen::picture(picture)))
                                .collect()
                        })
                    }
                    Asks::Note(card) => {
                        let read = link.content(card);
                        Box::pin(async move {
                            match read.await {
                                Ok(Content::Note(text)) => vec![match first_lines(&text) {
                                    Some(table) => Got::Table(table),
                                    None => Got::Words(first_words(&text)),
                                }],
                                _ => Vec::new(),
                            }
                        })
                    }
                    Asks::Answer(card) => {
                        let read = link.content(card);
                        Box::pin(async move {
                            match read.await {
                                Ok(Content::Run(says)) => {
                                    let came = says.came.as_deref().map(str::lines);
                                    let came = came.map(|all| Got::Words(plain_words(all)));
                                    let asks = says.asks.map(|asks| Got::Asks(asks.into()));
                                    asks.or(came).into_iter().collect()
                                }
                                _ => Vec::new(),
                            }
                        })
                    }
                }
            })
            .collect();
        async move {
            let mut out = Read::default();
            for work in works {
                for got in work.await {
                    match got {
                        Got::Picture(picture) if out.pictures.len() < PICTURES => {
                            out.pictures.push(picture)
                        }
                        Got::Words(words) if !words.is_empty() => out.words = Some(words),
                        Got::Asks(asks) => out.asks = Some(asks),
                        Got::Table(table) => out.table = Some(table),
                        _ => {}
                    }
                }
            }
            out
        }
    }
}

/// The site without the language or the small screen its address is for:
/// `en.m.wikipedia.org` is `wikipedia.org`, and `docs.google.com` stays.
fn whose(site: &str) -> &str {
    let domain = zephium_core::item::domain_of(site).unwrap_or(site);
    let before = site.strip_suffix(domain).unwrap_or_default();
    let mut labels = before.split('.').filter(|label| !label.is_empty());
    if labels.all(|label| label.len() <= 2) {
        domain
    } else {
        site
    }
}

/// The signs of what it came from, each once.
fn marks_of(sites: impl Iterator<Item = String>, board: &Board) -> Vec<Arc<RenderImage>> {
    let mut known = HashSet::new();
    let mut marks: Vec<Arc<RenderImage>> = Vec::new();
    for site in sites {
        let called = whose(&site).to_owned();
        let Some(mark) = board.site_icon(&site).filter(|_| !known.contains(&called)) else {
            continue;
        };
        known.insert(called);
        let same =
            |known: &Arc<RenderImage>| known.id == mark.id || known.as_bytes(0) == mark.as_bytes(0);
        if !marks.iter().any(same) {
            marks.push(mark);
        }
        if marks.len() == MARKS {
            break;
        }
    }
    marks
}

/// A subject as it was on another day, known by what is still kept of it.
pub(super) fn past_subject(
    row: GroupId,
    named: Option<&Group>,
    cards: &[&Card],
    was: &Canvas,
    board: &Board,
) -> Option<Subject> {
    let of = |is: fn(&CardKind) -> bool| cards.iter().filter(move |card| is(&card.kind));
    let title = |card: &&&Card| {
        let title = card.title.trim();
        (!title.is_empty()).then(|| SharedString::from(title.to_owned()))
    };
    let named = named.map(|group| group.name.trim());
    let named = named.filter(|name| !name.is_empty() && *name != "Group");
    let named = named.map(|name| SharedString::from(name.to_owned()));
    let first = named.or_else(|| cards.iter().find_map(|card| title(&card)));
    let newest = cards
        .iter()
        .map(|card| card.id)
        .max_by_key(|id| id.bytes())?;

    let url = |card: &&&Card| was.pages.get(&card.id).map(|page| page.url.clone());
    let pages: Vec<String> = of(|kind| matches!(kind, CardKind::Page(_)))
        .filter_map(|card| url(&card))
        .collect();
    let pictures = of(|kind| matches!(kind, CardKind::Image(_) | CardKind::Piece(_)));
    let mut asks: Vec<_> = pictures.rev().map(|card| Asks::Picture(card.id)).collect();
    asks.extend(pages.iter().rev().cloned().map(Asks::Page));
    let searches = of(|kind| matches!(kind, CardKind::Search(_)));
    asks.extend(searches.map(|card| Asks::Found(card.id)));
    asks.truncate(ASKED);
    let mut notes = of(|kind| matches!(kind, CardKind::Note(_)));
    asks.extend(notes.next_back().map(|card| Asks::Note(card.id)));
    let is_run = |kind: &CardKind| matches!(kind, CardKind::AgentSession(_) | CardKind::Answer(_));
    let answers = of(is_run).next_back();
    asks.extend(answers.map(|card| Asks::Answer(card.id)));

    let marks = marks_of(pages.iter().filter_map(|url| media::site(url)), board);
    let site = pages.iter().find_map(|url| media::site_name(url));
    let name = first.or_else(|| site.clone().map(SharedString::from))?;
    Some(Subject {
        id: Id::from_be_bytes(row.bytes()),
        said: site.filter(|_| marks.is_empty()).unwrap_or_default().into(),
        when: search::made_when(newest),
        marks,
        things: cards.len(),
        names: cards
            .iter()
            .filter_map(|card| Some((None, title(&card)?)))
            .take(NAMES)
            .collect(),
        asked: answers.is_some(),
        sought: of(|kind| matches!(kind, CardKind::Search(_))).count() > 0,
        name,
        asks,
        ..Subject::default()
    })
}

enum Got {
    Picture(Seen),
    Words(SharedString),
    Asks(SharedString),
    Table(TableData),
}

/// As much of a table as a cover has room for.
fn first_lines(text: &str) -> Option<TableData> {
    let mut table = data_of(&Table::whole(text)?);
    table.columns.truncate(6);
    table.rows.truncate(8);
    for row in &mut table.rows {
        row.truncate(6);
    }
    Some(table)
}

/// The first thing a note says after its name.
pub(in crate::shell) fn first_line_of(text: &str) -> Option<SharedString> {
    let words = Table::whole(text).is_none().then(|| first_words(text))?;
    let line = words.lines().next()?.to_owned();
    Some(line.into())
}

/// What a note says after its name.
fn first_words(text: &str) -> SharedString {
    let lines = text.lines().filter(|line| !line.trim().is_empty());
    plain_words(lines.skip(1))
}

/// The beginning of a text without the signs it is written with.
pub(in crate::shell) fn plain_words<'a>(lines: impl Iterator<Item = &'a str>) -> SharedString {
    let lines = lines.map(str::trim).filter(|line| !line.is_empty());
    let plain = lines.filter_map(|line| {
        if line.starts_with("![") || line.starts_with("---") || line.starts_with("```") {
            return None;
        }
        let line = line.trim_start_matches(['#', '>', '*', '-', '+', ' ']);
        let line = line
            .strip_prefix("[ ] ")
            .or_else(|| line.strip_prefix("[x] "))
            .unwrap_or(line);
        Some(line.replace("**", "").replace("__", "").replace('`', ""))
    });
    let mut out = String::new();
    for line in plain.take(12) {
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(&line);
        if out.len() > 400 {
            break;
        }
    }
    out.into()
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_note_is_told_without_its_signs() {
        let note =
            "# Shot list\n\n- [ ] **Hands** at the wheel\n![x](data:image/png;base64,A)\n> dusk";
        assert_eq!(
            super::first_words(note).as_ref(),
            "Hands at the wheel\ndusk"
        );
        assert_eq!(super::first_words("Only a name").as_ref(), "");
        let first = super::first_line_of(note);
        assert_eq!(first.as_deref(), Some("Hands at the wheel"));
        assert_eq!(super::first_line_of("Only a name"), None);
    }

    #[test]
    fn a_site_is_the_same_in_every_language() {
        for (site, whose) in [
            ("en.wikipedia.org", "wikipedia.org"),
            ("pl.m.wikipedia.org", "wikipedia.org"),
            ("docs.google.com", "docs.google.com"),
            ("gov.pl", "gov.pl"),
            ("localhost", "localhost"),
        ] {
            assert_eq!(super::whose(site), whose);
        }
    }
}
