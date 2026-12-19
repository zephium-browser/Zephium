use crate::door::Product;
use crate::owner::{Feed, Line, Owner, Receipt, Result};
use std::sync::{
    atomic::{AtomicI64, Ordering},
    Arc,
};
use zephium_core::{
    ports::{
        engine::Partition,
        store::{HistoryVisit, ImportedVisit, Store},
    },
    product::*,
};
use zephium_store::{SqliteStore, VisitEdit, VisitSpan};

#[derive(Default, Clone)]
pub struct HistoryPage {
    pub query: String,
    /// Newest first, by when they happened.
    pub visits: Arc<[HistoryVisit]>,
    pub more: bool,
    pub removed: u32,
    /// How many of them `Restore` can bring back.
    pub kept: u32,
    pub imported: Option<u32>,
    pub loaded: bool,
}
#[derive(Clone)]
pub enum HistoryAsk {
    Search(String),
    /// The next visits after those read so far.
    More,
    /// Every visit of one page between two moments, Unix seconds, end
    /// exclusive.
    RemovePage {
        url: String,
        start: i64,
        end: i64,
    },
    ForgetSite(String),
    /// Unix seconds, end exclusive.
    Range {
        start: i64,
        end: i64,
    },
    Clear,
    /// Brings back what was removed last.
    Restore,
    /// Visits of another browser on this computer.
    Browser {
        browser: zephium_import::Browser,
        profile: String,
    },
    Close,
}
#[derive(Clone, Default)]
pub(crate) struct Visit(Arc<AtomicI64>);
pub(crate) enum Work {
    Ask(HistoryAsk),
    Record(Scope, CardId, String, Visit),
    Title(Visit, String),
}
pub struct History(Owner<Work, HistoryPage>);
pub(crate) struct HistoryLine(Line<Work>);
impl HistoryLine {
    pub fn ask(&self, ask: HistoryAsk) -> Result<Receipt> {
        self.0.ask(Work::Ask(ask))
    }
}
const WRITE: &str = "Couldn’t save the change to history.";
const READ: &str = "Couldn’t refresh history. Try again.";
const CHOOSE: &str = "Choose a visit, a site or a valid time range.";
const PAGE: usize = 100;
/// A list no one scrolls past, and the most one removal keeps to bring back.
const MOST: usize = 5000;
impl History {
    pub(crate) fn line(&self) -> HistoryLine {
        HistoryLine(self.0.line())
    }
    pub fn feed(&self) -> Feed<HistoryPage> {
        self.0.feed()
    }
    pub fn ask(&self, ask: HistoryAsk) -> Result<Receipt> {
        self.0.ask(Work::Ask(ask))
    }
    pub(crate) async fn drain(self) -> bool {
        self.0.drain().await
    }
    pub(crate) fn record(&self, scope: Scope, card: CardId, url: String) -> Result<Visit> {
        let visit = Visit::default();
        self.0.ask(Work::Record(scope, card, url, visit.clone()))?;
        Ok(visit)
    }
    pub(crate) fn title(&self, visit: Visit, title: String) -> Result<Receipt> {
        self.0.ask(Work::Title(visit, title))
    }
    pub(crate) fn new(
        store: Arc<SqliteStore>,
        partition: Partition,
        product: Product,
        zoom: std::sync::Weak<crate::page_tools::Zoom>,
    ) -> Self {
        // Only what the last removal took, and only until the next one.
        let mut taken: Vec<ImportedVisit> = Vec::new();
        Self(Owner::new(HistoryPage::default(), move |work, old| {
            if matches!(partition, Partition::Ephemeral(_)) {
                return Err("Private pages don’t keep history.");
            }
            let id = partition.profile();
            let read = |query: &str, start, end, before, limit: usize| {
                store
                    .visits_by_time(
                        id,
                        VisitSpan {
                            query: query.to_owned(),
                            start,
                            end,
                            before,
                            limit: limit as u32,
                        },
                    )
                    .map_err(|_| READ)
            };
            let reload_zoom = matches!(
                work,
                Work::Ask(HistoryAsk::Clear | HistoryAsk::ForgetSite(_) | HistoryAsk::Range { .. })
            );
            let mut page = old.clone();
            page.removed = 0;
            page.imported = None;
            // How many to show again after a change.
            let mut wanted = page.visits.len().max(PAGE);
            match work {
                Work::Record(scope, card, url, visit) => {
                    if scope.profile != id || !personal_page(&product, scope, card) {
                        return Ok(page);
                    }
                    let row = store.edit_visit(id, VisitEdit::Record(url)).ok_or(WRITE)?;
                    visit.0.store(row, Ordering::Release);
                }
                Work::Title(visit, title) => {
                    let row = visit.0.load(Ordering::Acquire);
                    if row == 0 {
                        return Ok(page);
                    }
                    store
                        .edit_visit(id, VisitEdit::Title(row, title))
                        .ok_or(WRITE)?;
                }
                Work::Ask(HistoryAsk::Search(query)) => {
                    if query.len() > 4096 {
                        return Err("Use a shorter history search.");
                    }
                    page.query = query;
                    page.loaded = true;
                    wanted = PAGE;
                }
                Work::Ask(HistoryAsk::More) => {
                    let (true, Some(last)) = (page.loaded && page.more, page.visits.last()) else {
                        return Ok(page);
                    };
                    let before = Some((last.visited_at, last.id));
                    let mut next = read(&page.query, i64::MIN, i64::MAX, before, PAGE + 1)?;
                    page.more = next.len() > PAGE && page.visits.len() + PAGE < MOST;
                    next.truncate(PAGE);
                    page.visits = page.visits.iter().cloned().chain(next).collect();
                    return Ok(page);
                }
                Work::Ask(HistoryAsk::Close) => {
                    taken.clear();
                    return Ok(HistoryPage::default());
                }
                Work::Ask(HistoryAsk::Clear) => {
                    taken.clear();
                    page.kept = 0;
                    page.removed = store.clear_history_checked(id, None).ok_or(WRITE)?
                }
                Work::Ask(HistoryAsk::Restore) => {
                    if taken.is_empty() {
                        return Err("There’s nothing to bring back.");
                    }
                    store.import_history(id, taken.clone()).ok_or(WRITE)?;
                    taken.clear();
                    page.kept = 0;
                }
                Work::Ask(HistoryAsk::Browser { browser, profile }) => {
                    let now = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map_err(|_| "Check the system clock.")?
                        .as_secs() as i64;
                    let visits = zephium_import::history(
                        &crate::bookmarks::locations()?,
                        browser,
                        &profile,
                        now,
                    )
                    .map_err(crate::bookmarks::unread)?;
                    page.imported = Some(store.import_history(id, visits).ok_or(WRITE)?);
                }
                Work::Ask(HistoryAsk::RemovePage { url, start, end }) => {
                    if start < 0 || start >= end {
                        return Err(CHOOSE);
                    }
                    let mut gone = read("", start, end, None, MOST + 1)?;
                    if gone.len() > MOST {
                        return Err("Too many visits on one day. Clear the day instead.");
                    }
                    gone.retain(|v| v.url == url);
                    taken.clear();
                    page.kept = 0;
                    for visit in gone {
                        let edit = VisitEdit::Remove(visit.id);
                        if store.edit_visit(id, edit).ok_or(WRITE)? > 0 {
                            page.removed += 1;
                            page.kept += 1;
                            taken.push(brought_back(visit));
                        }
                    }
                }
                Work::Ask(ask) => {
                    let (edit, gone) = match ask {
                        HistoryAsk::ForgetSite(site)
                            if zephium_core::browsing_data::is_site_name(&site) =>
                        {
                            let mut gone = read(&site, i64::MIN, i64::MAX, None, MOST + 1)?;
                            gone.retain(|v| {
                                url::Url::parse(&v.url).is_ok_and(|url| {
                                    url.host_str().is_some_and(|host| {
                                        zephium_core::time::site_covers(&site, host)
                                    })
                                })
                            });
                            (VisitEdit::Site(site), gone)
                        }
                        HistoryAsk::Range { start, end } if start >= 0 && start < end => (
                            VisitEdit::Range { start, end },
                            read("", start, end, None, MOST + 1)?,
                        ),
                        _ => return Err(CHOOSE),
                    };
                    taken.clear();
                    page.kept = 0;
                    page.removed = store.edit_visit(id, edit).ok_or(WRITE)? as u32;
                    // Offer to bring back all of it or nothing.
                    if gone.len() == page.removed as usize && gone.len() <= MOST {
                        page.kept = page.removed;
                        taken = gone.into_iter().map(brought_back).collect();
                    }
                }
            }
            if reload_zoom && let Some(levels) = zoom.upgrade() {
                drop(levels.ask(crate::page_tools::ZoomChange::Reload)?);
            }
            if page.loaded {
                let mut visits = read(&page.query, i64::MIN, i64::MAX, None, wanted + 1)?;
                page.more = visits.len() > wanted && wanted < MOST;
                visits.truncate(wanted);
                page.visits = visits.into();
            }
            Ok(page)
        }))
    }
}

fn brought_back(v: HistoryVisit) -> ImportedVisit {
    ImportedVisit {
        url: v.url,
        title: v.title,
        visited_at: v.visited_at,
    }
}

// Engine identifiers alone cannot distinguish a person's card from a run.
// Follow the stored ancestry. Missing, cyclic or unreasonably deep chains fail closed.
fn personal_page(product: &Product, scope: Scope, mut id: CardId) -> bool {
    tokio::runtime::Handle::current().block_on(async {
        tokio::time::timeout(std::time::Duration::from_secs(2), async {
            for depth in 0..32 {
                let card = match product.read(scope, Query::Card(id)).await {
                    Ok(View::Card(Some(card))) => card,
                    Ok(View::Card(None)) if depth == 0 => {
                        return product
                            .snapshot(Scope {
                                workspace: None,
                                ..scope
                            })
                            .await
                            .is_ok_and(|s| {
                                s.home.pages.iter().any(|page| {
                                    page.open && page.view == id && !page.saved.anonymous
                                })
                            })
                    }
                    _ => return false,
                };
                if !personal_link(&card.kind, card.origin, depth) {
                    return false;
                }
                let Some(parent) = card.origin.parent() else {
                    return true;
                };
                id = parent;
            }
            false
        })
        .await
        .unwrap_or(false)
    })
}

fn personal_link(kind: &CardKind, origin: Origin, depth: usize) -> bool {
    (depth > 0 || matches!(kind, CardKind::Page(_)))
        && !matches!(origin, Origin::Agent(_))
        && !matches!(
            kind,
            CardKind::WorkflowBoard(_)
                | CardKind::AgentSession(_)
                | CardKind::Answer(_)
                | CardKind::Piece(_)
                | CardKind::Objective(_)
                | CardKind::Artifact { .. }
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn old_visits_keep_their_day_and_what_was_removed_comes_back() {
        let (dir, temp) = crate::ProfileDirectory::throwaway().unwrap();
        let root = temp.path().to_owned();
        drop(dir);
        let profile = crate::cards::Profile::prepare(crate::ProfileDirectory::open(root).unwrap())
            .await
            .unwrap();
        let history = profile.history.clone();
        let store = profile.fixture_store();
        let id = profile.id();
        let visit = |url: &str, visited_at| ImportedVisit {
            url: url.into(),
            title: String::new(),
            visited_at,
        };
        // The oldest is written last, as an import would.
        store.import_history(id, vec![visit("https://b.example/", 300)]);
        store.import_history(
            id,
            vec![
                visit("https://a.example/", 100),
                visit("https://sub.a.example/", 200),
            ],
        );
        let ask = async |ask| history.ask(ask).unwrap().await.unwrap().unwrap();
        let seen = || -> Vec<i64> {
            let page = history.feed().borrow().value.clone();
            page.visits.iter().map(|v| v.visited_at).collect()
        };
        ask(HistoryAsk::Search(String::new())).await;
        assert_eq!(seen(), [300, 200, 100]);
        ask(HistoryAsk::ForgetSite("a.example".into())).await;
        assert_eq!(seen(), [300]);
        assert_eq!(history.feed().borrow().value.kept, 2);
        ask(HistoryAsk::Restore).await;
        assert_eq!(seen(), [300, 200, 100]);
        // Only that page, and only between the two moments.
        ask(HistoryAsk::RemovePage {
            url: "https://b.example/".into(),
            start: 150,
            end: 300,
        })
        .await;
        assert_eq!(seen(), [300, 200, 100]);
        ask(HistoryAsk::RemovePage {
            url: "https://b.example/".into(),
            start: 150,
            end: 301,
        })
        .await;
        assert_eq!(seen(), [200, 100]);
        ask(HistoryAsk::Restore).await;
        assert_eq!(seen(), [300, 200, 100]);
        ask(HistoryAsk::Range {
            start: 150,
            end: 301,
        })
        .await;
        assert_eq!(seen(), [100]);
        ask(HistoryAsk::Clear).await;
        assert!(history
            .ask(HistoryAsk::Restore)
            .unwrap()
            .await
            .unwrap()
            .is_err());
        drop(history);
        assert!(profile.close().await);
    }
    use zephium_core::{profiles::ProfileKind, session::*};

    #[test]
    fn run_pages_and_their_descendants_are_private() {
        let page = CardKind::Page(ItemId::generate());
        let agent = Origin::Agent(CardId::generate());
        assert!(personal_link(&page, Origin::Field, 0));
        assert!(!personal_link(&page, agent, 0));
        assert!(!personal_link(&page, agent, 1));
        for ancestor in [
            CardKind::WorkflowBoard(ResourceId::generate()),
            CardKind::AgentSession(ResourceId::generate()),
        ] {
            assert!(!personal_link(&ancestor, Origin::Field, 1));
        }
    }

    #[test]
    fn exact_visits_titles_deletion_and_partition_boundaries() {
        let (_dir, temp) = crate::ProfileDirectory::throwaway().unwrap();
        let db = SqliteStore::open(temp.path()).unwrap();
        let id = ProfileId::generate();
        let other = ProfileId::generate();
        db.save_session(SessionState {
            profiles: [id, other]
                .into_iter()
                .map(|id| PersistedProfile {
                    id,
                    kind: ProfileKind::Named,
                    name: "Test".into(),
                })
                .collect(),
            ..Default::default()
        });
        assert!(db.flush());
        // Open both profiles through the same startup barrier that runs before
        // live pages are admitted, including a cold schema migration.
        for profile in [id, other] {
            crate::cards::load_permissions(&db, profile).unwrap();
        }
        let url = "https://a.example.org/";
        let record = |p, s: &str| db.edit_visit(p, VisitEdit::Record(s.into())).unwrap();
        let first = record(id, url);
        let second = record(id, url);
        record(other, url);
        assert_ne!(first, second);
        assert_eq!(
            db.edit_visit(id, VisitEdit::Title(first, "Belated".into())),
            Some(1)
        );
        let page = |p, q: &str| db.history_page_checked(p, q, None, None, 100).unwrap();
        assert_eq!(page(id, "Belated")[0].id, first);
        assert_eq!(db.edit_visit(id, VisitEdit::Remove(first)), Some(1));
        assert!(page(id, "Belated").is_empty());
        assert_eq!(page(id, "")[0].id, second);
        assert_eq!(
            db.edit_visit(id, VisitEdit::Title(first, "Back".into())),
            Some(0)
        );
        record(id, "https://notexample.org/");
        assert_eq!(
            db.edit_visit(id, VisitEdit::Site("example.org".into())),
            Some(1)
        );
        assert_eq!(page(id, "").len(), 1);
        assert_eq!(
            db.import_history(
                id,
                vec![ImportedVisit {
                    url: url.into(),
                    title: "Past".into(),
                    visited_at: 100
                }]
            ),
            Some(1)
        );
        assert_eq!(
            db.edit_visit(
                id,
                VisitEdit::Range {
                    start: 99,
                    end: 100
                }
            ),
            Some(0)
        );
        assert_eq!(
            db.edit_visit(
                id,
                VisitEdit::Range {
                    start: 100,
                    end: 101
                }
            ),
            Some(1)
        );
        assert_eq!(db.clear_history_checked(id, None), Some(1));
        assert!(page(id, "").is_empty());
        assert_eq!(page(other, "").len(), 1);
    }
}
