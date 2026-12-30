//! What must never come to light, or never be lost by itself.
use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

/// A vault of this test's own. It counts every look.
#[derive(Default)]
struct MadeUp {
    key: Mutex<Option<Key>>,
    asked: AtomicUsize,
    closed: Mutex<bool>,
}

impl MadeUp {
    fn turn(&self) -> Result<MutexGuard<'_, Option<Key>>, Closed> {
        self.asked.fetch_add(1, Ordering::Relaxed);
        if *held(&self.closed) {
            return Err(Closed);
        }
        Ok(held(&self.key))
    }
    fn asked(&self) -> usize {
        self.asked.swap(0, Ordering::Relaxed)
    }
}

impl Vault for MadeUp {
    fn read(&self) -> Result<Option<Key>, Closed> {
        self.turn().map(|key| key.clone())
    }
    fn write(&self, key: &Key) -> Result<(), Closed> {
        *self.turn()? = Some(key.clone());
        Ok(())
    }
    fn remove(&self) -> Result<(), Closed> {
        *self.turn()? = None;
        Ok(())
    }
}

fn text(words: &str) -> New {
    New {
        content: Content::Text(words.into()),
        dress: vec![("public.html".into(), format!("<b>{words}</b>").into())],
        small: None,
        app: Some(("com.example.pens".into(), "Pens".into())),
        page: Some(("https://example.com/boots".into(), "Walking boots".into())),
        spot: Some(Spot {
            before: "for a".into(),
            text: words.into(),
            after: "walk".into(),
        }),
        shot: false,
        far: false,
    }
}

/// Every byte that lies anywhere below this folder.
fn lies(folder: &Path) -> Vec<u8> {
    lies_with_lock(folder, None)
}

fn lies_with_lock(folder: &Path, held_lock: Option<&Path>) -> Vec<u8> {
    let mut all = Vec::new();
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            all.extend(lies(&path));
        } else {
            all.extend(path.to_string_lossy().as_bytes());
            // Windows denies reads of the passing history's own empty lock.
            if cfg!(windows) && held_lock == Some(path.as_path()) {
                assert_eq!(path.metadata().unwrap().len(), 0);
                continue;
            }
            all.extend(std::fs::read(path).unwrap());
        }
    }
    all
}

fn says(all: &[u8], words: &str) -> bool {
    all.windows(words.len())
        .any(|part| part == words.as_bytes())
}

fn heads(list: &[Entry]) -> Vec<&str> {
    list.iter().map(|entry| entry.head.as_str()).collect()
}

#[test]
fn nothing_can_be_read_where_it_lies() {
    let folder = tempfile::tempdir().unwrap();
    let vault = Arc::new(MadeUp::default());
    let history = History::at(folder.path(), vault.clone());
    assert_eq!(history.keep(text("before")), None);
    assert!(history.turn_on());
    history.keep(text("a quiet room")).unwrap();
    let all = lies(folder.path());
    for words in ["quiet", "example", "Pens", "Walking", "html", "Text"] {
        assert!(!says(&all, words), "{words}");
    }
    // Another start finds it again, and asks for the key once.
    vault.asked();
    let again = History::at(folder.path(), vault.clone());
    let list = again.list();
    assert_eq!(heads(&list), ["a quiet room"]);
    let (content, dress) = again.whole(list[0].id).unwrap();
    assert_eq!(content, Content::Text("a quiet room".into()));
    assert_eq!(dress, text("a quiet room").dress);
    again.keep(text("another"));
    assert_eq!(vault.asked(), 1);
}

#[test]
fn turning_it_off_takes_the_key_and_the_files() {
    let folder = tempfile::tempdir().unwrap();
    let vault = Arc::new(MadeUp::default());
    let history = History::at(folder.path(), vault.clone());
    history.turn_on();
    history.keep(text("a quiet room")).unwrap();
    let copy = std::fs::read(folder.path().join("clipboard/heads-0")).unwrap();
    let old = held(&vault.key).clone().unwrap();
    assert!(history.clear());
    // What somebody copied before doesn't open with what is there now.
    let new = held(&vault.key).clone().unwrap();
    assert!(*new != *old);
    std::fs::write(folder.path().join("clipboard/heads-0"), &copy).unwrap();
    assert!(history.list().is_empty());
    assert!(history.turn_off());
    assert!(held(&vault.key).is_none());
    assert!(!folder.path().join("clipboard/heads-0").exists());
    assert_eq!(history.stand(), Stand::Off);
    assert_eq!(history.keep(text("after")), None);
}

#[test]
fn a_secret_is_never_written_and_goes_by_itself() {
    let folder = tempfile::tempdir().unwrap();
    let vault = Arc::new(MadeUp::default());
    let history = History::at(folder.path(), vault);
    history.turn_on();
    let before = lies(folder.path());
    let secret = "hR7$kq!2Lm";
    let id = history.keep_at(text(secret), 1000).unwrap();
    assert_eq!(lies(folder.path()), before);
    let list = history.list_at(2000);
    assert_eq!((list[0].kind, list[0].head.as_str()), (Kind::Secret, ""));
    assert!(!format!("{list:?}").contains(secret));
    let over = 1000 + BRIEF.as_millis() as i64;
    assert_eq!(history.list_at(over - 1).len(), 1);
    assert!(history.list_at(over).is_empty());
    assert_eq!(history.whole(id), None);
    // The person can keep it, and then it is sealed like all the rest.
    let id = history.keep(text(secret)).unwrap();
    history.keep_held(id).unwrap();
    assert_eq!(heads(&history.list()), [secret]);
    assert!(!says(&lies(folder.path()), secret));
}

#[test]
fn a_closed_vault_is_asked_once_and_nothing_is_kept() {
    let folder = tempfile::tempdir().unwrap();
    let vault = Arc::new(MadeUp::default());
    History::at(folder.path(), vault.clone()).turn_on();
    *held(&vault.closed) = true;
    vault.asked();
    let history = History::at(folder.path(), vault.clone());
    let before = lies(folder.path());
    for words in ["one", "two", "three"] {
        assert_eq!(history.keep(text(words)), None);
        assert!(history.list().is_empty());
    }
    assert_eq!(vault.asked(), 1);
    assert!(matches!(history.stand(), Stand::Shut(_)));
    assert_eq!(lies(folder.path()), before);
    assert!(!history.try_again());
    assert_eq!(vault.asked(), 1);
    *held(&vault.closed) = false;
    assert!(history.try_again());
    assert!(history.keep(text("four")).is_some());
}

/// A copy that is thrown away asks nobody for a key, lies sealed on the disk
/// and is gone when it quits, or at the next start when it couldn't.
#[test]
fn a_passing_history_goes_with_the_program() {
    let all = tempfile::tempdir().unwrap();
    let history = History::passing_in(all.path());
    assert!(history.passes() && history.turn_on());
    history.keep(text("a quiet room")).unwrap();
    assert_eq!(heads(&history.list()), ["a quiet room"]);
    let lock = history.folder().with_extension("lock");
    let there = lies_with_lock(all.path(), Some(&lock));
    assert!(!says(&there, "quiet") && !says(&there, "walk"));
    // Another start leaves alone what is still in use.
    let other = History::passing_in(all.path());
    assert_eq!(heads(&history.list()), ["a quiet room"]);
    history.end();
    assert!(!history.folder().exists());
    assert_eq!(history.keep(text("after")), None);
    drop(other);
    assert_eq!(std::fs::read_dir(all.path()).unwrap().count(), 0);
    // What a crash left has a lock that nobody holds.
    let left = all.path().join("00ff");
    std::fs::create_dir(&left).unwrap();
    std::fs::write(left.join("2.body"), "x").unwrap();
    std::fs::write(all.path().join("00ff.lock"), "").unwrap();
    std::fs::create_dir(all.path().join("not ours")).unwrap();
    safe::sweep(all.path());
    assert!(!left.exists() && all.path().join("not ours").exists());
}

/// A picture comes back as it was, its words are read once, and it goes when
/// there is no more room.
#[test]
fn pictures_come_back_whole_and_make_room() {
    let folder = tempfile::tempdir().unwrap();
    let history = History::at(folder.path(), Arc::new(MadeUp::default()));
    history.turn_on();
    assert!(history.keep_for(ALWAYS) && history.room_for(ROOMS[0]));
    assert!(!history.room_for(1));
    let picture = |n: u8| Big::from(vec![n; 100 << 20]);
    let one = New {
        small: Some((vec![1, 2], [40, 30])),
        shot: true,
        ..New::of(Content::Picture(picture(1)))
    };
    let one = history.keep_at(one, 1).unwrap();
    assert_eq!(history.whole(one).unwrap().0, Content::Picture(picture(1)));
    assert_eq!(&*history.small(one).unwrap(), [1, 2]);
    assert_eq!(history.unread().unwrap().0, one);
    assert!(history.has_words(one, "a menu".into()));
    assert_eq!(history.unread(), None);
    let two = history
        .keep_at(New::of(Content::Picture(picture(2))), 2)
        .unwrap();
    assert_eq!(history.used(), (2, (200 << 20) + 2));
    history
        .keep_at(New::of(Content::Picture(picture(3))), 3)
        .unwrap();
    let left: Vec<u64> = history.list().iter().map(|entry| entry.id).collect();
    assert_eq!(left, [two + 1, two]);
    assert!(history.small(one).is_none() && history.whole(one).is_none());
}

#[test]
fn no_entry_can_stand_in_for_another() {
    let key = safe::new_key().unwrap();
    let sealed = safe::seal(&key, 7, Part::Body, b"words").unwrap();
    let open = |id, part, sealed: &[u8]| safe::open(&key, id, part, sealed).is_some();
    assert!(open(7, Part::Body, &sealed));
    assert!(!open(8, Part::Body, &sealed));
    assert!(!open(7, Part::Head, &sealed));
    for at in 0..sealed.len() {
        let mut other = sealed.clone();
        other[at] ^= 1;
        assert!(!open(7, Part::Body, &other), "{at}");
    }
    assert_ne!(*sealed, *safe::seal(&key, 7, Part::Body, b"words").unwrap());
}

#[test]
fn old_things_go_and_pinned_ones_stay() {
    let folder = tempfile::tempdir().unwrap();
    let history = History::at(folder.path(), Arc::new(MadeUp::default()));
    history.turn_on();
    history.keep_for(7);
    let pinned = history.keep_at(text("pinned"), 1000).unwrap();
    assert!(history.pin(pinned, true));
    let old = history.keep_at(text("old"), 1000).unwrap();
    history.keep_at(text("new"), 5 * DAY).unwrap();
    // Copied again, it is new again and there once.
    assert!(history.keep_at(text("new"), 6 * DAY).is_some());
    assert_eq!(heads(&history.list_at(8 * DAY)), ["new", "pinned"]);
    let file = folder.path().join(format!("clipboard/{old}.body"));
    assert!(!file.exists());
    let app = ("com.example.pens".to_owned(), "Pens".to_owned());
    history.never_from(app, true);
    assert_eq!(history.keep(text("from pens")), None);
}

/// Whatever the rules say, also those that an older version wrote.
#[test]
fn nothing_is_kept_from_an_app_for_passwords() {
    let history = History::passing();
    history.turn_on();
    let app = "com.apple.Passwords";
    history.never_from((app.to_owned(), "Passwords".to_owned()), false);
    assert!(
        !history.takes_from(Some(app)) && !history.takes_from(Some("com.apple.KeychainAccess"))
    );
    assert!(history.takes_from(Some("com.example.pens")));
}

/// A link that lets somebody in is held like a secret, and says where it goes.
#[test]
fn a_link_with_a_secret_in_it_is_never_written() {
    let folder = tempfile::tempdir().unwrap();
    let history = History::at(folder.path(), Arc::new(MadeUp::default()));
    history.turn_on();
    let before = lies(folder.path());
    let link = "https://www.example.com/in?token=a8Kd03LmQ2";
    let id = history.keep(text(link)).unwrap();
    assert_eq!(lies(folder.path()), before);
    let list = history.list();
    assert_eq!(
        (list[0].kind, list[0].head.as_str()),
        (Kind::Secret, "example.com")
    );
    assert!(!format!("{list:?}").contains("a8Kd"));
    history.keep_held(id).unwrap();
    assert_eq!(history.list()[0].kind, Kind::Link);
}

/// Some of many go, some change, and another start finds the rest in order.
#[test]
fn a_change_among_many_leaves_the_others() {
    let folder = tempfile::tempdir().unwrap();
    let vault = Arc::new(MadeUp::default());
    let history = History::at(folder.path(), vault.clone());
    history.turn_on();
    let ids: Vec<u64> = (0..40)
        .map(|n| history.keep_at(text(&format!("words {n}")), n).unwrap())
        .collect();
    assert!(history.forget(ids[7]));
    history.pin(ids[20], true);
    history.keep_at(text("words 3"), 50).unwrap();
    let list = History::at(folder.path(), vault).list_at(60);
    let mut left: Vec<i64> = (0..40).filter(|n| ![3, 7].contains(n)).rev().collect();
    left.insert(0, 3);
    let left: Vec<String> = left.iter().map(|n| format!("words {n}")).collect();
    assert_eq!(heads(&list), left);
    assert!(list
        .iter()
        .all(|entry| entry.pinned == (entry.id == ids[20])));
}

#[test]
fn what_is_brought_has_a_name_stays_and_comes_after_what_was_copied() {
    let folder = tempfile::tempdir().unwrap();
    let history = History::at(folder.path(), Arc::new(MadeUp::default()));
    assert!(history.turn_on());
    history.keep_at(text("just now"), now());
    let own = |name: &str, short: &str, words: &str| (name.into(), short.into(), words.into());
    let all = vec![
        own("Address", ";a", "Harbour Street 12"),
        own("Greeting", "", "just now"),
        own("Key", "", "sk-proj-4fKq9ZtX2mVb7LsP0dRwYc1N8hUeJ3aG"),
    ];
    assert_eq!(history.bring(all), Some(2));
    let list = history.list();
    assert_eq!(heads(&list), ["just now", "Harbour Street 12"]);
    assert!(list.iter().all(|one| one.pinned));
    assert_eq!(list[1].called, Some(("Address".into(), ";a".into())));
    // Copied again, it is still the same one and keeps its name.
    history.keep_at(text("Harbour Street 12"), now() + 1);
    let list = history.list();
    assert_eq!(list[0].called, Some(("Address".into(), ";a".into())));
    assert_eq!(list.len(), 2);
}
