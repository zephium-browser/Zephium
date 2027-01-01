use super::super::tests::{day, edit, setup};
use super::*;

const PAGE: &str = "https://secret.example/plan";

fn opens(store: &mut ProductStore, s: Scope, url: &str) -> CardId {
    let open = CanvasEdit::Intent(Intent::Open {
        origin: Origin::Field,
        content: Open::Page {
            url: url.into(),
            title: String::new(),
        },
    });
    made(&edit(store, s, open))
}

fn made(op: &Operation) -> CardId {
    let mut all = op.changes.iter();
    let card = all.find_map(|change| match change {
        Change::Card(_, id) => Some(*id),
        _ => None,
    });
    card.expect("a card")
}

fn there(store: &ProductStore, s: Scope) -> Vec<CardId> {
    store
        .db
        .prepare("SELECT card FROM placements WHERE workspace=?1 AND removed=0 ORDER BY ordinal")
        .unwrap()
        .query_map([s.workspace.unwrap().to_string()], |r| parse(r.get(0)?))
        .unwrap()
        .collect::<Result<_>>()
        .unwrap()
}

fn kept_of(store: &ProductStore, card: CardId) -> usize {
    store
        .db
        .query_row(
            "SELECT count(*) FROM step_changes WHERE instr(thing,?1)>0",
            [card.to_string()],
            |r| r.get(0),
        )
        .unwrap()
}

fn place(id: CardId, x: i32) -> CanvasEdit {
    let bounds = Bounds {
        x,
        y: 40,
        width: 280,
        height: 200,
    };
    CanvasEdit::Place(vec![(id, bounds)])
}

#[test]
fn what_is_forgotten_leaves_no_step() {
    let (_dir, mut store, s) = setup();
    let secret = opens(&mut store, s, PAGE);
    let other = opens(&mut store, s, "https://example.org/");
    let tie = Intent::Connect {
        from: other,
        to: secret,
        connected: true,
    };
    edit(&mut store, s, CanvasEdit::Intent(tie));
    edit(&mut store, s, place(secret, 900));
    edit(&mut store, s, CanvasEdit::Remove(vec![secret]));
    assert!(kept_of(&store, secret) > 2);
    let (taken, _) = store
        .with_records(false, |tx| {
            tx.forget_closed(&Forgotten::Site("secret.example".into()))
        })
        .unwrap();
    assert_eq!(kept_of(&store, secret), 0);
    assert!(kept_of(&store, other) > 0);
    // Nor does anything bring it back, until they take the forgetting back.
    for _ in 0..6 {
        edit(&mut store, s, CanvasEdit::Undo);
        edit(&mut store, s, CanvasEdit::Redo);
        assert!(!there(&store, s).contains(&secret));
    }
    store
        .with_records(false, |tx| tx.restore_closed(taken))
        .unwrap();
    let back = window::closed(&store.db, s.workspace.unwrap()).unwrap();
    assert!(back.iter().any(|page| page.card == secret));
}

#[test]
fn a_page_closed_in_private_leaves_no_step() {
    let (_dir, mut store, s) = setup();
    let page = opens(&mut store, s, PAGE);
    edit(&mut store, s, CanvasEdit::RemovePrivate(vec![page]));
    assert_eq!(kept_of(&store, page), 0);
    edit(&mut store, s, CanvasEdit::Undo);
    assert!(there(&store, s).is_empty());
}

#[test]
fn every_step_goes_back_and_comes_again() {
    let (_dir, mut store, s) = setup();
    let all: Vec<_> = (0..90)
        .map(|n| opens(&mut store, s, &format!("https://example.org/{n}")))
        .collect();
    for id in &all {
        edit(&mut store, s, place(*id, 100));
    }
    edit(&mut store, s, CanvasEdit::Remove(all[..40].to_vec()));
    let whole = state(&store, s);
    for _ in 0..181 {
        edit(&mut store, s, CanvasEdit::Undo);
    }
    assert!(there(&store, s).is_empty());
    // There is no more, and asking for it changes nothing.
    edit(&mut store, s, CanvasEdit::Undo);
    for _ in 0..181 {
        edit(&mut store, s, CanvasEdit::Redo);
    }
    assert_eq!(state(&store, s), whole);
}

/// Everything of the canvas that a person could tell apart.
fn state(store: &ProductStore, s: Scope) -> Vec<String> {
    store
        .db
        .prepare(
            "SELECT card||grouping||bounds||personal||removed||ordinal||kept
             FROM placements WHERE workspace=?1 ORDER BY card",
        )
        .unwrap()
        .query_map([s.workspace.unwrap().to_string()], |r| r.get(0))
        .unwrap()
        .collect::<Result<_>>()
        .unwrap()
}

#[test]
fn something_new_ends_what_could_come_again() {
    let (_dir, mut store, s) = setup();
    let first = opens(&mut store, s, "https://example.org/1");
    edit(&mut store, s, CanvasEdit::Undo);
    let second = opens(&mut store, s, "https://example.org/2");
    edit(&mut store, s, CanvasEdit::Redo);
    assert_eq!(there(&store, s), [second]);
    edit(&mut store, s, CanvasEdit::Undo);
    edit(&mut store, s, CanvasEdit::Redo);
    assert_eq!(there(&store, s), [second]);
    assert!(!there(&store, s).contains(&first));
}

#[test]
fn what_an_agent_did_is_not_what_they_take_back() {
    let (_dir, mut store, s) = setup();
    let mine = opens(&mut store, s, "https://example.org/1");
    let run = CanvasEdit::Intent(Intent::StartRun {
        owner: Owner::Agent,
        title: "Work".into(),
        cards: vec![],
    });
    let Change::Task(run) = edit(&mut store, s, run).changes[0] else {
        panic!("no run")
    };
    let base = store
        .with_records(false, |tx| tx.current_revision())
        .unwrap();
    store
        .with_records(true, |tx| {
            tx.set_by(Author::Run(run));
            tx.edit(s, base, day(), 123, place(mine, 700))
        })
        .unwrap();
    edit(&mut store, s, CanvasEdit::Undo);
    assert!(there(&store, s).is_empty(), "their own step was the page");
    let who: Vec<String> = store
        .db
        .prepare("SELECT DISTINCT who FROM steps ORDER BY who")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<Result<_>>()
        .unwrap();
    assert_eq!(who, ["person".to_owned(), format!("run:{run}")]);
}

#[test]
fn all_that_a_run_did_goes_back_at_once() {
    let (_dir, mut store, s) = setup();
    let mine = opens(&mut store, s, "https://example.org/1");
    edit(&mut store, s, place(mine, 100));
    let own = opens(&mut store, s, "https://example.org/2");
    let run = CanvasEdit::Intent(Intent::StartRun {
        owner: Owner::Agent,
        title: "Work".into(),
        cards: vec![],
    });
    let Change::Task(run) = edit(&mut store, s, run).changes[0] else {
        panic!("no run")
    };
    let does = |store: &mut ProductStore, change: CanvasEdit| {
        let base = store
            .with_records(false, |tx| tx.current_revision())
            .unwrap();
        store
            .with_records(true, |tx| {
                tx.set_by(Author::Run(run));
                tx.edit(s, base, day(), base + 100, change)
            })
            .unwrap()
    };
    does(&mut store, place(mine, 700));
    does(&mut store, CanvasEdit::Remove(vec![own]));
    // They moved one of them since, and that is where it stays.
    edit(&mut store, s, place(mine, 40));
    let after = state(&store, s);
    edit(&mut store, s, CanvasEdit::TakeBackRun(run));
    assert!(there(&store, s).contains(&own));
    let moved = state(&store, s);
    assert!(moved
        .iter()
        .any(|card| card.starts_with(&mine.to_string()) && card.contains("\"x\":40")));
    edit(&mut store, s, CanvasEdit::Undo);
    assert_eq!(state(&store, s), after);
}

#[test]
fn what_somebody_changed_since_stays() {
    let (_dir, mut store, s) = setup();
    let id = opens(&mut store, s, "https://example.org/1");
    edit(&mut store, s, place(id, 300));
    let base = store
        .with_records(false, |tx| tx.current_revision())
        .unwrap();
    store
        .with_records(true, |tx| {
            tx.set_by(Author::App);
            tx.edit(s, base, day(), 123, place(id, 500))
        })
        .unwrap();
    edit(&mut store, s, CanvasEdit::Undo);
    let card = canvas::card(&store.db, s.workspace.unwrap(), id);
    let bounds = card.unwrap().unwrap().bounds;
    // Where it lies now is not theirs to take back, but how high it was is.
    assert_eq!(bounds.x, 500);
}

#[test]
fn a_canvas_is_seen_and_brought_back_as_it_was() {
    let (_dir, mut store, s) = setup();
    let at = |store: &mut ProductStore, now: i64, change: CanvasEdit| {
        let base = store
            .with_records(false, |tx| tx.current_revision())
            .unwrap();
        store.edit(s, base, day(), now, change).unwrap()
    };
    let page = |n: u8| {
        CanvasEdit::Intent(Intent::Open {
            origin: Origin::Field,
            content: Open::Page {
                url: format!("https://example.org/{n}"),
                title: String::new(),
            },
        })
    };
    let (monday, tuesday, friday) = (1_000, 2_000, 5_000);
    let first = made(&at(&mut store, monday, page(1)));
    let second = made(&at(&mut store, monday, page(2)));
    at(&mut store, tuesday, place(second, 640));
    let then = state(&store, s);
    at(&mut store, friday, CanvasEdit::Remove(vec![first]));
    at(&mut store, friday, place(second, 80));
    let third = made(&at(&mut store, friday, page(3)));
    let (tell, was) = std::sync::mpsc::channel();
    let look = CanvasEdit::AsItWas(Some(tuesday), Box::new(move |was| tell.send(was).unwrap()));
    let before = state(&store, s);
    assert!(at(&mut store, 5_500, look).changes.is_empty());
    assert_eq!(state(&store, s), before);
    let was = was.recv().unwrap();
    let cards: Vec<_> = was
        .canvas
        .cards
        .iter()
        .map(|card| (card.id, card.bounds.x))
        .collect();
    assert_eq!(cards.len(), 2);
    assert!(cards.contains(&(second, 640)));
    assert!(cards.iter().any(|(id, _)| *id == first));
    let now = state(&store, s);
    at(&mut store, 6_000, CanvasEdit::GoBackTo(tuesday));
    let gone = |all: Vec<String>| -> Vec<String> {
        let third = third.to_string();
        all.into_iter().filter(|c| !c.starts_with(&third)).collect()
    };
    assert_eq!(gone(state(&store, s)), then);
    assert!(!there(&store, s).contains(&third));
    at(&mut store, 7_000, CanvasEdit::Undo);
    assert_eq!(state(&store, s), now);
}

#[test]
fn a_row_knows_when_somebody_was_last_at_it() {
    let (_dir, mut store, s) = setup();
    let hour = 3_600_000;
    let at = |store: &mut ProductStore, now: i64, change: CanvasEdit| {
        let base = store
            .with_records(false, |tx| tx.current_revision())
            .unwrap();
        store.edit(s, base, day(), now, change).unwrap()
    };
    let used = |store: &ProductStore, card: CardId| {
        let View::Snapshot(now) = store.read(s, day(), Query::Snapshot).unwrap() else {
            panic!()
        };
        let canvas = now.canvas.unwrap();
        let card = canvas.cards.iter().find(|c| c.id == card).unwrap();
        canvas.used.get(&card.group).copied()
    };
    let page = |n: u8| {
        CanvasEdit::Intent(Intent::Open {
            origin: Origin::Field,
            content: Open::Page {
                url: format!("https://example.org/{n}"),
                title: String::new(),
            },
        })
    };
    let first = made(&at(&mut store, hour, page(1)));
    let second = made(&at(&mut store, 2 * hour, page(2)));
    assert_eq!(used(&store, first), Some(hour));
    at(&mut store, 5 * hour, place(first, 640));
    assert_eq!(used(&store, first), Some(5 * hour));
    assert_eq!(used(&store, second), Some(2 * hour));
    // To look at it is enough, and it is no step they could take back.
    let steps = |store: &ProductStore| -> i64 {
        let count = "SELECT count(*) FROM steps";
        store.db.query_row(count, [], |r| r.get(0)).unwrap()
    };
    let before = steps(&store);
    at(&mut store, 9 * hour, CanvasEdit::Used(second));
    assert_eq!(used(&store, second), Some(9 * hour));
    at(&mut store, 9 * hour + 60_000, CanvasEdit::Used(second));
    assert_eq!(used(&store, second), Some(9 * hour));
    assert_eq!(steps(&store), before);
    // What the app does by itself is nobody's visit.
    at(
        &mut store,
        20 * hour,
        CanvasEdit::SuggestName("Plans".into()),
    );
    assert_eq!(used(&store, second), Some(9 * hour));
}

/// The steps of old days become one each. What was seen of them before is seen
/// after it, what is younger stays as it was, and forgetting still finds all.
#[test]
fn an_old_day_becomes_one_step_and_ends_as_it_ended() {
    const DAY: i64 = 24 * 3_600_000;
    let (_dir, mut store, s) = setup();
    let at = |store: &mut ProductStore, now: i64, change: CanvasEdit| {
        let base = store
            .with_records(false, |tx| tx.current_revision())
            .unwrap();
        store.edit(s, base, day(), now, change).unwrap()
    };
    let page = |url: &str| {
        CanvasEdit::Intent(Intent::Open {
            origin: Origin::Field,
            content: Open::Page {
                url: url.into(),
                title: String::new(),
            },
        })
    };
    let noon = |day: i64| 1_700_000_000_000 + day * DAY;
    let mut all = Vec::new();
    for day in 0..5 {
        for n in 0..3 {
            let url = format!("https://example.org/{day}/{n}");
            all.push(made(&at(&mut store, noon(day) + n * 1000, page(&url))));
        }
        let id = all[day as usize];
        at(&mut store, noon(day) + 10_000, place(id, 100 + day as i32));
        at(&mut store, noon(day) + 11_000, place(id, 700 + day as i32));
        at(
            &mut store,
            noon(day) + 12_000,
            CanvasEdit::Remove(vec![all[1]]),
        );
        at(&mut store, noon(day) + 13_000, CanvasEdit::Undo);
    }
    let secret = made(&at(&mut store, noon(5), page(PAGE)));
    at(&mut store, noon(5) + 1000, CanvasEdit::Remove(vec![secret]));
    at(&mut store, noon(95), place(all[2], 33));
    at(&mut store, noon(95) + 1000, place(all[2], 44));
    let was = |store: &mut ProductStore, then: i64| {
        let (tell, was) = std::sync::mpsc::channel();
        let look = CanvasEdit::AsItWas(Some(then), Box::new(move |was| tell.send(was).unwrap()));
        at(store, noon(96), look);
        let was = was.recv().unwrap();
        let cards = was.canvas.cards.iter().map(|c| (c.id, c.bounds.x));
        cards.collect::<Vec<_>>()
    };
    let before: Vec<_> = (0..6)
        .map(|day| was(&mut store, noon(day) + 20_000))
        .collect();
    let count = |store: &ProductStore| -> i64 {
        let all = "SELECT count(*) FROM steps";
        store.db.query_row(all, [], |r| r.get(0)).unwrap()
    };
    let (singles, closed) = (
        count(&store),
        window::closed(&store.db, s.workspace.unwrap())
            .unwrap()
            .len(),
    );
    // Four of the six days are older than ninety.
    let mut turns = 0;
    let due = loop {
        let now = noon(95) - DAY / 2;
        let next = store.with_records(false, |tx| tx.fold_steps(now)).unwrap();
        turns += 1;
        match next {
            Some(due) if due > now => break due,
            _ => assert!(turns < 20),
        }
    };
    assert!((noon(94)..noon(97)).contains(&due), "{due}");
    assert!((4..=6).contains(&turns), "{turns}");
    assert!(count(&store) < singles - 15);
    let after: Vec<_> = (0..6)
        .map(|day| was(&mut store, noon(day) + 20_000))
        .collect();
    assert_eq!(before, after);
    assert_eq!(
        window::closed(&store.db, s.workspace.unwrap())
            .unwrap()
            .len(),
        closed
    );
    // The younger ones go back one by one, and none of the old ones does.
    let x = |store: &ProductStore| -> i64 {
        let one = "SELECT bounds ->> '$.x' FROM placements WHERE card=?1";
        let id = all[2].to_string();
        store.db.query_row(one, [id], |r| r.get(0)).unwrap()
    };
    at(&mut store, noon(96), CanvasEdit::Undo);
    assert_eq!(x(&store), 33);
    for _ in 0..30 {
        at(&mut store, noon(96), CanvasEdit::Undo);
    }
    assert!(there(&store, s).contains(&all[0]));
    store
        .with_records(false, |tx| {
            tx.forget_closed(&Forgotten::Site("secret.example".into()))
        })
        .unwrap();
    assert_eq!(kept_of(&store, secret), 0);
}

/// A year in one workspace, which is more than anybody does in one: sixty
/// changes a day, most of them of where things lie.
#[test]
#[ignore = "measures a made-up year"]
fn a_year_of_steps() {
    use std::time::Instant;
    let (dir, mut store, s) = setup();
    let hour = 3_600_000;
    let mut all = Vec::new();
    let mut base = 0;
    let mut does = |store: &mut ProductStore, now: i64, change: CanvasEdit| {
        if base == 0 {
            base = store
                .with_records(false, |tx| tx.current_revision())
                .unwrap();
        }
        let op = store.edit(s, base, day(), now, change).unwrap();
        base = op.revision;
        op
    };
    let begun = Instant::now();
    for day in 0..365_i64 {
        for n in 0..60_i64 {
            let now = day * 24 * hour + n * 60_000;
            let change = match n {
                0..=2 => CanvasEdit::Intent(Intent::Open {
                    origin: Origin::Field,
                    content: Open::Page {
                        url: format!("https://example.org/{day}/{n}"),
                        title: String::new(),
                    },
                }),
                10..=11 if all.len() > 400 => {
                    CanvasEdit::Remove(vec![all.remove((day * n) as usize % 300)])
                }
                _ => {
                    let id = all[(day * 7 + n * 13) as usize % all.len()];
                    place(id, (day * 31 + n * 17) as i32 % 9_000)
                }
            };
            let opens = n < 3;
            let op = does(&mut store, now, change);
            if opens {
                all.push(made(&op));
            }
        }
    }
    let each = begun.elapsed() / (365 * 60);
    store
        .db
        .execute_batch("PRAGMA wal_checkpoint(TRUNCATE)")
        .unwrap();
    let size = |what: &str| -> i64 {
        let all = "SELECT coalesce(sum(pgsize),0) FROM dbstat WHERE name LIKE ?1";
        store.db.query_row(all, [what], |r| r.get(0)).unwrap_or(-1)
    };
    let (steps, whole) = (size("step%"), size("%"));
    let file = std::fs::read_dir(dir.path()).unwrap();
    let file: u64 = file.map(|f| f.unwrap().metadata().unwrap().len()).sum();
    println!("YEAR each edit {each:?}, steps {steps} of {whole} bytes, files {file} bytes");
    for (name, change) in [
        ("undo", CanvasEdit::Undo),
        ("redo", CanvasEdit::Redo),
        ("undo", CanvasEdit::Undo),
        (
            "last week",
            CanvasEdit::AsItWas(Some(358 * 24 * hour), Box::new(|_| ())),
        ),
        (
            "half a year ago",
            CanvasEdit::AsItWas(Some(180 * 24 * hour), Box::new(|_| ())),
        ),
        (
            "the first day",
            CanvasEdit::AsItWas(Some(24 * hour), Box::new(|_| ())),
        ),
        (
            "back to half a year ago",
            CanvasEdit::GoBackTo(180 * 24 * hour),
        ),
    ] {
        let begun = Instant::now();
        does(&mut store, 366 * 24 * hour, change);
        println!("YEAR {name} {:?}", begun.elapsed());
    }
    let begun = Instant::now();
    let gone = store.with_records(false, |tx| {
        tx.forget_closed(&Forgotten::Site("example.org".into()))
    });
    let gone = gone.unwrap().0.len();
    println!("YEAR forget {gone} steps {:?}", begun.elapsed());
}

#[test]
fn a_canvas_is_found_as_they_left_it() {
    let (_dir, mut store, s) = setup();
    let hour = 3_600_000;
    let at = |store: &mut ProductStore, now: i64, change: CanvasEdit| {
        let base = store
            .with_records(false, |tx| tx.current_revision())
            .unwrap();
        store.edit(s, base, day(), now, change)
    };
    let look = |store: &mut ProductStore, when: Option<i64>| {
        let (tell, was) = std::sync::mpsc::channel();
        let look = CanvasEdit::AsItWas(when, Box::new(move |was| tell.send(was).unwrap()));
        at(store, 90 * hour, look).map(|_| was.recv().unwrap())
    };
    let page = opens(&mut store, s, "https://example.org/1");
    // They never were away, so there is nothing they left.
    assert!(look(&mut store, None).is_err());
    for (now, x) in [(10, 100), (11, 200), (30, 300), (31, 400), (60, 500)] {
        at(&mut store, now * hour, place(page, x)).unwrap();
    }
    let was = look(&mut store, None).unwrap();
    assert_eq!(was.left, [101, 11 * hour, 31 * hour]);
    assert_eq!((was.at, was.canvas.cards[0].bounds.x), (31 * hour, 400));
    let was = look(&mut store, Some(11 * hour)).unwrap();
    assert_eq!(was.canvas.cards[0].bounds.x, 200);
}

#[test]
fn what_a_search_showed_goes_with_its_time_and_its_sites() {
    use zephium_core::product::FoundPicture;
    let (_dir, mut store, mut s) = setup();
    let named = CanvasEdit::Intent(Intent::CreateWorkspace("Boats".into()));
    s.workspace = edit(&mut store, s, named).workspace;
    let first = opens(&mut store, s, "https://example.org/a");
    let asks = CanvasEdit::Intent(Intent::Open {
        origin: Origin::Field,
        content: Open::Search("Kraków".into()),
    });
    let second = made(&edit(&mut store, s, asks));
    let picture = |page: Option<&str>| FoundPicture {
        name: "The harbour".into(),
        page: page.map(str::to_owned),
        body: vec![7; 64],
    };
    let keep = |store: &mut ProductStore, card: CardId, seen: i64| {
        let all = [
            picture(Some("https://one.example/a")),
            picture(Some("https://two.example/b")),
            picture(None),
        ];
        store
            .with_records(false, |tx| tx.keep_found(card, seen, &all))
            .unwrap();
    };
    let left = |store: &mut ProductStore, card: CardId| {
        let all = store.with_records(false, |tx| tx.found_pictures(card));
        all.unwrap().into_iter().map(|p| p.page).collect::<Vec<_>>()
    };
    let forget = |store: &mut ProductStore, which: Forgotten| {
        store
            .with_records(false, |tx| tx.forget_seen(&which))
            .unwrap();
    };
    keep(&mut store, first, 100);
    keep(&mut store, second, 900);
    assert_eq!(left(&mut store, first).len(), 3);
    // The workspace is known by what it is called after, or else by the first.
    let sign = |store: &ProductStore| {
        let all = super::super::tests::snapshot(store, s, day()).active;
        let here = all.iter().find(|w| Some(w.id) == s.workspace);
        here.and_then(|w| w.found)
    };
    assert_eq!(sign(&store), Some(first));
    for (name, known) in [("Ola moves to Kraków", second), ("Ola moves", first)] {
        let named = Intent::RenameWorkspace(name.into());
        edit(&mut store, s, CanvasEdit::Intent(named));
        assert_eq!(sign(&store), Some(known));
    }
    forget(&mut store, Forgotten::Between(50, 200));
    assert!(left(&mut store, first).is_empty());
    assert_eq!(left(&mut store, second).len(), 3);
    // Nobody knows where the last one is from, and it goes with any site.
    forget(&mut store, Forgotten::Site("one.example".into()));
    assert_eq!(
        left(&mut store, second),
        [Some("https://two.example/b".to_owned())]
    );
    // Asked again, it has what it shows now.
    keep(&mut store, second, 950);
    assert_eq!(left(&mut store, second).len(), 3);
    forget(&mut store, Forgotten::All);
    assert!(left(&mut store, second).is_empty());
}
