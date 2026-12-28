//! One list for all of it, in the order a person expects.
use zephium_core::{
    product::{CardId, FieldEntry, FieldTarget, ProfileId, ResourceId, SpaceId, WorkspaceId},
    search::{SearchEngine, ShortcutRegistry},
};
use zephium_find::{
    everywhere, habits::Moment, words::Reader, Habits, List, Memory, Named, Sources, Thing, What,
};

fn reader() -> Reader {
    let shortcuts = ShortcutRegistry::default();
    let engine = SearchEngine::DuckDuckGo;
    Reader::new(ProfileId::generate(), shortcuts, engine, String::new())
}

fn visit(url: &str, title: &str) -> FieldEntry {
    FieldEntry {
        title: title.into(),
        address: url.into(),
        target: FieldTarget::History,
    }
}

const NOW: Moment = Moment {
    hour: 500_000,
    of_day: 10,
};

struct Person {
    memory: Memory,
    named: Named,
    habits: Habits,
}

impl Person {
    fn new() -> Self {
        let card = FieldTarget::Card(
            SpaceId::generate(),
            WorkspaceId::generate(),
            CardId::generate(),
        );
        let mut rows = vec![FieldEntry {
            title: "Whiplash (2014 film)".into(),
            address: "https://films.example/Whiplash".into(),
            target: card,
        }];
        rows.extend((0..40).map(|n| visit("https://github.com/", &format!("GitHub {n}"))));
        rows.extend((0..30).map(|_| visit("https://films.example/cast", "Whiplash, the cast")));
        rows.push(visit(
            "https://blog.example/rust-lifetimes",
            "Rust lifetimes explained",
        ));
        let apps = [
            "Safari",
            "System Settings",
            "Visual Studio Code",
            "Notes",
            "Music",
        ];
        let app = |name: &&str| Thing::new(What::App(name.to_lowercase()), *name, 44.);
        Self {
            memory: Memory::new(rows, []),
            named: Named(apps.iter().map(app).collect()),
            habits: Habits::default(),
        }
    }
    fn list(&self, words: &str) -> List {
        let sources = Sources {
            memory: Some(&self.memory),
            named: &[&self.named],
            habits: Some(&self.habits),
            now: NOW,
            here: None,
            front: None,
            room: &|_| Some("Films".into()),
        };
        everywhere(words, &reader(), &sources, 40)
    }
    fn first(&self, words: &str) -> (String, List) {
        let list = self.list(words);
        (list.rows[0].name.clone(), list)
    }
}

#[test]
fn the_likely_thing_is_first_and_the_web_is_never_far() {
    let mut person = Person::new();
    let (first, list) = person.first("saf");
    assert_eq!(first, "Safari");
    assert!(list.web.is_some());
    assert_eq!(person.first("vsc").0, "Visual Studio Code");
    assert_eq!(person.first("git").1.rows[0].detail, "github.com");
    assert_eq!(
        person.first("whip").1.rows[0].tag.as_deref(),
        Some("Open in Films")
    );
    assert_eq!(person.first("safrai").0, "Safari");
    // Something read once is no reason not to search.
    let list = person.list("rust lifetimes");
    assert!(matches!(list.rows[0].what, What::Search { .. }));
    assert_eq!(list.rows[1].name, "Rust lifetimes explained");
    assert!(list.web.is_none());
    // Whole addresses and sums own Return.
    assert_eq!(
        person.first("blog.example/rust-lifetimes").0,
        "Rust lifetimes explained"
    );
    assert!(matches!(
        person.list("12 * 12").rows[0].what,
        What::Answer(_)
    ));
    assert!(
        matches!(&person.list("new task Call Ana").rows[0].what, What::NewTask(t) if t == "Call Ana")
    );
    // What a person picks for a word is what the word means, whatever its name.
    for _ in 0..2 {
        person.habits.learn("ed", "app:visual studio code", NOW);
    }
    assert_eq!(person.first("ed").0, "Visual Studio Code");
    assert!(!person
        .list("x")
        .rows
        .iter()
        .any(|r| r.name.contains("Visual")));
}

#[test]
#[ignore = "measures"]
fn cost_of_a_letter() {
    let words = [
        "garden", "letters", "coast", "walking", "report", "music", "paper", "winter", "review",
        "station", "bridge", "summer", "notes", "camera", "table", "kitchen",
    ];
    let name = |n: usize| {
        let word = |k: usize| words[(n / k + n * 7 / (k + 1)) % words.len()];
        format!("{} {} {n}", word(1), word(16))
    };
    let rows = (0..20_000).map(|n| {
        let host = words[n % 13];
        visit(
            &format!(
                "https://www.{host}{}.example/{}/{n}",
                n % 700,
                words[n % 16]
            ),
            &name(n),
        )
    });
    let began = std::time::Instant::now();
    let memory = Memory::new(rows, []);
    println!("read {} pages in {:?}", memory.len(), began.elapsed());
    let things = |many: usize, what: fn(usize) -> What| {
        Named(
            (0..many)
                .map(|n| Thing::new(what(n), name(n), 20.))
                .collect(),
        )
    };
    let apps = things(500, |n| What::App(n.to_string()));
    let notes = things(2_000, |_| What::Note(ResourceId::generate()));
    let mut habits = Habits::default();
    for n in 0..900 {
        habits.learn(&name(n)[..n % 6 + 1], &format!("app:{n}"), NOW);
    }
    let sources = Sources {
        memory: Some(&memory),
        named: &[&apps, &notes],
        habits: Some(&habits),
        now: NOW,
        here: None,
        front: None,
        room: &|_| None,
    };
    let reader = reader();
    for typed in [
        "g",
        "ga",
        "gar",
        "garden",
        "garden win",
        "e",
        "zz",
        "how do bridges stand",
    ] {
        let mut times: Vec<_> = (0..40)
            .map(|_| {
                let began = std::time::Instant::now();
                std::hint::black_box(everywhere(typed, &reader, &sources, 40));
                began.elapsed()
            })
            .collect();
        times.sort();
        let rows = everywhere(typed, &reader, &sources, 40).rows.len();
        println!(
            "{typed:22} median {:?} worst {:?} rows {rows}",
            times[20], times[39]
        );
    }
}
