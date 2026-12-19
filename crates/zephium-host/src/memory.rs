//! What the field knows of the person's own pages: what is open, their apps,
//! their bookmarks and where they have been. It is read once and looked
//! through in the window, so Return never waits for an answer.
use crate::{door::Product, owner::Owner};
use std::{collections::HashMap, sync::Arc, time::Duration};
use zephium_core::{bookmarks::*, ports::store::Store, product::*};
use zephium_store::{SqliteStore, VisitSpan};

/// Bookmarks beyond this many, newest first, are found in their own place.
const BOOKMARKS: u32 = 4000;
/// Visits beyond this many, newest first, are found in history.
const VISITS: u32 = 4000;
/// Visits to a site before its front page is offered without one of its own.
const KNOWN_SITE: f32 = 2.5;

/// Reads everything again, for this window's workspace.
#[derive(Clone, Copy)]
pub struct MemoryAsk(pub Scope);

/// One page of the person, however many ways they know it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Known {
    pub title: String,
    pub url: String,
    /// The address as it is read: no scheme, no `www.`, no closing slash.
    pub address: String,
    /// Where it is open, the last used first.
    pub open: Vec<(WorkspaceId, CardId)>,
    pub app: Option<ResourceId>,
    pub kept: bool,
    /// How often and how lately they were there.
    weight: f32,
    plain: String,
}

#[derive(Default)]
pub struct Memory {
    pages: Vec<Known>,
}
pub type Memories = Owner<MemoryAsk, Memory>;

/// A page that fits the words.
pub struct Hit<'a> {
    pub page: &'a Known,
    pub score: f32,
    /// Its address begins with what was typed, so Return may go there. A
    /// title is the page's own words and never decides that.
    pub goes: bool,
}

/// The address as it is read, for a page of the web.
pub fn address(url: &str) -> Option<String> {
    let u = url::Url::parse(url).ok()?;
    let host = u.host_str()?;
    let host = host.strip_prefix("www.").unwrap_or(host);
    let port = u.port().map(|p| format!(":{p}")).unwrap_or_default();
    let path = u.path().trim_end_matches('/');
    let query = u.query().map(|q| format!("?{q}")).unwrap_or_default();
    Some(format!("{host}{port}{path}{query}"))
}

/// How well a name and an address fit every one of the words; nothing when
/// one of them is in neither.
pub fn fits(words: &str, name: &str, address: &str) -> Option<f32> {
    let host = address.split(['/', '?']).next().unwrap_or_default();
    let mut least = f32::MAX;
    for word in words.split_whitespace() {
        let starts = |text: &str| {
            text.split(|c: char| !c.is_alphanumeric())
                .any(|w| w.starts_with(word))
        };
        let fit = if host.starts_with(word) {
            90.
        } else if starts(host) {
            80.
        } else if starts(name) {
            70.
        } else if address.contains(word) {
            35.
        } else if word.len() > 2 && name.contains(word) {
            25.
        } else {
            return None;
        };
        least = least.min(fit);
    }
    let whole = name.starts_with(words);
    (least < f32::MAX).then_some(least + if whole { 12. } else { 0. })
}

impl Memory {
    /// `rows` as the store gives them: what is open last used first, visits
    /// newest first.
    pub fn new(rows: Vec<FieldEntry>, kept: Vec<BookmarkEntry>) -> Self {
        let mut pages: Vec<Known> = Vec::new();
        let mut at: HashMap<String, usize> = HashMap::new();
        let mut page = |url: &str, title: &str| -> Option<usize> {
            if !zephium_core::navigation::is_allowed_str(url) {
                return None;
            }
            let address = address(url)?;
            let i = *at.entry(address.clone()).or_insert_with(|| {
                pages.push(Known {
                    url: url.to_owned(),
                    address: address.clone(),
                    ..Default::default()
                });
                pages.len() - 1
            });
            Some(i).inspect(|&i| {
                if pages[i].title.is_empty() {
                    pages[i].title = title.trim().to_owned();
                }
            })
        };
        // What was found first, and what to note on it.
        enum Note {
            Open(WorkspaceId, CardId),
            App(ResourceId),
            Kept,
            Visit(f32),
        }
        let mut notes = Vec::new();
        let mut sites: HashMap<String, f32> = HashMap::new();
        let mut visits = 0.;
        for row in rows {
            let note = match row.target {
                FieldTarget::App(id) => Note::App(id),
                FieldTarget::Card(_, workspace, card) => Note::Open(workspace, card),
                FieldTarget::History => {
                    visits += 1.;
                    Note::Visit(1. / (1. + visits / 400.))
                }
                FieldTarget::Workspace(..) => continue,
            };
            let Some(i) = page(&row.address, &row.title) else {
                continue;
            };
            if let Note::Visit(weight) = note
                && let Some(origin) = origin(&row.address)
            {
                *sites.entry(origin).or_default() += weight;
            }
            notes.push((i, note));
        }
        for entry in kept {
            if let Some(url) = &entry.url
                && let Some(i) = page(url, &entry.title)
            {
                notes.push((i, Note::Kept));
            }
        }
        for (origin, weight) in sites {
            // Someone who is often on a site goes to its front page, even
            // when every visit was somewhere inside it.
            if weight >= KNOWN_SITE
                && let Some(i) = page(&origin, "")
            {
                notes.push((i, Note::Visit(weight)));
            }
        }
        for (i, note) in notes {
            let page = &mut pages[i];
            match note {
                Note::Open(workspace, card) => page.open.push((workspace, card)),
                Note::App(id) => page.app = Some(id),
                Note::Kept => page.kept = true,
                Note::Visit(weight) => page.weight += weight,
            }
        }
        for page in &mut pages {
            if page.title.is_empty() {
                page.title = page.address.clone();
            }
            page.plain = page.title.to_lowercase();
        }
        Self { pages }
    }

    /// The pages that fit the words, best first.
    pub fn find(&self, words: &str, many: usize) -> Vec<Hit<'_>> {
        let words = words.trim().to_lowercase();
        let typed = words
            .trim_start_matches("https://")
            .trim_start_matches("http://")
            .trim_start_matches("www.");
        if typed.is_empty() {
            return Vec::new();
        }
        let one = !typed.contains(char::is_whitespace);
        let destination = zephium_search::known_site(&words);
        let mut hits: Vec<Hit> = self
            .pages
            .iter()
            .filter_map(|page| {
                let begins = one && page.address.to_lowercase().starts_with(typed);
                let fit = fits(typed, &page.plain, &page.address.to_lowercase())
                    .or_else(|| begins.then_some(90.))?;
                let front = !page.address.contains(['/', '?']);
                let used = (1. + page.weight).log2() * 7.;
                let known = if !page.open.is_empty() {
                    22.
                } else if page.app.is_some() {
                    20.
                } else if page.kept {
                    12.
                } else {
                    0.
                };
                let goes = match &destination {
                    Some((_, home)) => {
                        (front || page.app.is_some())
                            && url::Url::parse(&page.url)
                                .is_ok_and(|url| zephium_search::matches_site(&url, home))
                    }
                    None => begins && (known > 0. || page.weight >= KNOWN_SITE),
                };
                // The front of a site before the pages inside it.
                let front = if begins && front { 25. } else { 0. };
                Some(Hit {
                    page,
                    score: fit + known + used.min(45.) + front,
                    goes,
                })
            })
            .collect();
        hits.sort_by(|a, b| {
            b.score
                .total_cmp(&a.score)
                .then_with(|| a.page.address.len().cmp(&b.page.address.len()))
                .then_with(|| a.page.address.cmp(&b.page.address))
        });
        hits.truncate(many);
        hits
    }

    /// The page at this very address.
    pub fn at(&self, url: &str) -> Option<&Known> {
        let address = address(url)?;
        self.pages.iter().find(|page| page.address == address)
    }
}

fn origin(url: &str) -> Option<String> {
    let origin = url::Url::parse(url).ok()?.origin();
    origin
        .is_tuple()
        .then(|| origin.ascii_serialization() + "/")
}

/// Where the person has been, newest first.
fn visits(store: &SqliteStore, profile: ProfileId) -> Vec<FieldEntry> {
    let span = VisitSpan {
        query: String::new(),
        start: i64::MIN,
        end: i64::MAX,
        before: None,
        limit: VISITS,
    };
    let visits = store.visits_by_time(profile, span).unwrap_or_default();
    let entry = |v: zephium_core::ports::store::HistoryVisit| FieldEntry {
        title: v.title,
        address: v.url,
        target: FieldTarget::History,
    };
    visits.into_iter().map(entry).collect()
}

pub(crate) fn new(store: Arc<SqliteStore>, product: Product) -> Memories {
    Owner::new(Memory::default(), move |MemoryAsk(scope), _| {
        const READ: &str = "Couldn’t read what you have open.";
        let rows = tokio::runtime::Handle::current().block_on(async {
            tokio::time::timeout(Duration::from_secs(4), product.read(scope, Query::Field)).await
        });
        let Ok(Ok(View::Field(mut rows))) = rows else {
            return Err(READ);
        };
        // The workspaces' own rows hold no history; its store does. Without
        // it or the bookmarks the rest is still worth having.
        rows.retain(|row| row.target != FieldTarget::History);
        rows.extend(visits(&store, scope.profile));
        let kept =
            match store.bookmarks(scope.profile, BookmarkRequest::Recent { limit: BOOKMARKS }) {
                BookmarkReply::Entries(rows) => rows,
                _ => Vec::new(),
            };
        Ok(Memory::new(rows, kept))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn visit(url: &str, title: &str) -> FieldEntry {
        FieldEntry {
            title: title.into(),
            address: url.into(),
            target: FieldTarget::History,
        }
    }

    fn first<'a>(memory: &'a Memory, words: &str) -> Hit<'a> {
        memory.find(words, 5).into_iter().next().expect(words)
    }

    #[test]
    fn a_site_is_found_by_its_beginning_and_a_title_never_takes_its_place() {
        let mut rows: Vec<_> = (0..6)
            .map(|n| visit(&format!("https://www.video.example/watch?v={n}"), "A film"))
            .collect();
        rows.push(visit("https://bad.example/", "video.example sign in"));
        let memory = Memory::new(rows, Vec::new());
        let hit = first(&memory, "vid");
        assert_eq!(hit.page.url, "https://www.video.example/");
        assert!(hit.goes);
        let named = memory.find("video", 9);
        let bad = named.iter().find(|h| h.page.url.contains("bad.example"));
        assert!(!bad.expect("found by its title").goes);
        // Once is not a habit.
        assert!(!first(&memory, "bad").goes);
    }

    #[tokio::test]
    async fn the_field_knows_where_the_person_has_been() {
        use crate::contract::{Ask, Outcome, Window};
        let (dir, temp) = crate::ProfileDirectory::throwaway().unwrap();
        let root = temp.path().to_owned();
        drop(dir);
        let profile = crate::cards::Profile::prepare(crate::ProfileDirectory::open(root).unwrap())
            .await
            .unwrap();
        let visit = zephium_core::ports::store::ImportedVisit {
            url: "https://walks.example/murals".into(),
            title: "Murals of Lisbon".into(),
            visited_at: 100,
        };
        profile
            .fixture_store()
            .import_history(profile.id(), vec![visit])
            .unwrap();
        let (window, writer) = Window::connect(&profile).await.unwrap();
        let scope = window.latest().canvas.scope;
        let asked = window.ask(Ask::Memory(MemoryAsk(scope)));
        assert!(matches!(asked.settled.await.unwrap(), Outcome::Done(_)));
        let memory = profile.memory.feed().borrow().value.clone();
        assert_eq!(first(&memory, "mur").page.title, "Murals of Lisbon");
        drop(window);
        assert!(writer.finish().await);
        assert!(profile.close().await);
    }

    #[test]
    fn one_page_is_one_row_however_it_is_known() {
        let (workspace, card) = (WorkspaceId::generate(), CardId::generate());
        let space = SpaceId::generate();
        let rows = vec![
            FieldEntry {
                title: "Plans".into(),
                address: "https://docs.example/plans/".into(),
                target: FieldTarget::Card(space, workspace, card),
            },
            visit("http://www.docs.example/plans", "Plans"),
            visit("javascript:alert(1)", "Plans"),
        ];
        let kept = BookmarkEntry {
            id: 1,
            parent: None,
            index: 0,
            url: Some("https://docs.example/plans".into()),
            title: "The plans".into(),
            added_at: 0,
        };
        let memory = Memory::new(rows, vec![kept]);
        let hits = memory.find("plans", 9);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].page.open, vec![(workspace, card)]);
        assert!(hits[0].page.kept);
        assert!(memory.at("https://docs.example/plans#two").is_some());
        assert!(memory.find("plans lisbon", 9).is_empty());
    }
}
