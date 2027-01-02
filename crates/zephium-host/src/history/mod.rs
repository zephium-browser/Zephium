mod visits;
use crate::door::Product;
use crate::owner::{Feed, Line, Owner, Receipt, Result};
use std::{
    collections::HashSet,
    sync::{
        atomic::{AtomicI64, Ordering},
        Arc,
    },
};
pub use visits::Visits;
use zephium_core::{
    ports::store::{HistoryVisit, ImportedVisit, Store},
    product::*,
};
pub use zephium_store::CameBack;
use zephium_store::{SqliteStore, VisitEdit, VisitSpan};

/// What is looked for: words, one site, some days, or all of these together.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Find {
    pub words: String,
    pub site: Option<String>,
    /// Unix seconds, end exclusive.
    pub span: Option<(i64, i64)>,
}

#[derive(Default, Clone)]
pub struct HistoryPage {
    pub find: Find,
    pub visits: Visits,
    pub more: bool,
    pub removed: u32,
    /// How many of them `Restore` can bring back.
    pub kept: u32,
    pub imported: Option<u32>,
    pub loaded: bool,
    /// How many visits there were between each of these moments and the next.
    pub days: (Vec<i64>, Vec<u32>),
    /// What they opened on several days since then, without having kept it.
    pub came_back: (i64, Arc<[CameBack]>),
}
#[derive(Clone)]
pub enum HistoryAsk {
    Find(Find),
    /// How full some days were, by where each begins and the last ends.
    Days(Vec<i64>),
    /// What was opened again and again since this moment.
    CameBack(i64),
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
    /// What was read on the pages. The visits stay.
    ForgetWords,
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
/// How a page was come to, as far as the page itself can tell.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum Found {
    /// By a link or an address.
    #[default]
    Otherwise,
    /// Whatever its card was opened from.
    ByCard,
    /// From the results of a search for these words.
    By(String),
}
pub(crate) enum Work {
    Ask(HistoryAsk),
    Record(Scope, CardId, String, Found, Visit),
    Title(Visit, String),
    Words(Visit, String, String),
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
pub const COPY_LEFT: &str = "It’s cleared, but an older copy of it is still on this computer. \
    Clear again to remove that too.";
const CHOOSE: &str = "Choose a visit, a site or a valid time range.";
/// What is read first fills any window; what follows is read ahead of it.
const PAGE: usize = 100;
const NEXT: usize = 400;
/// The most one removal keeps to bring back.
const MOST: usize = 5000;

/// The next `count` visits that were looked for, and whether there are more.
fn read_next(
    read: &impl Fn(&str, i64, i64, Option<(i64, i64)>, usize) -> Result<Vec<HistoryVisit>>,
    find: &Find,
    since: i64,
    mut before: Option<(i64, i64)>,
    count: usize,
) -> Result<(Vec<HistoryVisit>, bool)> {
    let (start, end) = find.span.unwrap_or((i64::MIN, i64::MAX));
    let words = match &find.site {
        Some(site) => format!("{} {site}", find.words),
        None => find.words.clone(),
    };
    // Other sites can have its words too, and are passed over.
    let batch = if find.site.is_some() {
        count.max(1000)
    } else {
        count
    } + 1;
    let mut found = Vec::new();
    loop {
        let visits = read(&words, start.max(since), end, before, batch)?;
        let last = visits.len() < batch;
        before = visits.last().map(|v| (v.visited_at, v.id));
        found.extend(visits.into_iter().filter(|v| match &find.site {
            Some(site) => of_site(site, &v.url),
            None => true,
        }));
        if found.len() > count || last {
            let more = found.len() > count;
            found.truncate(count);
            return Ok((found, more));
        }
    }
}

fn of_site(site: &str, url: &str) -> bool {
    url::Url::parse(url).is_ok_and(|url| {
        url.host_str()
            .is_some_and(|host| zephium_core::time::site_covers(site, host))
    })
}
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
    pub(crate) fn record(
        &self,
        scope: Scope,
        card: CardId,
        url: String,
        found: Found,
    ) -> Result<Visit> {
        let visit = Visit::default();
        self.0
            .ask(Work::Record(scope, card, url, found, visit.clone()))?;
        Ok(visit)
    }
    /// What the page of this visit says, to find it by later.
    pub(crate) fn words(&self, visit: Visit, url: String, words: String) -> Result<Receipt> {
        self.0.ask(Work::Words(visit, url, words))
    }
    pub(crate) fn title(&self, visit: Visit, title: String) -> Result<Receipt> {
        self.0.ask(Work::Title(visit, title))
    }
    pub(crate) fn new(
        store: Arc<SqliteStore>,
        id: ProfileId,
        // A session that is thrown away at the end keeps them until then.
        private: bool,
        product: Product,
        zoom: std::sync::Weak<crate::page_tools::Zoom>,
    ) -> Self {
        // Only what the last removal took, and only until the next one.
        let mut taken: Vec<ImportedVisit> = Vec::new();
        let mut closed: Vec<ClosedStep> = Vec::new();
        Self(Owner::new(HistoryPage::default(), move |work, old| {
            if private {
                // There is nothing to find, which is no fault.
                return match work {
                    Work::Ask(HistoryAsk::Find(find)) => Ok(HistoryPage {
                        find,
                        loaded: true,
                        ..Default::default()
                    }),
                    Work::Ask(HistoryAsk::Days(moments)) => Ok(HistoryPage {
                        days: (moments, Vec::new()),
                        ..old.clone()
                    }),
                    Work::Ask(HistoryAsk::CameBack(since)) => Ok(HistoryPage {
                        came_back: (since, Arc::default()),
                        ..old.clone()
                    }),
                    Work::Ask(HistoryAsk::More | HistoryAsk::Close) => Ok(old.clone()),
                    _ => Err("Private pages don’t keep history."),
                };
            }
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
            // How many to read again after a change; what is known of the
            // others still holds.
            let mut again = None;
            let counts = matches!(work, Work::Ask(_) | Work::Record(..));
            // A page closed lately is in the history too.
            let forget = |which| {
                tokio::runtime::Handle::current()
                    .block_on(product.forget_closed(which))
                    .map_err(|_| WRITE)
            };
            let fresh = |page: &mut HistoryPage| {
                let newest = page.visits.newest();
                let since = newest.map_or(i64::MIN, |n| n.0);
                let (mut visits, more) = read_next(&read, &page.find, since, None, PAGE)?;
                visits.retain(|v| newest.is_none_or(|n| (v.visited_at, v.id) > n));
                page.more |= more && newest.is_none();
                page.visits.put_first(visits);
                Result::Ok(())
            };
            match work {
                Work::Record(scope, card, url, found, visit) => {
                    if scope.profile != id {
                        return Ok(page);
                    }
                    let Some(origin) = personal_page(&product, scope, card) else {
                        return Ok(page);
                    };
                    let search = match found {
                        Found::Otherwise => None,
                        Found::ByCard => origin,
                        Found::By(words) => Some(words),
                    };
                    let row = store
                        .edit_visit(id, VisitEdit::Record(url, search))
                        .ok_or(WRITE)?;
                    visit.0.store(row, Ordering::Release);
                    if page.loaded {
                        fresh(&mut page)?;
                    }
                }
                Work::Title(visit, title) => {
                    let row = visit.0.load(Ordering::Acquire);
                    if row == 0 {
                        return Ok(page);
                    }
                    store
                        .edit_visit(id, VisitEdit::Title(row, title.clone()))
                        .ok_or(WRITE)?;
                    // Its name can be what is looked for.
                    if page.loaded && !page.visits.name(row, &title) {
                        fresh(&mut page)?;
                    }
                }
                Work::Words(visit, url, words) => {
                    if visit.0.load(Ordering::Acquire) != 0 {
                        store.edit_visit(id, VisitEdit::Words(url, words));
                    }
                    return Ok(page);
                }
                Work::Ask(HistoryAsk::ForgetWords) => {
                    store.edit_visit(id, VisitEdit::ForgetWords).ok_or(WRITE)?;
                    again = Some(PAGE);
                }
                Work::Ask(HistoryAsk::Find(find)) => {
                    if find.words.len() > 4096 {
                        return Err("Use a shorter history search.");
                    }
                    page.find = find;
                    page.loaded = true;
                    again = Some(PAGE);
                }
                Work::Ask(HistoryAsk::Days(moments)) => page.days = (moments, Vec::new()),
                Work::Ask(HistoryAsk::CameBack(since)) => {
                    let mut found = store.came_back(id, since).ok_or(READ)?;
                    // A search is no place to come back to.
                    found.retain(|page| !zephium_core::search::is_search_url(&page.url));
                    page.came_back = (since, found.into());
                    return Ok(page);
                }
                Work::Ask(HistoryAsk::More) => {
                    let (true, Some(last)) = (page.loaded && page.more, page.visits.oldest())
                    else {
                        return Ok(page);
                    };
                    let (next, more) = read_next(&read, &page.find, i64::MIN, Some(last), NEXT)?;
                    page.more = more;
                    page.visits.append(next);
                    return Ok(page);
                }
                Work::Ask(HistoryAsk::Close) => {
                    taken.clear();
                    closed.clear();
                    return Ok(HistoryPage {
                        came_back: page.came_back,
                        ..Default::default()
                    });
                }
                Work::Ask(HistoryAsk::Clear) => {
                    page.came_back = Default::default();
                    taken.clear();
                    page.kept = 0;
                    forget(Forgotten::All)?;
                    closed.clear();
                    page.removed = store.clear_history_checked(id, None).ok_or(WRITE)?;
                    erased(&store)?;
                    page.visits = Visits::default();
                    page.more = false;
                }
                Work::Ask(HistoryAsk::Restore) => {
                    if taken.is_empty() {
                        return Err("There’s nothing to bring back.");
                    }
                    store.import_history(id, taken.clone()).ok_or(WRITE)?;
                    tokio::runtime::Handle::current()
                        .block_on(product.restore_closed(std::mem::take(&mut closed)))
                        .map_err(|_| WRITE)?;
                    again = Some((page.visits.len() + taken.len()).clamp(PAGE, MOST));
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
                    again = Some(page.visits.len().clamp(PAGE, MOST));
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
                    closed = forget(Forgotten::Page { url, start })?;
                    let mut ids = HashSet::new();
                    for visit in gone {
                        let edit = VisitEdit::Remove(visit.id);
                        if store.edit_visit(id, edit).ok_or(WRITE)? > 0 {
                            page.removed += 1;
                            page.kept += 1;
                            ids.insert(visit.id);
                            taken.push(brought_back(visit));
                        }
                    }
                    page.visits.without(&ids);
                }
                Work::Ask(ask) => {
                    let (which, edit, gone) = match ask {
                        HistoryAsk::ForgetSite(site)
                            if zephium_core::browsing_data::is_site_name(&site) =>
                        {
                            let mut gone = read(&site, i64::MIN, i64::MAX, None, MOST + 1)?;
                            gone.retain(|v| of_site(&site, &v.url));
                            let which = Forgotten::Site(site.clone());
                            (which, VisitEdit::Site(site), gone)
                        }
                        HistoryAsk::Range { start, end } if start >= 0 && start < end => (
                            Forgotten::Between(start, end),
                            VisitEdit::Range { start, end },
                            read("", start, end, None, MOST + 1)?,
                        ),
                        _ => return Err(CHOOSE),
                    };
                    taken.clear();
                    page.kept = 0;
                    closed = forget(which.clone())?;
                    page.removed = store.edit_visit(id, edit).ok_or(WRITE)? as u32;
                    erased(&store)?;
                    page.visits.keep(|v| match &which {
                        Forgotten::Site(site) => !of_site(site, &v.url),
                        Forgotten::Between(start, end) => {
                            v.visited_at < *start || v.visited_at >= *end
                        }
                        _ => true,
                    });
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
            if let Some(count) = again.filter(|_| page.loaded) {
                let (visits, more) = read_next(&read, &page.find, i64::MIN, None, count)?;
                page.more = more;
                page.visits = Visits::of(visits);
            }
            if counts && !page.days.0.is_empty() {
                let days = store.visits_between(id, page.days.0.clone());
                page.days.1 = days.unwrap_or_default();
            }
            Ok(page)
        }))
    }
}

/// What was copied before an upgrade goes with what the person clears.
pub(crate) fn erased(store: &SqliteStore) -> Result<()> {
    match store.forget_copies() {
        true => Ok(()),
        false => Err(COPY_LEFT),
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
/// The words of the search the page's card was opened from, if it was one.
fn personal_page(product: &Product, scope: Scope, mut id: CardId) -> Option<Option<String>> {
    tokio::runtime::Handle::current().block_on(async {
        tokio::time::timeout(std::time::Duration::from_secs(2), async {
            let mut search = None;
            for depth in 0..32 {
                let card = match product.read(scope, Query::Card(id)).await {
                    Ok(View::Card(Some(card))) => card,
                    Ok(View::Card(None)) if depth == 0 => {
                        let home = product
                            .snapshot(Scope {
                                workspace: None,
                                ..scope
                            })
                            .await
                            .is_ok_and(|s| {
                                s.home.pages.iter().any(|page| {
                                    page.open && page.view == id && !page.saved.anonymous
                                })
                            });
                        return home.then_some(None);
                    }
                    _ => return None,
                };
                if !personal_link(&card.kind, card.origin, depth) {
                    return None;
                }
                if search.is_none() && matches!(card.kind, CardKind::Search(_)) {
                    search = Some(card.title.clone());
                }
                let Some(parent) = card.origin.parent() else {
                    return Some(search.filter(|words| !words.trim().is_empty()));
                };
                id = parent;
            }
            None
        })
        .await
        .unwrap_or(None)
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
        ask(HistoryAsk::Find(Find::default())).await;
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
    #[tokio::test]
    async fn a_site_is_found_behind_many_that_only_name_it_and_long_lists_end_at_their_end() {
        let (dir, temp) = crate::ProfileDirectory::throwaway().unwrap();
        let root = temp.path().to_owned();
        drop(dir);
        let profile = crate::cards::Profile::prepare(crate::ProfileDirectory::open(root).unwrap())
            .await
            .unwrap();
        let history = profile.history.clone();
        let visit = |url: String, visited_at| ImportedVisit {
            url,
            title: "On a.example".into(),
            visited_at,
        };
        let others = (0..6000).map(|n| visit(format!("https://b.example/{n}"), 1000 + n));
        let own = (0..3).map(|n| visit(format!("https://sub.a.example/{n}"), n + 1));
        profile
            .fixture_store()
            .import_history(profile.id(), others.chain(own).collect());
        let ask = async |ask| history.ask(ask).unwrap().await.unwrap().unwrap();
        let page = || history.feed().borrow().value.clone();
        ask(HistoryAsk::Find(Find {
            site: Some("a.example".into()),
            ..Default::default()
        }))
        .await;
        assert_eq!((page().visits.len(), page().more), (3, false));
        ask(HistoryAsk::Find(Find::default())).await;
        let first = page().visits.parts()[0].clone();
        while page().more {
            ask(HistoryAsk::More).await;
        }
        assert_eq!(page().visits.len(), 6003);
        assert!(Arc::ptr_eq(&first, &page().visits.parts()[0]));
        assert!(page().visits.iter().is_sorted_by_key(|v| -v.visited_at));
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
        let record = |p, s: &str| db.edit_visit(p, VisitEdit::Record(s.into(), None)).unwrap();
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
