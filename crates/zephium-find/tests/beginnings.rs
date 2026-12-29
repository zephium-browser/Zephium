//! What must come first when somebody begins to type, over the apps, pages,
//! notes and files of an ordinary week. Each is read twice: typed at once, and
//! letter by letter, as it happens.

use zephium_core::{
    bookmarks::BookmarkEntry,
    product::{CardId, FieldEntry, FieldTarget, ProfileId, ResourceId, SpaceId, WorkspaceId},
    search::{SearchEngine, ShortcutRegistry},
};
use zephium_find::{
    everywhere, habits::Moment, steady, words::Reader, Found, Habits, Memory, Named, Sources,
    Thing, What,
};

const NOW: Moment = Moment {
    hour: 500_000,
    of_day: 10,
};
/// Nothing of theirs is meant.
const WEB: &str = "the web";

struct Week {
    memory: Memory,
    named: Named,
    habits: Habits,
    reader: Reader,
}

fn visits(many: usize, url: &str, title: &str) -> impl Iterator<Item = FieldEntry> {
    let visit = FieldEntry {
        title: title.into(),
        address: url.into(),
        target: FieldTarget::History,
    };
    std::iter::repeat_n(visit, many)
}

impl Week {
    fn new() -> Self {
        let trip = WorkspaceId::generate();
        let open = FieldEntry {
            title: "Four days on the coast".into(),
            address: "https://farpost.example/four-days".into(),
            target: FieldTarget::Card(SpaceId::generate(), trip, CardId::generate()),
        };
        let pages = std::iter::once(open)
            .chain(visits(
                9,
                "https://handbook.example/rust",
                "Rust by example",
            ))
            .chain(visits(30, "https://ferrytimes.example/", "Ferry times"))
            .chain(visits(12, "https://recipes.example/", "Recipes"))
            .chain(visits(
                1,
                "https://blog.example/dark-matter",
                "Dark matter, explained",
            ));
        let kept = BookmarkEntry {
            id: 1,
            parent: None,
            index: 0,
            url: Some("https://store.example/low".into()),
            title: "Walking boots, low".into(),
            added_at: 0,
        };
        let app = |(name, worth): (&str, f32)| {
            Thing::new(What::App(name.to_lowercase()), name, 84. + worth)
        };
        let apps = [
            ("Lantern", 12.),
            ("Calendar", 12.),
            ("Calculator", -24.),
            ("Mail", 12.),
            ("Music", 6.),
            ("Messages", 6.),
            ("Maps", 0.),
            ("Notes", 0.),
            ("Photos", 0.),
            ("Preview", 0.),
            ("Podcasts", -24.),
            ("Terminal", 12.),
            ("Reminders", 0.),
            ("System Settings", 6.),
            ("Recorder", -24.),
            ("Sketchbook", 12.),
        ];
        let rooms = ["Trip to the coast", "Kitchen", "Harbour house"];
        let notes = ["What to pack for the coast", "Questions for the landlord"];
        let tasks = ["Call the harbour office", "Send Maya the plan"];
        let files = [
            "Lease, Harbour Row.pdf",
            "Report for spring.pdf",
            "Restaurant list.numbers",
            "Print order.pdf",
        ];
        let commands: &[(&'static str, &str, &[&str])] = &[
            ("dark", "Dark mode", &["night mode", "dark appearance"]),
            ("light", "Light mode", &["day mode", "light appearance"]),
            (
                "reopen",
                "Reopen closed page",
                &["undo close", "reopen tab", "restore page"],
            ),
            (
                "hour",
                "Clear the last hour",
                &["delete history", "clear history"],
            ),
            ("page", "New page", &["new tab", "new card", "open a page"]),
            ("note", "New note", &["write a note", "create note"]),
            ("notes", "Notes", &["my notes", "notebook"]),
            ("tasks", "Tasks", &["to do", "todo", "reminders"]),
            (
                "copied",
                "Clipboard",
                &["clipboard history", "copied", "paste"],
            ),
            ("focus", "Focus", &["pomodoro", "timer", "deep work"]),
            ("print", "Print the page", &["save as pdf"]),
            ("reload", "Reload the page", &["refresh"]),
            (
                "reader",
                "Read without distractions",
                &["reader mode", "reading view"],
            ),
            ("lock", "Lock the screen", &["lock computer", "lock"]),
            ("sleep", "Put the computer to sleep", &["sleep", "suspend"]),
            ("privacy", "Privacy settings", &["clear cookies"]),
            ("preferences", "Zephium settings", &["preferences"]),
            ("wifi", "Wi-Fi", &["wifi", "network"]),
            ("bluetooth", "Bluetooth", &["headphones"]),
        ];
        let mut named: Vec<_> = apps.into_iter().map(app).collect();
        let room = |name: &str| Thing::new(What::Workspace(WorkspaceId::generate()), name, 30.);
        named.extend(rooms.map(room));
        named.extend(notes.map(|name| Thing::new(What::Note(ResourceId::generate()), name, 14.)));
        named.extend(tasks.map(|name| Thing::new(What::Task(ResourceId::generate()), name, 12.)));
        named.extend(files.map(|name| Thing::new(What::File(format!("/x/{name}")), name, 20.)));
        named.extend(commands.iter().map(|(id, name, also)| {
            let thing = Thing::new(What::Command(id), *name, 20.);
            also.iter().fold(thing, |thing, name| thing.also(name))
        }));
        Self {
            memory: Memory::new(pages, [kept]),
            named: Named(named),
            habits: Habits::default(),
            reader: Reader::new(
                ProfileId::generate(),
                ShortcutRegistry::default(),
                SearchEngine::DuckDuckGo,
                String::new(),
            ),
        }
    }

    fn with(mut self, thing: Thing) -> Self {
        self.named.0.push(thing);
        self
    }

    fn rows(&self, words: &str) -> Vec<Found> {
        let sources = Sources {
            memory: Some(&self.memory),
            named: &[&self.named],
            habits: Some(&self.habits),
            now: NOW,
            here: None,
            front: None,
            room: &|_| Some("Trip to the coast".into()),
        };
        everywhere(words, &self.reader, &sources, 12).rows
    }

    /// What is first after these words, typed at once and letter by letter.
    fn first(&self, words: &str) -> [String; 2] {
        let mut rows = Vec::new();
        for (at, c) in words.char_indices() {
            rows = steady(&rows, self.rows(&words[..at + c.len_utf8()]));
        }
        [self.rows(words), rows].map(|rows| match rows.first() {
            Some(row) if !matches!(row.what, What::Search { .. }) => row.name.clone(),
            _ => WEB.to_owned(),
        })
    }
}

#[test]
fn sixty_beginnings_have_the_right_first_thing() {
    let week = Week::new();
    let all = [
        ("l", "Lantern"),
        ("la", "Lantern"),
        ("lan", "Lantern"),
        ("ca", "Calendar"),
        ("cal", "Calendar"),
        ("calc", "Calculator"),
        ("calcu", "Calculator"),
        ("mai", "Mail"),
        ("mu", "Music"),
        ("mus", "Music"),
        ("mes", "Messages"),
        ("map", "Maps"),
        ("not", "Notes"),
        ("notes", "Notes"),
        ("pho", "Photos"),
        ("pre", "Preview"),
        ("pref", "Zephium settings"),
        ("pod", "Podcasts"),
        ("ter", "Terminal"),
        ("term", "Terminal"),
        ("rem", "Reminders"),
        ("set", "System Settings"),
        ("sys", "System Settings"),
        ("sk", "Sketchbook"),
        ("rec", "Recorder"),
        ("reci", "Recipes"),
        ("rus", "Rust by example"),
        ("rust", "Rust by example"),
        ("rest", "Restaurant list.numbers"),
        ("resta", "Restaurant list.numbers"),
        ("restore", "Reopen closed page"),
        ("reop", "Reopen closed page"),
        ("repo", "Report for spring.pdf"),
        ("dar", "Dark mode"),
        ("dark", "Dark mode"),
        ("light", "Light mode"),
        ("clear", "Clear the last hour"),
        ("print", "Print order.pdf"),
        ("new n", "New note"),
        ("clip", "Clipboard"),
        ("foc", "Focus"),
        ("wif", "Wi-Fi"),
        ("blue", "Bluetooth"),
        ("lock", "Lock the screen"),
        ("sle", "Put the computer to sleep"),
        ("coast", "Trip to the coast"),
        ("trip", "Trip to the coast"),
        ("kit", "Kitchen"),
        ("harb", "Harbour house"),
        ("what to", "What to pack for the coast"),
        ("pack", "What to pack for the coast"),
        ("quest", "Questions for the landlord"),
        ("call", "Call the harbour office"),
        ("maya", "Send Maya the plan"),
        ("lease", "Lease, Harbour Row.pdf"),
        ("fer", "Ferry times"),
        ("four", "Four days on the coast"),
        // A slip is read as one from five letters on.
        ("calender", "Calendar"),
        ("musci", "Music"),
        ("termnal", "Terminal"),
        ("ruts", WEB),
        ("musc", WEB),
        ("prnt", WEB),
        ("restr", WEB),
        ("zqxv", WEB),
        ("dentist", WEB),
    ];
    assert!(all.len() >= 60);
    let wrong: Vec<_> = all
        .iter()
        .filter_map(|(typed, right)| {
            let first = week.first(typed);
            let is_right = first.iter().all(|first| first == right);
            (!is_right).then(|| format!("{typed}: {first:?}, not {right}"))
        })
        .collect();
    assert!(
        wrong.is_empty(),
        "{} wrong\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

/// What they chose for the same words before is what they mean, unless
/// something is called exactly that.
#[test]
fn what_was_chosen_for_these_words_is_first() {
    let mut week = Week::new();
    for (typed, key) in [
        ("m", "app:messages"),
        ("print", "do:print"),
        ("not", "do:note"),
        ("rust", "app:terminal"),
        ("music", "app:podcasts"),
    ] {
        week.habits.learn(typed, key, NOW);
    }
    for (typed, right) in [
        ("m", "Messages"),
        ("print", "Print the page"),
        ("not", "New note"),
        ("rust", "Terminal"),
        ("music", "Music"),
        // Nothing was chosen for those.
        ("rest", "Restaurant list.numbers"),
        ("lan", "Lantern"),
    ] {
        assert_eq!(week.rows(typed)[0].name, right, "{typed}");
    }
    assert_eq!(week.rows("music")[1].name, "Podcasts");
}

/// A command never stands over an app, a page or a file that has the words as
/// well as it does.
#[test]
fn a_command_stands_below_what_has_the_same_words() {
    let week = Week::new();
    for typed in ["re", "rea", "pri", "print", "rest", "not", "note", "pa"] {
        let rows = week.rows(typed);
        let begins = |row: &Found| row.name.to_lowercase().starts_with(typed);
        let command = rows
            .iter()
            .position(|row| matches!(row.what, What::Command(id) if id != "notes"));
        let last = rows.iter().rposition(|row| {
            matches!(row.what, What::App(_) | What::Card(..) | What::File(_)) && begins(row)
        });
        assert!(command.is_none() || last < command, "{typed}: {rows:#?}");
    }
}

/// A place of ours comes before a file with the same name and below an app
/// with it, and the order of what can be done stays as it is found.
#[test]
fn a_place_is_found_by_its_whole_name() {
    let week = Week::new()
        .with(Thing::new(
            What::File("/x/ferry/clipboard".into()),
            "clipboard",
            20.,
        ))
        .with(Thing::new(
            What::Command("copied.clear"),
            "Clear the clipboard history",
            20.,
        ));
    assert_eq!(week.first("clipboard"), ["Clipboard", "Clipboard"]);
    let rows = week.rows("clipbo");
    let at = |name: &str| rows.iter().position(|row| row.name == name);
    assert!(at("Clipboard") < at("Clear the clipboard history"));
    assert!(matches!(week.rows("notes")[0].what, What::App(_)));
}
