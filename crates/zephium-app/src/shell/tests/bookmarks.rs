//! Bookmark All Tabs: one new folder per run, one link per address.

use super::export::{drive, seeded, shell_over_real_store};
use super::*;

use zephium_core::bookmarks::{BookmarkNode, BookmarkReply, BookmarkRequest};

type RealStore = Arc<zephium_store::SqliteStore>;
type Queue = crate::store_reads::StoreReadQueue;

/// A bootstrapped shell whose session is durable, with the read queue held
/// back so opening tabs queues no favicon reads before the command runs.
fn ready() -> (Shell, RealStore, Queue, tempfile::TempDir) {
    let (mut shell, store, queue, directory) = shell_over_real_store();
    shell.store_reads = None;
    shell.persist();
    assert!(store.flush_until(std::time::Instant::now() + std::time::Duration::from_secs(30)));
    (shell, store, queue, directory)
}

fn open_tab(shell: &mut Shell, address: &str, title: &str) -> ItemId {
    shell.handle(Command::Open);
    let id = shell
        .windows
        .focused()
        .and_then(|window| window.active)
        .expect("the new tab is in front");
    navigate_and_commit(shell, id, address);
    shell.items.set_title(id, title.to_owned());
    id
}

fn bookmark_all(shell: &mut Shell, store: &RealStore, queue: &Queue) {
    shell.store_reads = Some(queue.clone());
    let disposition = shell.operation_run_command("bookmark.addAllTabs");
    assert_eq!(
        (disposition.outcome, disposition.reason),
        (OperationOutcome::Applied, OperationReason::MutationApplied)
    );
    drive(shell, store, queue);
    shell.store_reads = None;
}

fn profile(shell: &Shell) -> ProfileId {
    shell.windows.focused().unwrap().profile
}

fn top_level(shell: &Shell, store: &RealStore) -> Vec<BookmarkNode> {
    match seeded(|| store.bookmarks(profile(shell), BookmarkRequest::Children { parent: None })) {
        BookmarkReply::Nodes(nodes) => nodes,
        other => panic!("top level: {other:?}"),
    }
}

fn children(shell: &Shell, store: &RealStore, folder: i64) -> Vec<BookmarkNode> {
    match seeded(|| {
        store.bookmarks(
            profile(shell),
            BookmarkRequest::Children {
                parent: Some(folder),
            },
        )
    }) {
        BookmarkReply::Nodes(nodes) => nodes,
        other => panic!("children of {folder}: {other:?}"),
    }
}

#[test]
fn several_tabs_land_in_one_folder_in_sidebar_order() {
    let (mut shell, store, queue, _directory) = ready();
    let first = shell.windows.focused().unwrap().active.unwrap();
    navigate_and_commit(&mut shell, first, "https://one.example/");
    shell.items.set_title(first, "One".into());
    open_tab(&mut shell, "https://two.example/", "Two");
    open_tab(&mut shell, "https://three.example/", "Three");

    bookmark_all(&mut shell, &store, &queue);

    let top = top_level(&shell, &store);
    assert_eq!(top.len(), 1, "one folder and nothing else");
    assert!(top[0].is_folder());
    assert_eq!(top[0].title, "All Tabs");
    assert_eq!(top[0].children, 3);
    let saved = children(&shell, &store, top[0].id);
    let rows: Vec<(&str, Option<&str>)> = saved
        .iter()
        .map(|node| (node.title.as_str(), node.url.as_deref()))
        .collect();
    assert_eq!(
        rows,
        vec![
            ("One", Some("https://one.example/")),
            ("Two", Some("https://two.example/")),
            ("Three", Some("https://three.example/")),
        ]
    );
}

#[test]
fn one_tab_still_makes_the_folder() {
    let (mut shell, store, queue, _directory) = ready();
    let tab = shell.windows.focused().unwrap().active.unwrap();
    navigate_and_commit(&mut shell, tab, "https://solo.example/");
    shell.items.set_title(tab, "Solo".into());

    bookmark_all(&mut shell, &store, &queue);

    let top = top_level(&shell, &store);
    assert_eq!(top.len(), 1);
    assert_eq!(top[0].title, "All Tabs");
    let saved = children(&shell, &store, top[0].id);
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].title, "Solo");
    assert_eq!(saved[0].url.as_deref(), Some("https://solo.example/"));
}

#[test]
fn a_repeated_address_is_saved_once_with_the_first_title() {
    let (mut shell, store, queue, _directory) = ready();
    let first = shell.windows.focused().unwrap().active.unwrap();
    navigate_and_commit(&mut shell, first, "https://same.example/page");
    shell.items.set_title(first, "First".into());
    open_tab(&mut shell, "https://same.example/page", "Second");

    bookmark_all(&mut shell, &store, &queue);

    let top = top_level(&shell, &store);
    let saved = children(&shell, &store, top[0].id);
    assert_eq!(saved.len(), 1, "one link for the repeated address");
    assert_eq!(saved[0].title, "First");
    assert_eq!(saved[0].url.as_deref(), Some("https://same.example/page"));
}

#[test]
fn each_run_makes_a_new_folder_named_all_tabs() {
    let (mut shell, store, queue, _directory) = ready();
    let BookmarkReply::Added(_) = seeded(|| {
        store.bookmarks(
            profile(&shell),
            BookmarkRequest::AddFolder {
                parent: None,
                title: "All Tabs".into(),
            },
        )
    }) else {
        panic!("the seeded folder");
    };
    // A timed-out write may still have committed and the retry adds another,
    // so count what exists rather than assuming exactly one.
    let existing = |shell: &Shell, store: &RealStore| -> Vec<i64> {
        top_level(shell, store)
            .into_iter()
            .filter(|node| node.title == "All Tabs")
            .map(|node| node.id)
            .collect()
    };
    let before = existing(&shell, &store);
    assert!(!before.is_empty());
    let tab = shell.windows.focused().unwrap().active.unwrap();
    navigate_and_commit(&mut shell, tab, "https://kept.example/");
    shell.items.set_title(tab, "Kept".into());

    bookmark_all(&mut shell, &store, &queue);

    let after = existing(&shell, &store);
    assert_eq!(after.len(), before.len() + 1, "one new folder");
    let created = after
        .iter()
        .find(|id| !before.contains(id))
        .expect("the new folder");
    assert_eq!(children(&shell, &store, *created).len(), 1);
    for id in before {
        assert!(children(&shell, &store, id).is_empty());
    }
}
