//! What would be silent or dangerous if it broke: where a password goes, what
//! is on the disk, and what happens when the key is not there.
use super::*;

fn site(origin: &str) -> SignInSite {
    SignInSite::parse(origin).unwrap()
}
fn typed(origin: &str, name: &str, password: &str) -> SignIn {
    SignIn::new(site(origin), name.into(), password.into()).unwrap()
}
async fn done(owner: &PasswordOwner, ask: PasswordAsk) -> Result<u64> {
    owner.ask(ask).unwrap().await.unwrap()
}
async fn offered(owner: &PasswordOwner, sign_in: SignIn) -> Option<Offer> {
    let (to, offer) = oneshot::channel();
    done(owner, PasswordAsk::Consider(sign_in, to))
        .await
        .unwrap();
    offer.await.unwrap()
}
const SHOP: &str = "https://shop.example";

#[tokio::test]
async fn what_is_kept_is_sealed_listed_without_secrets_and_read_again() {
    let dir = tempfile::tempdir().unwrap();
    let (id, keys) = (ProfileId::generate(), System::new(true).keys);
    let owner = new(dir.path(), id, keys.clone());
    assert_eq!(owner.latest().value.lock, Lock::Open);
    let first = typed(SHOP, "ana@shop.example", "long-and-secret");
    assert_eq!(offered(&owner, first.clone()).await, Some(Offer::Keep));
    done(&owner, PasswordAsk::Keep(first.clone()))
        .await
        .unwrap();
    assert_eq!(offered(&owner, first).await, None);
    let next = typed(SHOP, "ana@shop.example", "another-secret");
    assert_eq!(offered(&owner, next.clone()).await, Some(Offer::Change(1)));
    done(&owner, PasswordAsk::Change(1, next.clone()))
        .await
        .unwrap();
    assert!(done(&owner, PasswordAsk::Change(1, next)).await.is_err());
    let list = owner.latest();
    assert_eq!(list.value.logins.len(), 1);
    assert!(list.value.on(&site(SHOP)).next().is_some());
    assert!(list
        .value
        .on(&site("https://shop.example.evil"))
        .next()
        .is_none());

    let bytes = std::fs::read(sealed::path(dir.path(), id)).unwrap();
    let there = |words: &str| bytes.windows(words.len()).any(|w| w == words.as_bytes());
    assert!(!there("another-secret") && !there("ana@") && !there("shop.example"));
    assert!(owner.drain().await);

    // Nothing is opened, or asked of the system, before it is needed.
    let owner = new(dir.path(), id, keys.clone());
    assert_eq!(owner.latest().value.lock, Lock::Unread);
    done(&owner, PasswordAsk::Open).await.unwrap();
    let login = owner.latest().value.logins[0].clone();
    let (to, filling) = oneshot::channel();
    done(&owner, PasswordAsk::Fill(login.id, to)).await.unwrap();
    let filling = filling.await.ok().unwrap().sign_in;
    assert_eq!(filling.site, site(SHOP));
    assert_eq!(*filling.password, "another-secret");

    // Another profile's key or place opens nothing.
    let other = ProfileId::generate();
    let moved = sealed::path(dir.path(), other);
    std::fs::copy(sealed::path(dir.path(), id), &moved).unwrap();
    keys.write(other, &keys.read(id).unwrap().unwrap()).unwrap();
    let stranger = new(dir.path(), other, keys.clone());
    done(&stranger, PasswordAsk::Open).await.unwrap();
    assert_eq!(stranger.latest().value.lock, Lock::Lost);
    assert!(stranger.drain().await && owner.drain().await);

    assert!(forget(dir.path(), id, &*keys));
    assert!(keys.read(id).unwrap().is_none());
    assert!(!sealed::path(dir.path(), id).exists());
}

#[tokio::test]
async fn a_lost_key_loses_nothing_more() {
    let dir = tempfile::tempdir().unwrap();
    let id = ProfileId::generate();
    let owner = new(dir.path(), id, System::new(true).keys);
    done(&owner, PasswordAsk::Keep(typed(SHOP, "ana", "one")))
        .await
        .unwrap();
    assert!(owner.drain().await);
    let before = std::fs::read(sealed::path(dir.path(), id)).unwrap();
    // The key stayed on another computer.
    let owner = new(dir.path(), id, System::new(true).keys);
    done(&owner, PasswordAsk::Open).await.unwrap();
    assert_eq!(owner.latest().value.lock, Lock::Lost);
    assert!(done(&owner, PasswordAsk::Keep(typed(SHOP, "ana", "two")))
        .await
        .is_err());
    assert_eq!(std::fs::read(sealed::path(dir.path(), id)).unwrap(), before);
    assert!(owner.drain().await);
}

#[tokio::test]
async fn one_is_shown_only_just_after_the_system_said_who_asks() {
    let dir = tempfile::tempdir().unwrap();
    let owner = new(dir.path(), ProfileId::generate(), System::new(true).keys);
    done(&owner, PasswordAsk::Keep(typed(SHOP, "ana", "one")))
        .await
        .unwrap();
    let id = owner.latest().value.logins[0].id;
    let nobody = person::MadeUpPerson(false);
    assert!(person::proven(&nobody, "show a password").await.is_err());
    let proven = System::new(true).prove("show a password").await.unwrap();
    assert!(proven.holds(PROVEN) && !proven.holds(Duration::ZERO));
    let (to, shown) = oneshot::channel();
    done(&owner, PasswordAsk::Show(id, proven, to))
        .await
        .unwrap();
    assert_eq!(*shown.await.unwrap(), "one");

    // Removed and brought back, unless it was kept anew meanwhile.
    done(&owner, PasswordAsk::Remove(id)).await.unwrap();
    assert!(owner.latest().value.logins.is_empty());
    done(&owner, PasswordAsk::Keep(typed(SHOP, "ana", "two")))
        .await
        .unwrap();
    assert!(owner.latest().value.removed.is_none());
    assert!(done(&owner, PasswordAsk::Restore(id)).await.is_err());
    assert_eq!(owner.latest().value.logins.len(), 1);
    assert!(owner.drain().await);
}

#[tokio::test]
async fn a_site_turned_away_is_not_asked_about_again() {
    let dir = tempfile::tempdir().unwrap();
    let owner = new(dir.path(), ProfileId::generate(), System::new(true).keys);
    done(&owner, PasswordAsk::Never(site(SHOP))).await.unwrap();
    assert_eq!(offered(&owner, typed(SHOP, "ana", "one")).await, None);
    done(&owner, PasswordAsk::Allow(site(SHOP))).await.unwrap();
    assert!(offered(&owner, typed(SHOP, "ana", "one")).await.is_some());
    assert!(owner.drain().await);
}

#[tokio::test]
async fn fills_reorder_immediately_and_write_once_at_close() {
    let dir = tempfile::tempdir().unwrap();
    let (id, keys) = (ProfileId::generate(), System::new(true).keys);
    let owner = new(dir.path(), id, keys.clone());
    for name in ["ana", "bea", "caro"] {
        done(
            &owner,
            PasswordAsk::Keep(typed(SHOP, name, "fixture-secret")),
        )
        .await
        .unwrap();
    }
    let bytes = || std::fs::read(sealed::path(dir.path(), id)).unwrap();
    let start = bytes();
    for n in [2, 1, 2] {
        let (to, recv) = oneshot::channel();
        done(&owner, PasswordAsk::Fill(n, to)).await.unwrap();
        assert!(recv.await.is_ok());
        assert_eq!(owner.latest().value.logins[0].id, n);
        assert!(bytes() == start);
    }
    assert!(owner.drain().await);
    let end = bytes();
    assert!(start != end);
    let owner = new(dir.path(), id, keys);
    done(&owner, PasswordAsk::Open).await.unwrap();
    let list = owner.latest();
    let names = list
        .value
        .logins
        .iter()
        .map(|one| one.name.as_str())
        .collect::<Vec<_>>();
    assert_eq!(names, ["bea", "ana", "caro"]);
    assert!(owner.drain().await);
    assert!(bytes() == end);
}

#[test]
fn retry_removes_the_key_even_when_the_file_is_already_gone() {
    struct Closed;
    impl Keys for Closed {
        fn read(&self, _: ProfileId) -> std::result::Result<Option<sealed::Key>, Fault> {
            unreachable!()
        }
        fn write(&self, _: ProfileId, _: &sealed::Key) -> std::result::Result<(), Fault> {
            unreachable!()
        }
        fn remove(&self, _: ProfileId) -> std::result::Result<(), Fault> {
            Err(Fault::Closed)
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let (id, keys) = (ProfileId::generate(), System::new(true).keys);
    let mut file = sealed::File::new(dir.path(), id, keys.clone());
    file.write(&Kept::default()).unwrap();
    assert!(!forget(dir.path(), id, &Closed));
    assert!(!file.exists() && keys.read(id).unwrap().is_some());
    assert!(forget(dir.path(), id, &*keys));
    assert!(keys.read(id).unwrap().is_none());
}

#[tokio::test]
async fn a_filled_password_never_reaches_diagnostics() {
    // The panic hook is global. Exercise it in a separate test process.
    const CHILD: &str = "ZEPHIUM_DIAGNOSTICS_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "passwords::tests::a_filled_password_never_reaches_diagnostics",
            ])
            .env(CHILD, "1")
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let owner = new(dir.path(), ProfileId::generate(), System::new(true).keys);
    const SECRET: &str = "private-fixture-marker";
    done(&owner, PasswordAsk::Keep(typed(SHOP, "ana", SECRET)))
        .await
        .unwrap();
    let (to, recv) = oneshot::channel();
    done(&owner, PasswordAsk::Fill(1, to)).await.unwrap();
    let filled = recv.await.unwrap().sign_in;
    let event = zephium_core::ports::engine::EngineEvent::SignInSent {
        id: zephium_core::ids::ItemId::generate(),
        sign_in: filled.clone(),
    };
    assert!(!format!("{event:?}").contains(SECRET));
    assert!(owner.drain().await);
    crate::diagnostics::install(dir.path().to_owned(), "test");
    let _ = std::panic::catch_unwind(|| std::panic::panic_any(filled.password.to_string()));
    let logs = dir.path().join("Logs");
    for (name, expected) in [
        ("session.log", "Panic"),
        ("last-crash.txt", "Zephium test stopped"),
    ] {
        let report = std::fs::read_to_string(logs.join(name)).unwrap();
        assert!(report.contains(expected) && !report.contains(SECRET));
    }
}

async fn review(owner: &PasswordOwner, path: &Path) -> Result<Review> {
    let (to, answer) = oneshot::channel();
    done(owner, PasswordAsk::Review(path.to_owned(), to)).await?;
    answer.await.map_err(|_| STALE)
}
async fn bring(owner: &PasswordOwner, review: Review, newer: bool) -> Result<Source> {
    let (to, answer) = oneshot::channel();
    done(owner, PasswordAsk::Import(review, newer, to)).await?;
    answer.await.map_err(|_| STALE)
}

#[tokio::test]
async fn review_is_exact_and_cannot_overwrite_a_later_save_or_cross_profiles() {
    let dir = tempfile::tempdir().unwrap();
    let owner = new(dir.path(), ProfileId::generate(), System::new(true).keys);
    let other = new(dir.path(), ProfileId::generate(), System::new(true).keys);
    let source = dir.path().join("chosen.csv");
    std::fs::write(&source,"\u{feff}Title,URL,Username,Password,Notes,OTPAuth\r\nShop,https://shop.example/login,ana,\"=1,2\"\"3\n4\",note,\r\n").unwrap();
    let first = review(&owner, &source).await.unwrap();
    assert_eq!(first.counts.new, 1);
    assert!(owner.latest().value.logins.is_empty());
    assert!(bring(&other, first, false).await.is_err());
    let saved = bring(&owner, review(&owner, &source).await.unwrap(), false)
        .await
        .unwrap();
    let expected = typed(SHOP, "ana", "=1,2\"3\n4");
    assert_eq!(offered(&owner, expected.clone()).await, None);
    std::fs::rename(&source, dir.path().join("moved.csv")).unwrap();
    std::fs::write(&source,"name,url,username,password,note\nShop,https://shop.example,ana,two,\nShop,https://shop.example,ana,two,\nShop,https://shop.example@else.example,ana,two,\nShop,http://else.example,ana,two,\n").unwrap();
    assert!(done(&owner, PasswordAsk::Bin(saved)).await.is_err());
    assert!(source.is_file());
    let second = review(&owner, &source).await.unwrap();
    let c = second.counts;
    assert_eq!((c.new, c.different, c.same, c.unreadable), (0, 1, 1, 2));
    done(&owner, PasswordAsk::Keep(typed(SHOP, "bob", "three")))
        .await
        .unwrap();
    assert!(bring(&owner, second, true).await.is_err());
    bring(&owner, review(&owner, &source).await.unwrap(), false)
        .await
        .unwrap();
    assert_eq!(owner.latest().value.logins.len(), 3);
    assert_eq!(offered(&owner, expected.clone()).await, None);
    assert_eq!(offered(&owner, typed(SHOP, "ana", "two")).await, None);
    let target = dir.path().join("out.csv");
    let proof = System::new(true).prove("test").await.unwrap();
    let (to, escaped) = oneshot::channel();
    done(&owner, PasswordAsk::Export(target.clone(), proof, to))
        .await
        .unwrap();
    assert!(escaped.await.unwrap());
    let raw = std::fs::read_to_string(&target).unwrap();
    assert!(raw.contains("\"'=1,2") && !raw.contains("\"=1,2"));
    assert!(done(
        &owner,
        PasswordAsk::Export(target.clone(), proof, oneshot::channel().0)
    )
    .await
    .is_err());
    bring(&other, review(&other, &target).await.unwrap(), false)
        .await
        .unwrap();
    assert_eq!(offered(&other, expected).await, None);
    assert!(owner.drain().await && other.drain().await);
}

#[tokio::test]
async fn only_a_known_newer_password_replaces_an_existing_one_by_choice() {
    let dir = tempfile::tempdir().unwrap();
    let owner = new(dir.path(), ProfileId::generate(), System::new(true).keys);
    for (n, date) in [200, 100, 300, 0].into_iter().enumerate() {
        let path = dir.path().join(format!("{n}.csv"));
        std::fs::write(&path,format!("\"url\",\"username\",\"password\",\"timePasswordChanged\"\n\"https://shop.example\",\"ana\",\"sample{n}\",\"{date}\"")).unwrap();
        let check = review(&owner, &path).await.unwrap();
        bring(&owner, check, true).await.unwrap();
    }
    assert_eq!(owner.latest().value.logins.len(), 2);
    let id = owner.latest().value.logins[0].id;
    done(&owner, PasswordAsk::Remove(id)).await.unwrap();
    done(&owner, PasswordAsk::Restore(id)).await.unwrap();
    for n in [2, 3] {
        assert_eq!(
            offered(&owner, typed(SHOP, "ana", &format!("sample{n}"))).await,
            None
        );
    }
    assert!(owner.drain().await);
}

#[tokio::test]
async fn malformed_files_cannot_join_secrets_to_another_site_or_leave_diagnostics() {
    let dir = tempfile::tempdir().unwrap();
    let owner = new(dir.path(), ProfileId::generate(), System::new(true).keys);
    let path = dir.path().join("in.csv");
    let start = b"url,username,password\nhttps://shop.example,ana,";
    for bad in [
        b"\"fake\nhttps://other.example,b,other".as_slice(),
        b"\"fake\"extra",
        b"fake\xff",
        b"fake\0",
        &vec![b'f'; 16385],
        &b"fake\n".repeat(10001),
    ] {
        std::fs::write(&path, [start.as_slice(), bad].concat()).unwrap();
        assert!(review(&owner, &path)
            .await
            .is_err_and(|words| !words.contains("fake")));
    }
    assert!(owner.latest().value.logins.is_empty() && owner.drain().await);
}

#[tokio::test]
async fn undo_survives_another_account_but_cannot_restore_another_windows_removal() {
    let dir = tempfile::tempdir().unwrap();
    let owner = new(dir.path(), ProfileId::generate(), System::new(true).keys);
    done(&owner, PasswordAsk::Keep(typed(SHOP, "ana", "one")))
        .await
        .unwrap();
    done(&owner, PasswordAsk::Remove(1)).await.unwrap();
    done(&owner, PasswordAsk::Keep(typed(SHOP, "bob", "two")))
        .await
        .unwrap();
    done(&owner, PasswordAsk::Never(site(SHOP))).await.unwrap();
    assert_eq!(owner.latest().value.removed.as_ref().map(|l| l.id), Some(1));
    done(&owner, PasswordAsk::Restore(1)).await.unwrap();
    assert_eq!(owner.latest().value.logins.len(), 2);
    done(&owner, PasswordAsk::Remove(1)).await.unwrap();
    done(&owner, PasswordAsk::Remove(2)).await.unwrap();
    assert!(done(&owner, PasswordAsk::Restore(1)).await.is_err());
    done(&owner, PasswordAsk::Restore(2)).await.unwrap();
    assert_eq!(owner.latest().value.logins[0].name, "bob");
    assert!(owner.drain().await);
}

#[tokio::test]
async fn a_copy_that_keeps_none_says_so_and_leaves_what_was_kept() {
    let dir = tempfile::tempdir().unwrap();
    let id = ProfileId::generate();
    // From a build that did, whose key this one never asks for.
    let before = new(dir.path(), id, System::new(true).keys);
    done(
        &before,
        PasswordAsk::Keep(typed(SHOP, "ana@shop.example", "first")),
    )
    .await
    .unwrap();
    assert!(before.drain().await);
    let sealed = || std::fs::read(sealed::path(dir.path(), id)).unwrap();
    let kept = sealed();
    let owner = new(dir.path(), id, Arc::new(sealed::NoKeys));
    assert_eq!(owner.latest().value.lock, Lock::Off);
    let login = typed(SHOP, "ana@shop.example", "long-and-secret");
    for ask in [
        PasswordAsk::Open,
        PasswordAsk::Keep(login),
        PasswordAsk::Remove(1),
    ] {
        assert_eq!(done(&owner, ask).await, Err(crate::launch::NO_SECRETS));
    }
    assert_eq!(owner.latest().value.lock, Lock::Off);
    assert!(owner.drain().await);
    assert_eq!(sealed(), kept);
}
