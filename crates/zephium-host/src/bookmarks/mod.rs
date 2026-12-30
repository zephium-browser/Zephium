mod html;
pub mod icons;
use crate::owner::{Owner, Result};
use std::{
    collections::{HashMap, VecDeque},
    path::PathBuf,
    sync::Arc,
};
use zephium_core::{bookmarks::*, ids::ProfileId, ports::store::Store};
pub use zephium_import::{Browser, Essential, ImportNode, Source};
use zephium_import::{ImportError, Locations};
use zephium_store::SqliteStore;

pub type Bookmarks = Owner<BookmarkAsk, BookmarkList>;
#[derive(Default, Clone)]
pub struct BookmarkList {
    pub parent: Option<i64>,
    pub query: String,
    pub path: Arc<[BookmarkNode]>,
    pub rows: Arc<[BookmarkNode]>,
    /// The first pages in each folder of `rows`, for its picture.
    pub inside: Arc<HashMap<i64, Vec<String>>>,
    pub sources: Arc<[Source]>,
    pub added: Option<i64>,
    pub imported: Option<(u32, bool)>,
    /// What the browser just read keeps pinned, to offer as apps.
    pub pinned: Arc<[Essential]>,
    /// The name of what `Restore` brings back.
    pub kept: Option<String>,
    /// The addresses that were removed just now.
    pub gone: Arc<[String]>,
    /// The page last asked about, and its bookmark.
    pub current: Option<(String, Option<i64>)>,
    /// All folders on the top level, as `rows` has them there.
    pub collections: Arc<[BookmarkNode]>,
    pub later: Arc<[BookmarkNode]>,
    /// What was kept last, wherever it went.
    pub recent: Arc<[BookmarkNode]>,
    pub offline: Arc<[BookmarkNode]>,
    /// The folder of the page last asked about, empty for none.
    pub current_in: String,
    pub current_kept: KeptPage,
    /// What is being looked at in `rows`.
    pub showing: Showing,
    /// How many pages were asked whether they are still there, of how many.
    pub checking: Option<(u32, u32)>,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Showing {
    #[default]
    Folder,
    Later,
    Offline,
    All,
}
#[derive(Clone)]
pub enum BookmarkAsk {
    Folder(Option<i64>),
    Show(Showing),
    Why {
        id: i64,
        why: String,
    },
    Later {
        id: i64,
        later: bool,
    },
    /// The page's own picture, or that it names none.
    Pictured {
        url: String,
        picture: Option<Vec<u8>>,
    },
    /// Whether these pages are still there, and how far the asking is.
    Checked {
        pages: Vec<(i64, bool)>,
        so_far: Option<(u32, u32)>,
    },
    Search(String),
    Current(String),
    Add {
        parent: Option<i64>,
        title: String,
        url: String,
    },
    NewFolder {
        parent: Option<i64>,
        title: String,
    },
    Edit {
        id: i64,
        title: String,
        url: Option<String>,
    },
    Move {
        id: i64,
        parent: Option<i64>,
        index: u32,
    },
    Remove(i64),
    /// Brings back what was removed last, where it was.
    Restore,
    Discover,
    Browser {
        browser: Browser,
        profile: String,
    },
    Html(PathBuf),
    /// Pages that were kept in another program, into a folder of its name.
    Links {
        folder: String,
        nodes: Vec<ImportNode>,
    },
}
/// So many pages of a folder are shown on it, for so many folders at once.
const SHOWN: usize = 4;
const FOLDERS: usize = 60;
const RECENT: u32 = 24;

/// Pages of an import come as collections of their own, not in one folder of
/// the other browser's name. Only the loose ones go into that.
fn sorted(from: &str, nodes: Vec<ImportNode>) -> Vec<(String, Vec<ImportNode>)> {
    // Every browser puts all it has into a few folders of its own.
    const WRAPPERS: [&str; 14] = [
        "bookmarks bar",
        "bookmarks toolbar",
        "bookmarks menu",
        "bookmarks",
        "favorites bar",
        "favorites",
        "favourites",
        "favourites bar",
        "other bookmarks",
        "other favorites",
        "other favourites",
        "mobile bookmarks",
        "bookmarksmenu",
        "bookmarksbar",
    ];
    let mut loose = Vec::new();
    let mut named: Vec<(String, Vec<ImportNode>)> = Vec::new();
    let mut open = VecDeque::from(nodes);
    while let Some(node) = open.pop_front() {
        match node {
            ImportNode::Folder { title, children }
                if WRAPPERS.contains(&title.trim().to_lowercase().as_str()) =>
            {
                for child in children.into_iter().rev() {
                    open.push_front(child);
                }
            }
            ImportNode::Folder { title, children } if !clean_title(&title).is_empty() => {
                named.push((title, children))
            }
            ImportNode::Folder { children, .. } => loose.extend(children),
            link => loose.push(link),
        }
    }
    if !loose.is_empty() {
        named.push((from.to_owned(), loose));
    }
    named
}

#[test]
fn an_import_comes_as_collections_and_only_loose_pages_share_one() {
    let link = |title: &str| ImportNode::Link {
        title: title.into(),
        url: "https://a.example/".into(),
    };
    let folder = |title: &str, children| ImportNode::Folder {
        title: title.into(),
        children,
    };
    let nodes = vec![
        folder(
            "Bookmarks Bar",
            vec![link("One"), folder("Trip", vec![link("Two")])],
        ),
        folder("Other Bookmarks", vec![folder("Recipes", vec![])]),
    ];
    let names: Vec<_> = sorted("Safari", nodes)
        .into_iter()
        .map(|(name, nodes)| (name, nodes.len()))
        .collect();
    let all = [("Trip", 1), ("Recipes", 0), ("Safari", 1)];
    assert_eq!(names, all.map(|(name, n)| (name.to_owned(), n)));
}
fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

pub(crate) fn new(store: Arc<SqliteStore>, id: ProfileId) -> Bookmarks {
    use BookmarkAsk as A;
    use BookmarkRequest as R;
    let call = move |request| match store.bookmarks(id, request) {
        BookmarkReply::Failed(error) => Err(match error {
            BookmarkFailure::Missing => "That bookmark or folder has been removed.",
            BookmarkFailure::Full => "The library is full or the folders are nested too deeply.",
            BookmarkFailure::Cycle => "A folder can’t go inside itself.",
            BookmarkFailure::Invalid => "Check the bookmark name and address.",
            BookmarkFailure::Unavailable => "Couldn’t open bookmarks.",
        }),
        reply => Ok(reply),
    };
    let call = Arc::new(call);
    let read = call.clone();
    let nodes = move |request| match read(request)? {
        BookmarkReply::Nodes(v) => Ok(Arc::from(v)),
        _ => Err("Couldn’t read this folder."),
    };
    let mut taken: Vec<BookmarkEntry> = Vec::new();
    let mut details = HashMap::new();
    let mut known = false;
    Owner::new(BookmarkList::default(), move |ask, old| {
        let mut list = old.clone();
        list.added = None;
        list.imported = None;
        list.gone = Arc::default();
        if !matches!(
            ask,
            A::Folder(_) | A::Search(_) | A::Show(_) | A::Current(_) | A::Discover
        ) {
            known = false;
            // What is known of the open page may no longer hold.
            list.current = None;
        }
        let mut skipped = false;
        let edit = match ask {
            A::Folder(id) => {
                list.query.clear();
                list.parent = id;
                list.showing = Showing::Folder;
                None
            }
            A::Show(showing) => {
                list.query.clear();
                list.parent = None;
                list.showing = showing;
                None
            }
            A::Why { id, why } if why.len() <= MAX_WHY_BYTES => Some(R::Keep {
                id,
                change: KeptChange::Why(why),
            }),
            A::Later { id, later } => Some(R::Keep {
                id,
                change: KeptChange::Later(later.then(now)),
            }),
            A::Pictured { url, picture } => {
                let BookmarkReply::Entries(rows) = call(R::Find {
                    query: None,
                    url: Some(url),
                    title: None,
                })?
                else {
                    return Err("Couldn’t check this bookmark.");
                };
                for row in rows {
                    call(R::Keep {
                        id: row.id,
                        change: KeptChange::Picture {
                            at: now(),
                            picture: picture.clone(),
                        },
                    })?;
                }
                None
            }
            A::Checked { pages, so_far } => {
                list.checking = so_far;
                for (id, online) in pages {
                    // One of them may have been removed meanwhile.
                    let change = KeptChange::Checked { at: now(), online };
                    let _ = call(R::Keep { id, change });
                }
                None
            }
            A::Search(query) if query.len() <= MAX_QUERY_BYTES => {
                list.query = query;
                None
            }
            A::Current(url) if valid(&url) => {
                let address = url.clone();
                let BookmarkReply::Entries(rows) = call(R::Find {
                    query: None,
                    url: Some(url),
                    title: None,
                })?
                else {
                    return Err("Couldn’t check this bookmark.");
                };
                let row = rows.first();
                list.current = Some((address, row.map(|row| row.id)));
                list.current_in.clear();
                list.current_kept = KeptPage::default();
                if let Some(row) = row {
                    let path: Arc<[BookmarkNode]> = nodes(R::Path { id: row.id })?;
                    if let Some(this) = path.last() {
                        list.current_kept = this.kept.clone();
                    }
                    if let [.., folder, _] = &path[..] {
                        list.current_in = folder.title.clone();
                    }
                }
                return Ok(list);
            }
            A::Add { parent, title, url } if valid(&url) && title.len() <= 4096 => {
                Some(R::AddLink {
                    parent,
                    title: clean_title(&title),
                    url,
                    if_absent: true,
                })
            }
            A::NewFolder { parent, title } if title.len() <= MAX_TITLE_BYTES => {
                Some(R::AddFolder { parent, title })
            }
            A::Edit { id, title, url }
                if title.len() <= MAX_TITLE_BYTES && url.as_deref().is_none_or(valid) =>
            {
                Some(R::Update {
                    id,
                    title: Some(title),
                    url,
                })
            }
            A::Move { id, parent, index } => Some(R::Move { id, parent, index }),
            A::Remove(id) => {
                if list.path.iter().any(|n| n.id == id) {
                    list.parent = None
                }
                let BookmarkReply::Entries(gone) = call(R::Subtree { root: Some(id) })? else {
                    return Err("Couldn’t read this bookmark.");
                };
                let BookmarkReply::Details(kept) = call(R::Details { root: id })? else {
                    return Err("Couldn’t read this bookmark.");
                };
                call(R::Remove { id })?;
                details = kept
                    .into_iter()
                    .map(|(id, page, picture)| (id, (page, picture)))
                    .collect();
                list.kept = gone.first().map(|top| top.title.clone());
                list.gone = gone.iter().filter_map(|e| e.url.clone()).collect();
                taken = gone;
                None
            }
            A::Restore => {
                let gone = std::mem::take(&mut taken);
                list.kept = None;
                let Some(top) = gone.first().map(|top| top.id) else {
                    return Err("There’s nothing to bring back.");
                };
                let mut under = HashMap::<_, Vec<BookmarkEntry>>::new();
                for entry in gone {
                    let parent = entry.parent.filter(|_| entry.id != top);
                    under.entry(parent).or_default().push(entry);
                }
                // A folder comes before what is in it, wherever it was moved.
                let mut next: VecDeque<_> = under.remove(&None).into_iter().flatten().collect();
                let mut places = HashMap::new();
                while let Some(entry) = next.pop_front() {
                    let was = entry.id;
                    let create = |parent, index| {
                        call(R::Create {
                            parent,
                            index,
                            title: entry.title.clone(),
                            url: entry.url.clone(),
                        })
                    };
                    let parent = entry.parent.map(|p| *places.get(&p).unwrap_or(&p));
                    // Its folder may be gone since, or shorter than it was.
                    let made = create(parent, Some(entry.index))
                        .or_else(|_| create(parent, None))
                        .or_else(|_| create(None, None))?;
                    if let BookmarkReply::Entries(made) = made
                        && let Some(made) = made.first()
                    {
                        places.insert(was, made.id);
                        if let Some((page, picture)) = details.remove(&was) {
                            let change = KeptChange::All(page, picture);
                            call(R::Keep {
                                id: made.id,
                                change,
                            })?;
                        }
                    }
                    next.extend(under.remove(&Some(was)).into_iter().flatten());
                }
                None
            }
            A::Discover => {
                list.sources = zephium_import::discover(&locations()?).into();
                return Ok(list);
            }
            A::Browser { browser, profile } if profile.len() <= 4096 => {
                let locations = locations()?;
                if !zephium_import::source(&locations, browser)
                    .is_some_and(|s| s.profiles.iter().any(|p| p.id == profile && p.bookmarks))
                {
                    return Err("Choose an available browser profile.");
                }
                let (nodes, partial) =
                    zephium_import::bookmarks(&locations, browser, &profile).map_err(unread)?;
                // Nothing to offer is no reason to refuse the rest.
                let (pinned, cut) =
                    zephium_import::essentials(&locations, browser, &profile).unwrap_or_default();
                list.pinned = pinned.into();
                skipped = partial || cut;
                list.imported = Some(import(&*call, browser.name(), nodes)?);
                None
            }
            A::Html(path) => {
                let (nodes, partial) = html::read(&path)?;
                skipped = partial;
                list.imported = Some(import(&*call, "Imported", nodes)?);
                None
            }
            A::Links { folder, nodes } => {
                list.imported = Some(import(&*call, &folder, nodes)?);
                None
            }
            _ => return Err("Use a shorter name or search and a valid web address."),
        };
        if let Some(edit) = edit {
            match call(edit)? {
                BookmarkReply::Added(id) => list.added = Some(id),
                _ => {}
            }
        }
        if let Some((_, partial)) = &mut list.imported {
            *partial |= skipped;
        }
        if !known {
            list.collections = nodes(R::Children { parent: None })?
                .iter()
                .filter(|n| n.is_folder())
                .cloned()
                .collect();
            list.later = nodes(R::Later)?;
            list.recent = nodes(R::Newest { limit: RECENT })?;
            list.offline = nodes(R::Offline)?;
            known = true;
        }
        list.path = match list.parent {
            Some(id) => nodes(R::Path { id })?,
            None => Arc::default(),
        };
        list.rows = match (&list.query[..], list.showing) {
            ("", Showing::Folder) => nodes(R::Children {
                parent: list.parent,
            })?,
            ("", Showing::Later) => list.later.clone(),
            ("", Showing::Offline) => list.offline.clone(),
            ("", Showing::All) => nodes(R::Newest { limit: MAX_LISTING })?,
            (query, _) => nodes(R::Search {
                query: query.to_owned(),
            })?,
        };
        let folders = list.collections.iter().chain(list.rows.iter());
        let folders = folders.filter(|n| n.is_folder() && n.children > 0);
        let mut inside = HashMap::new();
        for folder in folders.take(FOLDERS * 2) {
            if inside.contains_key(&folder.id) {
                continue;
            }
            let parent = Some(folder.id);
            let pages = nodes(R::Children { parent })?;
            let pages = pages.iter().filter_map(|n| n.url.clone());
            inside.insert(folder.id, pages.take(SHOWN).collect());
        }
        list.inside = Arc::new(inside);
        Ok(list)
    })
}
fn import(
    call: &impl Fn(BookmarkRequest) -> Result<BookmarkReply>,
    from: &str,
    nodes: Vec<ImportNode>,
) -> Result<(u32, bool)> {
    let (mut all, mut cut) = (0, false);
    for (folder, nodes) in sorted(from, nodes) {
        let BookmarkReply::Imported { added, partial } =
            call(BookmarkRequest::Import { folder, nodes })?
        else {
            return Err("Couldn’t bring these bookmarks over.");
        };
        all += added;
        cut |= partial;
    }
    Ok((all, cut))
}
pub(crate) fn unread(error: ImportError) -> &'static str {
    match error {
        ImportError::Missing => "That browser profile is no longer available.",
        ImportError::Busy => "Close the other browser and try again.",
        ImportError::Permission => "Allow access to that browser’s files first.",
        ImportError::Sealed => {
            "That browser locks its bookmarks. Export them there and choose the file here."
        }
        ImportError::Unreadable => "Couldn’t read that browser’s files.",
    }
}
/// A development build reads another browser only from made-up data, never
/// from the person's own.
pub(crate) fn locations() -> Result<Locations> {
    if cfg!(debug_assertions) {
        let mut made_up = Locations::from_env().ok_or("Couldn’t find the browser data folder.")?;
        made_up.home = std::env::var_os("ZEPHIUM_MADE_UP_BROWSERS")
            .map(PathBuf::from)
            .ok_or("No other browser was found.")?;
        made_up.local_app_data = Some(made_up.home.join("Local"));
        made_up.app_data = Some(made_up.home.join("Roaming"));
        return Ok(made_up);
    }
    Locations::from_env().ok_or("Couldn’t find the browser data folder.")
}
fn valid(url: &str) -> bool {
    url.len() <= MAX_URL_BYTES
        && url != "about:blank"
        && zephium_core::navigation::is_allowed_str(url)
}

#[tokio::test]
async fn a_removed_folder_comes_back_whole_and_in_its_place() {
    let (dir, temp) = crate::ProfileDirectory::throwaway().unwrap();
    drop(dir);
    let dir = crate::ProfileDirectory::open(temp.path().to_owned()).unwrap();
    let profile = crate::cards::Profile::prepare(dir).await.unwrap();
    let list = &profile.bookmarks;
    let ask = async |ask| list.ask(ask).unwrap().await.unwrap().unwrap();
    let folder = |parent, title: &str| BookmarkAsk::NewFolder {
        parent,
        title: title.into(),
    };
    ask(folder(None, "Trip")).await;
    let trip = list.latest().value.added;
    ask(folder(None, "Work")).await;
    ask(folder(trip, "Hotels")).await;
    let hotels = list.latest().value.added;
    ask(BookmarkAsk::Add {
        parent: hotels,
        title: "Alfama".into(),
        url: "https://alfama.example/".into(),
    })
    .await;
    let names = || -> Vec<String> {
        let rows = list.latest().value.rows.clone();
        rows.iter().map(|r| r.title.clone()).collect()
    };
    assert_eq!(names(), ["Trip", "Work"]);
    ask(BookmarkAsk::Remove(trip.unwrap())).await;
    assert_eq!(names(), ["Work"]);
    ask(BookmarkAsk::Restore).await;
    assert_eq!(names(), ["Trip", "Work"]);
    ask(BookmarkAsk::Search("alfama".into())).await;
    assert_eq!(names(), ["Alfama"]);
    assert!(profile.close().await);
}
