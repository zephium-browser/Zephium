use super::*;
use zephium_core::{
    bookmarks::*,
    item::{Placement, SpaceSection},
    ports::store::*,
    profiles::ProfileKind,
    session::*,
};
use zephium_store::SqliteStore;

#[tokio::test]
async fn locked_interrupted_then_reopened() {
    let (source, _keep) = ProfileDirectory::throwaway().unwrap();
    let (destination, _dest) = ProfileDirectory::throwaway().unwrap();
    let root = &destination.path;
    let old = &source.path;
    let id = ProfileId::generate();
    let space = SpaceId::generate();
    let url = "https://example.org/";
    let state = SessionState {
        profiles: vec![PersistedProfile {
            id,
            name: "Mine".into(),
            kind: ProfileKind::Default,
        }],
        spaces: vec![PersistedSpace {
            profile: id,
            id: space,
            name: "Research".into(),
            look: Default::default(),
        }],
        items: [SpaceSection::Pinned, SpaceSection::Today]
            .into_iter()
            .map(|section| PersistedItem {
                id: ItemId::generate(),
                parent: None,
                placement: Placement::Space { space, section },
                kind: PersistedKind::Tab {
                    url: url.into(),
                    title: "Article".into(),
                    zoom: 1.,
                    last_active_ms: None,
                    desk: None,
                },
            })
            .collect(),
        active_space: Some(space),
        ..Default::default()
    };
    let store = SqliteStore::open(old).unwrap();
    store.save_session(state);
    assert!(store.flush());
    store.record_visit(id, url.into(), "Article".into());
    assert!(store.set_app_setting("zoom.default".into(), "125".into()));
    assert!(matches!(
        store.bookmarks(
            id,
            BookmarkRequest::AddLink {
                parent: None,
                title: "Article".into(),
                url: url.into(),
                if_absent: true
            }
        ),
        BookmarkReply::Added(_)
    ));
    assert!(store.set_download_site(
        id,
        zephium_core::permissions::PageOrigin::parse_exact("https://example.org").unwrap(),
        Some(false)
    ));
    assert_eq!(run(root, old).err(), Some(BUSY));
    assert_eq!(
        store.shutdown_until(Instant::now() + std::time::Duration::from_secs(8)),
        StoreShutdownOutcome::Clean
    );
    drop(store);
    let notes = old.join("notes").join(id.to_string()).join("Notes");
    fs::create_dir_all(&notes).unwrap();
    fs::write(notes.join("One.md"), "A short note").unwrap();
    fs::write(notes.join("Too large.md"), vec![b'a'; 65537]).unwrap();
    let before = fs::read(old.join("meta.sqlite")).unwrap();
    let interrupted = root.join(".carry-stage/ready/product");
    fs::create_dir_all(&interrupted).unwrap();
    fs::write(interrupted.join("partial"), "interrupted").unwrap();
    let report = run(root, old).unwrap().unwrap();
    assert_eq!(
        (report.pages, report.notes, report.skipped_notes),
        (2, 1, 1)
    );
    assert_eq!((report.visits, report.bookmarks), (1, 1));
    assert_eq!(fs::read(old.join("meta.sqlite")).unwrap(), before);
    assert!(!root.join("imported/product/partial").exists());
    let dir = ProfileDirectory::open(root.join("imported")).unwrap();
    let store = SqliteStore::open(&dir.path).unwrap();
    assert_eq!(
        store
            .history_page_checked(id, "Article", None, None, 100)
            .unwrap()
            .len(),
        1
    );
    assert_eq!(store.download_sites(id).unwrap().len(), 1);
    assert!(
        matches!(store.bookmarks(id,BookmarkRequest::Children{parent:None}),BookmarkReply::Nodes(v) if v.len()==1)
    );
    assert_eq!(store.app_setting("zoom.default").as_deref(), Some("125"));
    assert_eq!(
        store.shutdown_until(Instant::now() + std::time::Duration::from_secs(8)),
        StoreShutdownOutcome::Clean
    );
    drop(store);
    let profile = crate::cards::Profile::prepare(dir).await.unwrap();
    let snap = profile
        .product()
        .snapshot(Scope {
            profile: id,
            space,
            workspace: None,
        })
        .await
        .unwrap();
    assert_eq!(snap.apps.len(), 1);
    assert_eq!(snap.active.len(), 2);
    let workspace = snap.active.iter().find(|w| w.name == "Imported").unwrap();
    let scope = Scope {
        profile: id,
        space,
        workspace: Some(workspace.id),
    };
    let canvas = profile
        .product()
        .snapshot(scope)
        .await
        .unwrap()
        .canvas
        .unwrap();
    let card = canvas.cards.first().unwrap().id;
    let history = &profile.history;
    let visit = history.record(scope, card, url.into()).unwrap();
    history
        .title(visit, "Arrived later".into())
        .unwrap()
        .await
        .unwrap()
        .unwrap();
    let alien = Scope {
        profile: ProfileId::generate(),
        ..scope
    };
    let missing = CardId::generate();
    for (scope, card) in [(alien, card), (scope, missing)] {
        drop(history.record(scope, card, url.into()).unwrap());
    }
    history
        .ask(crate::history::HistoryAsk::Search {
            query: String::new(),
            before: None,
        })
        .unwrap()
        .await
        .unwrap()
        .unwrap();
    let page = history.feed().borrow().value.clone();
    assert_eq!(page.visits.len(), 2);
    assert_eq!(page.visits[0].title, "Arrived later");
    assert!(profile.close().await);
    assert_eq!(run(root, &old.join("missing")).unwrap().unwrap().notes, 1);
}
