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
