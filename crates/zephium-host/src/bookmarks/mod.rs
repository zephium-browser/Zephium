mod html;
use crate::owner::{Owner, Result};
use std::{path::PathBuf, sync::Arc};
use zephium_core::{bookmarks::*, ids::ProfileId, ports::store::Store};
pub use zephium_import::{Browser, Source};
use zephium_import::{ImportError, Locations};
use zephium_store::SqliteStore;

pub type Bookmarks = Owner<BookmarkAsk, BookmarkList>;
#[derive(Default, Clone)]
pub struct BookmarkList {
    pub parent: Option<i64>,
    pub query: String,
    pub path: Arc<[BookmarkNode]>,
    pub rows: Arc<[BookmarkNode]>,
    pub sources: Arc<[Source]>,
    pub added: Option<i64>,
    pub imported: Option<(u32, bool)>,
}
pub enum BookmarkAsk {
    Folder(Option<i64>),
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
    Discover,
    Browser {
        browser: Browser,
        profile: String,
    },
    Html(PathBuf),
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
    Owner::new(BookmarkList::default(), move |ask, old| {
        let mut list = old.clone();
        list.added = None;
        list.imported = None;
        let mut skipped = false;
        let edit = match ask {
            A::Folder(id) => {
                list.query.clear();
                list.parent = id;
                None
            }
            A::Search(query) if query.len() <= MAX_QUERY_BYTES => {
                list.query = query;
                None
            }
            A::Current(url) if valid(&url) => {
                let BookmarkReply::Entries(rows) = call(R::Find {
                    query: None,
                    url: Some(url),
                    title: None,
                })?
                else {
                    return Err("Couldn’t check this bookmark.");
                };
                list.rows = rows
                    .into_iter()
                    .map(|r| BookmarkNode {
                        id: r.id,
                        parent: r.parent,
                        title: r.title,
                        url: r.url,
                        children: 0,
                    })
                    .collect();
                list.path = Arc::default();
                list.parent = None;
                list.query.clear();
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
                Some(R::Remove { id })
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
                let (nodes, partial) = zephium_import::bookmarks(&locations, browser, &profile)
                    .map_err(|e| match e {
                        ImportError::Missing => "That browser profile is no longer available.",
                        ImportError::Busy => "Close the other browser and try again.",
                        ImportError::Permission => "Allow access to that browser’s files first.",
                        ImportError::Unreadable => "Couldn’t read the browser’s bookmarks.",
                    })?;
                skipped = partial;
                Some(R::Import {
                    folder: browser.name().into(),
                    nodes,
                })
            }
            A::Html(path) => {
                let (nodes, partial) = html::read(&path)?;
                skipped = partial;
                Some(R::Import {
                    folder: "Imported bookmarks".into(),
                    nodes,
                })
            }
            _ => return Err("Use a shorter name or search and a valid web address."),
        };
        if let Some(edit) = edit {
            match call(edit)? {
                BookmarkReply::Added(id) => list.added = Some(id),
                BookmarkReply::Imported { added, partial } => {
                    list.imported = Some((added, partial || skipped))
                }
                _ => {}
            }
        }
        list.path = match list.parent {
            Some(id) => nodes(R::Path { id })?,
            None => Arc::default(),
        };
        list.rows = nodes(if list.query.is_empty() {
            R::Children {
                parent: list.parent,
            }
        } else {
            R::Search {
                query: list.query.clone(),
            }
        })?;
        Ok(list)
    })
}
fn locations() -> Result<Locations> {
    Locations::from_env().ok_or("Couldn’t find the browser data folder.")
}
fn valid(url: &str) -> bool {
    url.len() <= MAX_URL_BYTES
        && url != "about:blank"
        && zephium_core::navigation::is_allowed_str(url)
}
