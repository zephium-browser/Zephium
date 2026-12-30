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
            "Downloads",
            "Ads Manager",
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

/// Letters in the middle of a word only count when nothing begins with them.
#[test]
fn a_word_is_found_from_its_beginning() {
    let person = Person::new();
    let names = |words| {
        let rows = person.list(words).rows;
        rows.into_iter().map(|row| row.name).collect::<Vec<_>>()
    };
    let ads = names("ads");
    assert!(ads.contains(&"Ads Manager".into()), "{ads:?}");
    assert!(!ads.contains(&"Downloads".into()), "{ads:?}");
    assert!(names("nloads").contains(&"Downloads".into()));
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

/// Questions as they are typed, with what must be first. The person has the
/// apps, workspaces, notes and pages of an ordinary week.
#[test]
fn twenty_questions_have_the_right_first_answer() {
    let mut person = Person::new();
    let app = |name: &str, worth| Thing::new(What::App(name.to_lowercase()), name, worth);
    let id = ResourceId::generate;
    person.named.0.clear();
    person.named.0.extend([
        app("Safari", 96.),
        app("System Settings", 90.),
        app("Visual Studio Code", 96.),
        app("Notes", 84.),
        app("Music", 90.),
        app("Calendar", 96.),
        app("Mail", 96.),
        app("Calculator", 60.),
        Thing::new(
            What::Workspace(WorkspaceId::generate()),
            "Trip to Lisbon",
            30.,
        ),
        Thing::new(What::Workspace(WorkspaceId::generate()), "Kitchen", 30.),
        Thing::new(What::Note(id()), "Notes from the call with Ana", 14.),
        Thing::new(What::Note(id()), "Rental contract", 14.),
        Thing::new(What::Task(id()), "Call Ana", 12.),
        Thing::new(What::Task(id()), "Pay the rent", 12.),
        Thing::new(What::Command("dark"), "Dark mode", 20.).turns(true),
        Thing::new(What::Command("blocker"), "Block ads and trackers", 20.)
            .also("ad blocker")
            .turns(true),
        Thing::new(What::Command("hour"), "Clear the last hour", 20.).also("delete history"),
        Thing::new(What::Command("settings"), "Zephium Settings", 20.).also("preferences"),
        Thing::new(What::File("/x/Lisbon".into()), "Lisbon", 20.),
        Thing::new(
            What::File("/x/Rental contract.pdf".into()),
            "Rental contract.pdf",
            20.,
        ),
    ]);
    let mut rows: Vec<_> = (0..9)
        .map(|_| visit("https://food.example/lisbon", "Where to eat in Lisbon"))
        .collect();
    rows.extend((0..30).map(|_| visit("https://codeberg.example/", "Codeberg")));
    rows.extend((0..30).map(|_| visit("https://github.com/", "GitHub")));
    rows.push(visit("https://kitchens.example/oak", "Oak kitchen fronts"));
    person.memory = Memory::new(rows, []);
    for _ in 0..2 {
        person.habits.learn("tr", "app:music", NOW);
    }
    assert!(person
        .habits
        .give("st", "app:system settings", "System Settings"));

    for (typed, first) in [
        ("lisbon", "Trip to Lisbon"),
        ("lisb", "Trip to Lisbon"),
        ("code", "Visual Studio Code"),
        ("vsc", "Visual Studio Code"),
        ("cal", "Calendar"),
        ("calc", "Calculator"),
        ("notes", "Notes"),
        ("ana", "Call Ana"),
        ("call", "Call Ana"),
        ("rent", "Pay the rent"),
        ("contract", "Rental contract"),
        ("kitchen", "Kitchen"),
        ("oak", "Oak kitchen fronts"),
        ("git", "GitHub"),
        ("dark", "Dark mode"),
        ("ad blocker", "Block ads and trackers"),
        ("turn off blocker", "Block ads and trackers"),
        ("clear last hour", "Clear the last hour"),
        ("settings", "System Settings"),
        ("tr", "Music"),
        ("st", "System Settings"),
        // Never visited, and nothing of their own.
        ("spotify", "Spotify"),
    ] {
        let list = person.list(typed);
        let web = usize::from(matches!(list.rows[0].what, What::Search { .. }));
        assert_eq!(list.rows[web].name, first, "{typed}");
        // Return goes there: only a page read now and then waits below the
        // search of the web.
        assert_eq!(web, usize::from(typed == "oak"), "{typed}");
    }
    let off = person.list("turn off blocker");
    assert_eq!(off.rows[0].what, What::Turn("blocker", false));
    // A site nobody went to never completes what they typed while something
    // of theirs fits.
    let sites = person.list("code").rows;
    assert!(sites
        .iter()
        .all(|r| !matches!(r.what, What::Site(_)) || !r.goes));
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

/// Our own place stands with the program of its name, whoever is opened more
/// comes first, and a file comes after both.
#[test]
fn a_program_and_our_place_of_one_name_stand_together() {
    let mut person = Person::new();
    let id = ResourceId::generate;
    person.named.0.extend([
        Thing::new(What::Command("notes"), "Notes", 20.).also("my notes"),
        Thing::new(What::Command("time"), "Time", 20.).also("calendar"),
        Thing::new(What::App("calendar".into()), "Calendar", 84.),
        Thing::new(What::Note(id()), "Notes from the harbour", 14.),
        Thing::new(What::File("/x/notes".into()), "notes", 20.),
        Thing::new(What::File("/x/calendar.csv".into()), "calendar.csv", 20.),
    ]);
    let whats = |person: &Person, words| {
        let rows = person.list(words).rows;
        rows.into_iter().map(|row| row.what).collect::<Vec<_>>()
    };
    let (program, ours) = (What::App("notes".into()), What::Command("notes"));
    for words in ["not", "note", "notes"] {
        let rows = whats(&person, words);
        let at = rows.iter().position(|row| *row == program).unwrap();
        assert!(at == 0 || words != "notes");
        assert_eq!(rows.get(at + 1), Some(&ours), "{words}");
        let note = rows.iter().position(|row| matches!(row, What::Note(_)));
        let file = rows.iter().position(|row| matches!(row, What::File(_)));
        assert!(note < file, "{words}");
    }
    let rows = whats(&person, "calendar");
    let both = [What::App("calendar".into()), What::Command("time")];
    assert_eq!(rows[..2], both);
    for _ in 0..2 {
        person.habits.learn("no", "do:notes", NOW);
    }
    person.habits.learn("notes", "app:notes", NOW);
    assert_eq!(whats(&person, "notes")[..2], [ours, program]);
}
