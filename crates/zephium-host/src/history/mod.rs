use crate::owner::{Feed, Owner, Receipt, Result};
use std::sync::{
    atomic::{AtomicI64, Ordering},
    Arc,
};
use zephium_core::{
    ports::{
        engine::Partition,
        store::{HistoryVisit, Store},
    },
    product::*,
};
use zephium_product::ProductService;
use zephium_store::{SqliteStore, VisitEdit};

#[derive(Default, Clone)]
pub struct HistoryPage {
    pub query: String,
    pub before: Option<i64>,
    pub visits: Arc<[HistoryVisit]>,
    pub next: Option<i64>,
    pub removed: u32,
    pub loaded: bool,
}
pub enum HistoryAsk {
    Search {
        query: String,
        before: Option<i64>,
    },
    Remove(i64),
    ForgetSite(String),
    /// Unix seconds, end exclusive.
    Range {
        start: i64,
        end: i64,
    },
    Clear,
    Close,
}
#[derive(Clone, Default)]
pub(crate) struct Visit(Arc<AtomicI64>);
enum Work {
    Ask(HistoryAsk),
    Record(Scope, CardId, String, Visit),
    Title(Visit, String),
}
pub struct History(Owner<Work, HistoryPage>);
const WRITE: &str = "Couldn’t save the change to history.";
impl History {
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
        product: ProductService,
        zoom: std::sync::Weak<crate::page_tools::Zoom>,
    ) -> Self {
        Self(Owner::new(HistoryPage::default(), move |work, old| {
            if matches!(partition, Partition::Ephemeral(_)) {
                return Err("Private pages don’t keep history.");
            }
            let id = partition.profile();
            let reload_zoom = matches!(
                work,
                Work::Ask(HistoryAsk::Clear | HistoryAsk::ForgetSite(_) | HistoryAsk::Range { .. })
            );
            let mut page = old.clone();
            page.removed = 0;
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
                Work::Ask(HistoryAsk::Search { query, before }) => {
                    if query.len() > 4096 || before.is_some_and(|id| id <= 0) {
                        return Err("Use a shorter history search or start at the newest visit.");
                    }
                    page.query = query;
                    page.before = before;
                    page.loaded = true;
                }
                Work::Ask(HistoryAsk::Close) => return Ok(HistoryPage::default()),
                Work::Ask(HistoryAsk::Clear) => {
                    page.removed = store.clear_history_checked(id, None).ok_or(WRITE)?
                }
                Work::Ask(ask) => {
                    let edit = match ask {
                        HistoryAsk::Remove(row) if row > 0 => VisitEdit::Remove(row),
                        HistoryAsk::ForgetSite(site)
                            if zephium_core::browsing_data::is_site_name(&site) =>
                        {
                            VisitEdit::Site(site)
                        }
                        HistoryAsk::Range { start, end } if start >= 0 && start < end => {
                            VisitEdit::Range { start, end }
                        }
                        _ => return Err("Choose a visit, a site or a valid time range."),
                    };
                    page.removed = store.edit_visit(id, edit).ok_or(WRITE)? as u32;
                }
            }
            if reload_zoom && let Some(levels) = zoom.upgrade() {
                drop(levels.ask(crate::page_tools::ZoomChange::Reload)?);
            }
            if page.loaded {
                let mut visits = store
                    .history_page_checked(id, &page.query, None, page.before, 101)
                    .map_err(|_| "Couldn’t refresh history. Try again.")?;
                page.next = (visits.len() > 100).then(|| visits[99].id);
                visits.truncate(100);
                page.visits = visits.into();
            }
            Ok(page)
        }))
    }
}

// Engine identifiers alone cannot distinguish a person's card from a run.
// Follow the stored ancestry. Missing, cyclic or unreasonably deep chains fail closed.
fn personal_page(product: &ProductService, scope: Scope, mut id: CardId) -> bool {
    tokio::runtime::Handle::current().block_on(async {
        tokio::time::timeout(std::time::Duration::from_secs(2), async {
            for depth in 0..32 {
                let Ok(View::Card(Some(card))) = product.read(scope, Query::Card(id)).await else {
                    return false;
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
    use zephium_core::{ports::store::*, profiles::ProfileKind, session::*};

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
