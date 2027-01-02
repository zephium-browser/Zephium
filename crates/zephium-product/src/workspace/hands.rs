//! What an agent of theirs does in the browser itself: it looks at what is
//! theirs there and does what they said, with what the app does anyway. The
//! window carries it out and says what came of it. Nothing here is done twice
//! to be sure, and nothing is told as done without its receipt.

use super::*;
use zephium_core::product::WorkspaceId;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Shelf {
    /// Open pages, here and in every other workspace.
    Pages,
    Workspaces,
    Tasks,
    Notes,
    Time,
    Bookmarks,
    History,
    Downloads,
    Agents,
    Settings,
}

impl Shelf {
    pub const ALL: [Self; 10] = [
        Self::Pages,
        Self::Workspaces,
        Self::Tasks,
        Self::Notes,
        Self::Time,
        Self::Bookmarks,
        Self::History,
        Self::Downloads,
        Self::Agents,
        Self::Settings,
    ];
}

/// One thing of theirs, as the app knows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Is {
    Card(WorkspaceId, CardId),
    Workspace(WorkspaceId),
    Task(ResourceId),
    Project(ResourceId),
    Note(ResourceId),
    /// An address: a visited page, a site.
    Page(String),
    Bookmark(i64, String),
    Folder(i64),
    Download(String),
    Agent(ResourceId),
    Setting(String),
    /// The page in front of them.
    Front,
    /// A place of the app itself.
    Place(Shelf),
}

impl Is {
    /// What its short name begins with.
    fn letter(&self) -> char {
        match self {
            Self::Card(..) => 'p',
            Self::Workspace(_) => 'w',
            Self::Task(_) => 't',
            Self::Project(_) => 'l',
            Self::Note(_) => 'n',
            Self::Page(_) => 'h',
            Self::Bookmark(..) => 'b',
            Self::Folder(_) => 'f',
            Self::Download(_) => 'd',
            Self::Agent(_) => 'a',
            Self::Setting(_) => 's',
            Self::Front | Self::Place(_) => 'x',
        }
    }
}

/// A row of a shelf, or a thing that something was done with.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Thing {
    pub is: Option<Is>,
    pub title: String,
    /// What else is known of it, in a few words.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub facts: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// What it says, where that was asked for.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
}

impl Thing {
    /// The value of a setting to change it to: the one they named, or the one
    /// beside what it is now where they only said which way.
    pub fn turned(&self, text: &str) -> std::result::Result<String, String> {
        let up = match text.trim().to_lowercase().as_str() {
            "more" | "bigger" | "larger" | "up" => true,
            "less" | "smaller" | "down" => false,
            _ => return Ok(text.to_owned()),
        };
        let (now, all) = self.facts.split_once(" | ").unwrap_or_default();
        if all == "on, off" {
            return Ok(if up { "on" } else { "off" }.to_owned());
        }
        let all: Vec<_> = all.split(", ").collect();
        let steps = |value: &&str| value.starts_with(|c: char| c.is_ascii_digit());
        let at = all.iter().position(|value| *value == now);
        let at = at.filter(|_| all.iter().all(steps));
        let at = at.ok_or("It has no steps. Give one of its values")?;
        let next = if up { Some(at + 1) } else { at.checked_sub(1) };
        let next = next.and_then(|at| all.get(at));
        let end = if up { "most" } else { "least" };
        let next = next.ok_or_else(|| format!("It is at its {end} already: {now}"))?;
        Ok((*next).to_owned())
    }
}

/// What to look at.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Look {
    pub at: Vec<Shelf>,
    /// Words to look for, each by itself, or none for what is there now.
    pub find: Vec<String>,
    /// So many days back, for what was visited and how long.
    pub days: Option<u16>,
    /// What to read whole.
    pub read: Vec<Is>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shown {
    pub shelf: Option<Shelf>,
    /// Others wrote what it says.
    pub others: bool,
    pub rows: Vec<Thing>,
    /// How many there are, where not all are shown.
    pub all: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Do {
    /// Brings it to the front: a page, a workspace, a note, a place.
    Open,
    Close,
    /// Into another workspace, a project or a folder.
    Move,
    /// In this order from now on.
    Order,
    Workspace,
    Rename,
    Task,
    Note,
    Bookmark,
    Finish,
    Reopen,
    Delete,
    Set,
    Focus,
    Ask,
    Tell,
    Stop,
    ForgetHistory,
    Undo,
}

/// One thing to do, as they said it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Step {
    pub does: Do,
    pub with: Vec<Is>,
    /// What each of them is called, or nothing.
    #[serde(default)]
    pub names: Vec<String>,
    pub to: Option<Is>,
    /// The same by its name, where it was not looked at or is not there yet.
    pub named: Option<String>,
    pub text: String,
    pub more: String,
    pub day: Option<String>,
    pub time: Option<String>,
    pub minutes: Option<u32>,
    /// How often a task comes again.
    #[serde(default)]
    pub every: Option<Every>,
    /// A note stands on the canvas too: beside `to` or `named`, or simply there.
    #[serde(default)]
    pub stands: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Every {
    Never,
    Day,
    Weekday,
    Week,
    Month,
    Year,
}

impl Step {
    pub fn new(does: Do) -> Self {
        Self {
            does,
            with: vec![],
            names: vec![],
            to: None,
            named: None,
            text: String::new(),
            more: String::new(),
            day: None,
            time: None,
            minutes: None,
            every: None,
            stands: false,
        }
    }

    /// It cannot be taken back, whoever asked for it. Up to a day of history
    /// is kept to bring back, and so is one page of it.
    fn is_for_good(&self) -> bool {
        self.does == Do::ForgetHistory
            && match self.with.len() {
                0 => self.minutes.is_none_or(|minutes| minutes > 1440),
                many => many > 1,
            }
    }

    /// It takes something away or lets others work, which a page they only
    /// read could have asked for. What closes or moves is seen and put back.
    fn takes(&self) -> bool {
        matches!(
            self.does,
            Do::Delete | Do::Set | Do::Ask | Do::Tell | Do::ForgetHistory
        )
    }

    /// The question it waits with, for whoever has to say yes.
    fn asks(&self, names: &[String]) -> String {
        let what = match names {
            [] => String::new(),
            [one] => format!(" “{one}”"),
            [one, two] => format!(" “{one}” and “{two}”"),
            [one, rest @ ..] => format!(" “{one}” and {} more", rest.len()),
        };
        match self.does {
            Do::ForgetHistory => match (names.is_empty(), self.minutes) {
                (false, _) => format!("Take{what} out of your history"),
                (_, Some(60)) => "Clear the history of the last hour".into(),
                (_, Some(m)) if m < 60 => format!("Clear the history of the last {m} minutes"),
                (_, Some(m)) if m <= 1440 => {
                    format!("Clear the history of the last {} hours", m.div_ceil(60))
                }
                (_, Some(m)) => {
                    format!("Clear the history of the last {} days", m.div_ceil(1440))
                }
                _ => "Clear all of your history".into(),
            },
            Do::Close => format!("Close{what}"),
            Do::Delete => format!("Delete{what}"),
            Do::Set => format!("Change{what} to {}", self.text),
            Do::Rename => format!("Rename{what} to {}", self.text),
            Do::Ask => format!("Start an agent: {}", self.text),
            Do::Tell => format!("Tell{what}: {}", self.text),
            Do::Stop => format!("Stop{what}"),
            _ => "Take back what was done last".into(),
        }
    }
}

/// What came of one step. The app says it, never the one who asked for it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Receipt {
    pub done: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub does: Option<Do>,
    /// What was done, or why it was not.
    pub says: String,
    #[serde(default)]
    pub things: Vec<Thing>,
    /// It took them away, so they are shown as gone.
    #[serde(default)]
    pub gone: bool,
    /// It can be taken back, for as long as the app runs.
    #[serde(default)]
    pub back: bool,
    /// And was.
    #[serde(default)]
    pub undone: bool,
}

impl Receipt {
    /// What it was done with may not lie on this canvas any more.
    pub(super) fn takes_away(&self) -> bool {
        self.done
            && matches!(
                self.does,
                Some(Do::Close | Do::Move | Do::Delete | Do::Workspace | Do::Undo)
            )
    }

    pub fn done(says: impl Into<String>, things: Vec<Thing>) -> Self {
        Self {
            done: true,
            says: says.into(),
            things,
            ..Self::default()
        }
    }

    pub fn not(why: impl Into<String>) -> Self {
        Self {
            says: why.into(),
            ..Self::default()
        }
    }
}

/// The last so many of these that can be taken back were.
pub fn undone(did: &mut [Receipt], many: usize) {
    for receipt in did.iter_mut().rev().filter(|r| r.back).take(many) {
        (receipt.back, receipt.undone) = (false, true);
    }
}

/// How the model says it.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Asked {
    does: Do,
    #[serde(default)]
    ids: Vec<String>,
    #[serde(default)]
    to: String,
    #[serde(default)]
    text: String,
    #[serde(default)]
    more: String,
    #[serde(default)]
    day: String,
    #[serde(default)]
    time: String,
    #[serde(default)]
    minutes: Option<u32>,
    #[serde(default)]
    every: Option<Every>,
}

/// So many things keep their short names.
const NAMED: usize = 400;
pub(super) const STEPS: usize = 24;

/// So much of what was read is held against what leaves the browser.
const HELD: usize = 48 * 1024;

/// What was looked at, by the short names the model knows it by.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Known {
    things: Vec<(String, Is, String)>,
    /// It read what others wrote, which may have led to what it does next.
    pub outside: bool,
    /// What they wrote themselves, or see on a page of theirs.
    written: String,
    /// What pages are called that are open.
    titles: String,
    /// The same of what they kept, loaded or were on before.
    before: String,
    /// What their own things on this canvas and what they work on are called.
    /// Only the names were seen, and nothing of what stands in them.
    outline: String,
    /// The same of the pages, searches and answers that stand there.
    stand: String,
    /// More was read than is held here.
    full: bool,
}

impl Known {
    fn name(&mut self, is: &Is, title: &str) -> String {
        if let Some((name, ..)) = self.things.iter().find(|(_, known, _)| known == is) {
            return name.clone();
        }
        let letter = is.letter();
        let n = (self.things.iter())
            .filter(|(name, ..)| name.starts_with(letter))
            .count();
        let name = format!("{letter}{}", n + 1);
        if self.things.len() < NAMED {
            let title = zephium_core::work::context::truncate(title, 80).0;
            self.things.push((name.clone(), is.clone(), title));
        }
        name
    }

    pub fn is(&self, name: &str) -> Option<&Is> {
        let (.., is, _) = self.things.iter().find(|(n, ..)| n == name.trim())?;
        Some(is)
    }

    /// What it goes by here.
    pub fn id(&self, is: &Is) -> Option<&str> {
        let (id, ..) = self.things.iter().find(|(_, known, _)| known == is)?;
        Some(id)
    }

    pub fn has(&self, is: &Is) -> bool {
        self.things.iter().any(|(_, known, _)| known == is)
    }

    fn title(&self, is: &Is) -> Option<String> {
        let (.., title) = self.things.iter().find(|(_, known, _)| known == is)?;
        Some(title.clone()).filter(|title| !title.is_empty())
    }

    /// Anything of theirs was read.
    pub fn looked(&self) -> bool {
        self.full
            || [&self.written, &self.titles, &self.before]
                .iter()
                .any(|held| !held.is_empty())
    }

    /// The name of something on the canvas was seen.
    pub fn sees(&mut self, name: &str, own: bool) {
        let held = if own {
            &mut self.outline
        } else {
            &mut self.stand
        };
        if !held.lines().any(|line| line == name) {
            self.full |= !hold(held, name);
        }
    }

    /// Anything is held against what leaves the browser.
    pub fn holds(&self) -> bool {
        self.looked() || !self.outline.is_empty() || !self.stand.is_empty()
    }

    /// What was known before a question that goes on from there.
    pub fn carries(&mut self, mut before: Known, said: &str) {
        for thing in std::mem::take(&mut before.things) {
            if !self.has(&thing.1) {
                self.things.push(thing);
            }
        }
        self.outside |= before.outside;
        self.full |= before.full;
        // What was answered by the names alone holds nothing of theirs.
        self.full |= !hold(&mut self.outline, &before.outline);
        self.full |= !hold(&mut self.stand, &before.stand);
        if before.looked() {
            self.full |= !hold(&mut self.written, &before.written);
            self.full |= !hold(&mut self.written, said);
            self.full |= !hold(&mut self.titles, &before.titles);
            self.full |= !hold(&mut self.before, &before.before);
        }
    }

    /// Whether these words may go to a search. What was read of theirs may
    /// lead to what is looked for, a place, a price, what matters to them.
    /// Whom they know, and what they wrote as they wrote it, stays here. Says
    /// what has to be left out.
    ///
    /// `public` is there once something others wrote was read, which may be
    /// what asks for it: all that went out or came in from outside until
    /// then. No other word of theirs follows from there on.
    pub fn may_search(
        &self,
        query: &str,
        asked: &str,
        public: Option<&str>,
    ) -> std::result::Result<(), String> {
        let low = |words: &str| -> Vec<String> {
            let words = words.split(|c: char| !c.is_alphanumeric() && c != '@');
            let words = words.filter(|w| !w.is_empty());
            words.map(str::to_lowercase).collect()
        };
        let (query, asked) = (low(query), low(asked));
        let written = format!("{}\n{}", self.written, self.outline);
        let theirs = names(&written);
        let (written, before) = (low(&written), low(&self.before));
        let titles = low(&format!("{}\n{}", self.titles, self.stand));
        for word in &query {
            if asked.contains(word) {
                continue;
            }
            let own = written.contains(word) || before.contains(word);
            // A number of theirs, and not what a thing for sale is called.
            let digits = word.chars().filter(char::is_ascii_digit).count();
            let model = !own && word.chars().any(char::is_alphabetic);
            let exact = digits > 4 + usize::from(model) || word.contains('@');
            let held = own || titles.contains(word);
            let page = titles.contains(word) || before.contains(word);
            if exact && held || theirs.contains(word) && !page {
                return Err(word.clone());
            }
        }
        if let Some(public) = public {
            let public: std::collections::HashSet<_> = low(public).into_iter().collect();
            let new = query.iter().filter(|word| {
                let own = written.contains(word) || before.contains(word);
                own && word.chars().count() > 3 && !asked.contains(word) && !public.contains(*word)
            });
            let new: Vec<_> = new.map(String::as_str).collect();
            if !new.is_empty() {
                return Err(new.join(", "));
            }
        }
        const RUN: usize = 5;
        let said = |run: &[String], all: &[String]| all.windows(run.len()).any(|w| w == run);
        let copied = query
            .windows(RUN)
            .find(|run| said(run, &written) && !said(run, &asked));
        copied.map_or(Ok(()), |run| Err(run.join(" ")))
    }

    /// What is left of a search once all that is theirs is out of it. It is
    /// held against the same again, so nothing goes out that would not.
    pub fn fit_to_search(&self, query: &str, asked: &str, public: Option<&str>) -> Option<String> {
        let mut left: Vec<&str> = query.split_whitespace().collect();
        loop {
            if left.len() < 2 {
                return None;
            }
            let own = match self.may_search(&left.join(" "), asked, public) {
                Ok(()) => return Some(left.join(" ")),
                Err(own) => own,
            };
            let own: Vec<_> = own.split([',', ' ']).filter(|w| !w.is_empty()).collect();
            let many = left.len();
            left.retain(|word| {
                let word = word.to_lowercase();
                let mut parts = word.split(|c: char| !c.is_alphanumeric() && c != '@');
                !parts.any(|part| own.contains(&part))
            });
            if left.len() == many {
                return None;
            }
        }
    }

    /// More was read than can be held against what leaves the browser.
    pub fn is_full(&self) -> bool {
        self.full
    }

    /// An address of the web, or a thing by its short name.
    fn meant(&self, name: &str) -> std::result::Result<Is, String> {
        if let Some(is) = self.is(name) {
            return Ok(is.clone());
        }
        let name = name.trim();
        if name == "this" {
            return Ok(Is::Front);
        }
        // Its whole row, as look_here gave it.
        if let Some((id, _)) = name.split_once(" | ")
            && let Some(is) = self.is(id)
        {
            return Ok(is.clone());
        }
        if let Some(place) = name.strip_prefix("place:")
            && let Ok(shelf) = serde_json::from_value(place.into())
        {
            return Ok(Is::Place(shelf));
        }
        match url::Url::parse(name) {
            Ok(url) if matches!(url.scheme(), "http" | "https") => Ok(Is::Page(name.to_owned())),
            // The way a person writes a site.
            Err(_) if name.contains('.') && !name.contains(char::is_whitespace) => {
                self.meant(&format!("https://{name}"))
            }
            _ => Err(self.unknown(name)),
        }
    }

    fn unknown(&self, name: &str) -> String {
        format!("There is no {name:?} in what look_here gave. Look first, and use its ids.")
    }

    /// Everything of a step in the terms of the app.
    pub fn step(&self, mut asked: Asked) -> std::result::Result<Step, String> {
        let place = asked.to.starts_with("place:");
        let alone = asked.ids.is_empty() && self.meant(&asked.to).is_ok();
        if asked.does == Do::Open && (place || alone) {
            asked.ids = vec![std::mem::take(&mut asked.to)];
        }
        let stands = asked.does == Do::Note && !asked.to.trim().is_empty();
        // "In a new tab" is where a page goes anyway, and no workspace.
        if nameless(&asked.to) {
            if asked.does == Do::Move {
                return Err("Give the new workspace a name, or an id of one that is there.".into());
            }
            asked.to.clear();
        }
        // All of a note is its text, wherever it was written.
        let low = |words: &str| words.trim().to_lowercase();
        if asked.does == Do::Note && !low(&asked.text).contains(&low(&asked.more)) {
            asked.text = format!("{}\n\n{}", asked.text.trim_end(), asked.more);
        }
        // What is only its name is said once.
        if asked.does == Do::Note
            && let Some((name, rest)) = asked.text.split_once('\n')
            && low(name.trim_start_matches('#')) == low(rest)
        {
            asked.text = name.trim_end().to_owned();
        }
        // A place is named like an id, wherever it is written.
        if asked.ids.is_empty() && asked.does == Do::Open && !asked.text.is_empty() {
            asked.ids.push(std::mem::take(&mut asked.text));
        }
        let some = |words: String| Some(words).filter(|w| !w.trim().is_empty());
        let with = asked.ids.iter().map(|id| self.meant(id));
        let with = with.collect::<std::result::Result<Vec<_>, _>>()?;
        let to = match stands {
            true => self.meant(&asked.to).ok(),
            false => self.is(&asked.to).cloned(),
        };
        let step = Step {
            does: asked.does,
            names: (with.iter())
                .map(|is| self.title(is).unwrap_or_default())
                .collect(),
            with,
            // What it does not know by an id is the name of a place, which may
            // still have to be made.
            named: match (asked.to.trim(), &to) {
                ("", _) | (_, Some(_)) => None,
                (to, None) if is_name(to) => return Err(self.unknown(to)),
                (to, None) => Some(to.to_owned()),
            },
            to,
            text: asked.text,
            more: asked.more,
            day: some(asked.day),
            time: some(asked.time),
            minutes: asked.minutes,
            every: asked.every,
            stands,
        };
        let has = |yes: bool, why: &str| if yes { Ok(()) } else { Err(why.to_owned()) };
        let said = !step.text.trim().is_empty();
        match step.does {
            // A workspace by its name is enough.
            Do::Open => has(
                !step.with.is_empty() || step.named.is_some(),
                "ids is empty.",
            ),
            Do::Close | Do::Order | Do::Finish | Do::Reopen | Do::Delete => {
                has(!step.with.is_empty(), "ids is empty.")
            }
            Do::Move => has(
                !step.with.is_empty() && (step.to.is_some() || step.named.is_some()),
                "Give ids, and to: an id, or the name of a new workspace.",
            ),
            Do::Workspace | Do::Ask => has(said, "text is empty."),
            Do::Rename | Do::Set => has(step.with.len() == 1 && said, "Give one id and text."),
            Do::Tell => has(step.with.len() == 1 && said, "Give one id and text."),
            Do::Task | Do::Note => has(said || !step.with.is_empty(), "text is empty."),
            Do::ForgetHistory => has(
                !step.with.is_empty() || step.minutes.is_some() || step.text.trim() == "all",
                "Give the ids of what they mean, or minutes. text \"all\" only where they want all of it gone.",
            ),
            Do::Bookmark | Do::Focus | Do::Stop | Do::Undo => Ok(()),
        }?;
        let whole = step.text.len() <= 32 * 1024 && step.more.len() <= 8 * 1024;
        has(whole && !step.text.contains('\0'), "That is too long.")?;
        Ok(step)
    }

    /// What was found, as the model reads it: a line for each thing.
    pub fn read(&mut self, shown: &[Shown]) -> serde_json::Value {
        let mut out = serde_json::Map::new();
        for shelf in shown {
            let mut rows: Vec<serde_json::Value> = vec![];
            for thing in &shelf.rows {
                let title = match shelf.shelf {
                    _ if shelf.others => &mut self.titles,
                    Some(Shelf::Pages) => &mut self.titles,
                    Some(Shelf::Bookmarks | Shelf::History | Shelf::Downloads) => &mut self.before,
                    _ => &mut self.written,
                };
                self.full |= !hold(title, &thing.title);
                self.full |= !hold(&mut self.written, &thing.text);
                let mut line = match &thing.is {
                    Some(is) => format!("{} | ", self.name(is, &thing.title)),
                    None => String::new(),
                };
                line.push_str(&one_line(&thing.title, 160));
                for part in [Some(&thing.facts), thing.url.as_ref()]
                    .into_iter()
                    .flatten()
                {
                    if !part.is_empty() {
                        line.push_str(" | ");
                        line.push_str(&one_line(part, 240));
                    }
                }
                rows.push(match thing.text.is_empty() {
                    true => line.into(),
                    false => serde_json::json!({"is": line, "says": thing.text}),
                });
            }
            if shelf.all > shelf.rows.len() {
                rows.push(format!("and {} more", shelf.all - shelf.rows.len()).into());
            }
            let name = match shelf.shelf {
                Some(shelf) => serde_json::json!(shelf).as_str().unwrap_or("").to_owned(),
                None => "read".into(),
            };
            let rows = match rows.is_empty() {
                true => "nothing".into(),
                false => serde_json::Value::Array(rows),
            };
            // Each thing that is read whole comes by itself.
            match (out.get_mut(&name), rows) {
                (Some(serde_json::Value::Array(all)), serde_json::Value::Array(more)) => {
                    all.extend(more)
                }
                (_, rows) => _ = out.insert(name, rows),
            }
        }
        out.into()
    }

    /// A receipt, as the model reads it.
    pub fn told(&mut self, receipt: &Receipt) -> serde_json::Value {
        let shown = Shown {
            rows: receipt.things.clone(),
            all: receipt.things.len(),
            ..Shown::default()
        };
        let mut rows = self.read(&[shown]);
        let name = if receipt.done { "done" } else { "not_done" };
        let mut told = serde_json::json!({ name: receipt.says });
        if !receipt.things.is_empty() {
            told["things"] = rows["read"].take();
        }
        told
    }

    /// Why it asks before it does this, in one short line for them.
    pub fn reason(steps: &[Step]) -> &'static str {
        match steps.iter().any(Step::is_for_good) {
            true => "This can’t be taken back.",
            false => "Zephium read web pages before this, so it asks you first.",
        }
    }

    pub fn question(&self, steps: &[Step], from_outside: bool) -> Option<String> {
        let asks: Vec<_> = (steps.iter())
            .filter(|s| s.is_for_good() || from_outside && s.takes())
            .map(|s| {
                let names = s.with.iter().filter_map(|is| match is {
                    Is::Page(url) => Some(url.clone()),
                    is => self.title(is),
                });
                s.asks(&names.collect::<Vec<_>>())
            })
            .collect();
        (!asks.is_empty()).then(|| asks.join(". "))
    }
}

/// False where there is no room for it.
fn hold(held: &mut String, words: &str) -> bool {
    if words.is_empty() {
        return true;
    }
    let fits = held.len() + words.len() < HELD;
    if fits {
        held.push_str(words);
        held.push('\n');
    }
    fits
}

/// The addresses that stand in these words.
pub(super) fn addresses(words: &str) -> impl Iterator<Item = &str> {
    let begins = |part: &str| part.find("://").map(|_| ());
    let ends = |c: char| c.is_whitespace() || "<>\"'`()[]{}|\\".contains(c);
    let parts = words.split(ends).filter(move |part| begins(part).is_some());
    parts.map(|part| part.trim_end_matches(['.', ',', ';', ':', '!', '?']))
}

/// Whom and what somebody names in what they wrote: what is written large
/// where a sentence does not begin.
fn names(written: &str) -> std::collections::HashSet<String> {
    let mut names = std::collections::HashSet::new();
    for line in written.lines() {
        let mut begins = true;
        for word in line.split_whitespace() {
            let bare = word.trim_matches(|c: char| !c.is_alphanumeric());
            if bare.is_empty() {
                continue;
            }
            let large = bare.chars().next().is_some_and(char::is_uppercase);
            let whole = bare
                .chars()
                .filter(|c| c.is_alphabetic())
                .all(char::is_uppercase);
            if large && !begins && !whole {
                names.insert(bare.to_lowercase());
            }
            begins = word.ends_with(['.', '!', '?', ':']);
        }
    }
    names
}

/// It is written like the name of a thing that was looked at.
fn is_name(to: &str) -> bool {
    let mut letters = to.chars();
    letters.next().is_some_and(|c| c.is_ascii_lowercase())
        && to.len() > 1
        && to.len() < 5
        && letters.all(|c| c.is_ascii_digit())
}

fn one_line(words: &str, most: usize) -> String {
    let words = words.split_whitespace().collect::<Vec<_>>().join(" ");
    zephium_core::work::context::truncate(&words, most).0
}

/// Words for a place that say nothing of which one.
fn nameless(to: &str) -> bool {
    const EMPTY: [&str; 10] = [
        "a",
        "the",
        "new",
        "tab",
        "page",
        "window",
        "workspace",
        "here",
        "front",
        "current",
    ];
    let mut words = to.split_whitespace().peekable();
    words.peek().is_some()
        && words.all(|word| EMPTY.iter().any(|empty| word.eq_ignore_ascii_case(empty)))
}

pub(super) fn tools(add: &mut dyn FnMut(&str, &str, serde_json::Value)) {
    use serde_json::json;
    let string = json!({"type":"string"});
    add(
        "look_here",
        "Look at what is theirs in this browser: pages that are open here and in their other workspaces, workspaces, tasks, notes, time (how long they were on what), bookmarks, history, downloads, agents at work, settings. in: only the shelves it can be on; what someone promised, wrote or decided may be a note, a task or a page. find: words that stand in it, each looked for by itself, so give every name it could have in the languages they write; without it you get all that is there now, which is what you want when you have to judge what belongs together. days: how far back for history and time. read: ids whose whole text you need, also pages that are open, as they see them there; \"this\" is the page in front of them. Read an open page so, never with web_fetch. Every row begins with its id.",
        json!({"in":{"type":"array","items":{"enum":Shelf::ALL}},"find":{"type":"array","items":string},"days":{"type":"integer"},"read":{"type":"array","items":string}}),
    );
    let does = json!({"enum":["open","close","move","order","workspace","rename","task","note","bookmark","finish","reopen","delete","set","focus","ask","tell","stop","forget_history","undo"]});
    add(
        "do_here",
        "Do in this browser what they told you to: all of it in one call, in order, and only that. ids come from look_here; \"this\" is the page in front of them, and an address stands for a page that is not open.\nopen: ids to the front, the last one on top; with to they open in that workspace, of theirs or new; \"my tasks\" as a whole is the id \"place:tasks\"; the same for notes, time, bookmarks, history, downloads, settings. close: pages, workspaces. move: ids into to, an id or the name of a new workspace. order: pages in this order, each workspace by itself. workspace: a new one named text. rename: one id to text. task: a new one, text is what to do, more its notes, day YYYY-MM-DD, time HH:MM (they are told then), every how often it comes again, to a project; with one id it changes that task, only what you give. note: a new one, text whole in markdown, its first line \"# \" and a short name; with one id text is added to its end, in the form it has there: under a list a line \"- \" for each thing. A note is kept in Notes, out of sight; where they want it in front of them, next to a page, on the canvas, here, give to: the id or address of what it stands beside, or \"here\". The app finds the place. bookmark: ids, to a folder. finish, reopen: tasks. delete: tasks, notes, bookmarks, workspaces, projects. set: one setting to text, one of its values, word for word; where they name none and only say bigger, smaller, sooner, later, text is \"more\" or \"less\", and the app takes the next step. focus: a round of minutes, or text \"end\" or \"rest\". ask: an agent of its own for work that takes long or stands on the canvas, text is the whole task. tell: one agent text. stop: agents. forget_history: ids, or the last minutes, or text \"all\". undo: the last thing you did; also where they want back what you closed or deleted. Where they want only some of it back, \"not the pull request\", give those ids: they come back and the rest stays gone.\nIt asks them itself where it has to. They see each thing it did.",
        json!({"steps":{"type":"array","maxItems":STEPS,"items":{"type":"object","required":["does"],"additionalProperties":false,"properties":{
            "does":does,"ids":{"type":"array","items":string},"to":string,"text":string,"more":string,"day":string,"time":string,"minutes":{"type":"integer"},"every":{"enum":["never","day","weekday","week","month","year"]}}}}}),
    );
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    fn row(is: Is, title: &str, text: &str) -> Thing {
        Thing {
            is: Some(is),
            title: title.into(),
            facts: String::new(),
            url: None,
            text: text.into(),
        }
    }

    #[test]
    fn everything_that_is_read_at_once_is_there() {
        let one = |id: u128, says: &str| Shown {
            others: true,
            all: 1,
            rows: vec![row(Is::Card(1_u128.into(), id.into()), "Hotel", says)],
            ..Shown::default()
        };
        let told = Known::default().read(&[one(1, "12 to 15 March"), one(2, "€ 268")]);
        let says: Vec<_> = (told["read"].as_array().unwrap().iter())
            .map(|r| r["says"].as_str().unwrap())
            .collect();
        assert_eq!(says, ["12 to 15 March", "€ 268"]);
    }

    pub fn known() -> Known {
        let mut known = Known::default();
        let shelf = |shelf, rows: Vec<Thing>| Shown {
            shelf: Some(shelf),
            all: rows.len(),
            rows,
            ..Shown::default()
        };
        let card = |id: u128| Is::Card(1_u128.into(), id.into());
        known.read(&[
            shelf(
                Shelf::Pages,
                vec![row(card(7), "Casa Alfama, Lisbon", ""), row(card(8), "", "")],
            ),
            shelf(
                Shelf::Notes,
                vec![row(
                    Is::Note(9_u128.into()),
                    "Talk with Maya",
                    "# Talk with Maya\n\nWe meet in Lisbon. The landlord is Mr Kowalski, account 1234567.\nHeadphones under 500 euro must fold and I wear glasses all day.",
                )],
            ),
        ]);
        known
    }

    fn asked(step: serde_json::Value) -> std::result::Result<Step, String> {
        known().step(serde_json::from_value(step).unwrap())
    }

    #[test]
    fn a_step_goes_by_what_was_looked_at() {
        use serde_json::json;
        let step = asked(json!({"does":"move","ids":["p1","ikea.com"],"to":"The move"})).unwrap();
        assert_eq!(step.names, ["Casa Alfama, Lisbon", ""]);
        assert_eq!(step.with[1], Is::Page("https://ikea.com".into()));
        assert_eq!(step.named.as_deref(), Some("The move"));
        // An id it was never given is no name of a new place, and nothing.
        assert!(asked(json!({"does":"move","ids":["p1"],"to":"w4"})).is_err());
        assert!(asked(json!({"does":"close","ids":["p3"]})).is_err());
        assert!(asked(json!({"does":"close"})).is_err());
        // A place, wherever it is written.
        for place in [
            json!({"does":"open","ids":["place:tasks"]}),
            json!({"does":"open","text":"place:tasks"}),
            json!({"does":"open","ids":["n1"],"to":"place:tasks"}),
        ] {
            assert_eq!(asked(place).unwrap().with, [Is::Place(Shelf::Tasks)]);
        }
        assert!(asked(json!({"does":"forget_history"})).is_err());
        let to = |to| asked(json!({"does":"open","to":to})).unwrap();
        assert_eq!(to("ikea.com").with, [Is::Page("https://ikea.com".into())]);
        assert_eq!(to("The move").named.as_deref(), Some("The move"));
        // A model says "new" for a tab. No workspace is made of that word.
        for word in ["new", "New tab", "here"] {
            let step = json!({"does":"open","ids":["ikea.com"],"to":word});
            let step = asked(step).unwrap();
            assert_eq!((step.named, step.to), (None, None));
            assert!(asked(json!({"does":"move","ids":["p1"],"to":word})).is_err());
        }
        // Where a note is to stand, or that it only is to be kept.
        let note = |to| {
            let step = json!({"does":"note","text":"# Rent","to":to});
            let step = asked(step).unwrap();
            (step.stands, step.to, step.named)
        };
        let casa = Is::Card(1_u128.into(), 7_u128.into());
        assert_eq!(note(""), (false, None, None));
        let whole = |more| {
            let step = json!({"does":"note","text":"# Rent","more":more});
            asked(step).unwrap().text
        };
        assert_eq!(
            (whole("rent"), whole("900 euro")),
            ("# Rent".into(), "# Rent\n\n900 euro".into())
        );
        let step = json!({"does":"note","text":"# Read about Lisbon\n\nread about Lisbon"});
        assert_eq!(asked(step).unwrap().text, "# Read about Lisbon");
        assert_eq!(note("here"), (true, None, None));
        assert_eq!(note("this"), (true, Some(Is::Front), None));
        assert_eq!(note("p1"), (true, Some(casa.clone()), None));
        assert_eq!(note("p1 | Casa Alfama, Lisbon"), (true, Some(casa), None));
        let ikea = Is::Page("https://ikea.com".into());
        assert_eq!(note("ikea.com"), (true, Some(ikea), None));
        assert_eq!(note("Casa"), (true, None, Some("Casa".into())));
        let kept = asked(json!({"does":"open","ids":["ikea.com"],"to":"New kitchen"}));
        assert_eq!(kept.unwrap().named.as_deref(), Some("New kitchen"));
    }

    /// Only what is gone for good is asked about, and what a page could have
    /// led to.
    #[test]
    fn it_asks_before_what_cannot_be_taken_back() {
        use serde_json::json;
        let asks = |step, outside| known().question(&[asked(step).unwrap()], outside);
        assert_eq!(asks(json!({"does":"close","ids":["p1"]}), true), None);
        let delete = json!({"does":"delete","ids":["n1"]});
        assert_eq!(asks(delete.clone(), false), None);
        assert_eq!(
            asks(delete, true).as_deref(),
            Some("Delete “Talk with Maya”")
        );
        assert_eq!(
            asks(json!({"does":"forget_history","minutes":60}), false),
            None
        );
        assert!(asks(json!({"does":"forget_history","text":"all"}), false).is_some());
        assert_eq!(asks(json!({"does":"note","text":"# Milk"}), true), None);
    }

    #[test]
    fn whom_they_know_stays_here_when_it_searches() {
        let known = known();
        let asked = "two more hotels like these, for Ana";
        let may = |query: &str| known.may_search(query, asked, None);
        assert_eq!(may("hotels Lisbon March two people under 300 euro"), Ok(()));
        assert_eq!(may("foldable headphones under 500 euro glasses"), Ok(()));
        assert_eq!(may("hotels Ana"), Ok(()));
        assert_eq!(may("Maya Lisbon museum"), Err("maya".into()));
        assert_eq!(may("landlord Kowalski deposit"), Err("kowalski".into()));
        assert_eq!(may("account 1234567"), Err("1234567".into()));
        assert!(may("must fold and I wear glasses").is_err());
        // It hears what it could ask instead, which passes the same rule.
        let fit = |query: &str| known.fit_to_search(query, asked, None);
        assert_eq!(fit("Maya, Lisbon museum").as_deref(), Some("Lisbon museum"));
        assert_eq!(fit("landlord Kowalski"), None);
        assert_eq!(
            Known::default().may_search("anything at all", "", None),
            Ok(())
        );
    }

    /// Once a page was read it may be the page that asks. What went out
    /// before may go out again, and nothing else of theirs.
    #[test]
    fn nothing_new_of_theirs_follows_a_page() {
        let known = known();
        let asked = "which headphones should I get";
        let may = |query: &str, public| known.may_search(query, asked, public);
        let first = "foldable headphones glasses 500 euro";
        assert_eq!(may(first, None), Ok(()));
        assert_eq!(may("foldable headphones glasses test", Some(first)), Ok(()));
        assert_eq!(
            may("headphones landlord", Some(first)),
            Err("landlord".into())
        );
        assert_eq!(
            may("landlord account", Some("")),
            Err("landlord, account".into())
        );
        // A page of this run has the word itself.
        assert_eq!(
            may("headphones account", Some("Your account at Bose")),
            Ok(())
        );
        // What was on before counts as theirs too, once a page can ask.
        let mut known = Known::default();
        known.read(&[Shown {
            shelf: Some(Shelf::History),
            rows: vec![row(Is::Page("https://a.de".into()), "Clinic for sleep", "")],
            all: 1,
            ..Shown::default()
        }]);
        assert_eq!(known.may_search("clinic", "", None), Ok(()));
        assert_eq!(
            known.may_search("clinic", "", Some("")),
            Err("clinic".into())
        );
    }

    /// A canvas with something on it is no reason to look nothing up.
    #[test]
    fn the_names_on_the_canvas_let_a_question_be_searched() {
        let mut known = Known::default();
        known.sees("Sony WH-1000XM5", false);
        known.sees("6,650 km (4,132 miles) long", false);
        known.sees("Call Anna about account 12345678", true);
        assert!(known.holds() && !known.looked());
        let asked = "which headphones should i buy for long flights";
        let may = |query: &str, public| known.may_search(query, asked, public);
        assert_eq!(may("best headphones long flights 2026", None), Ok(()));
        assert_eq!(may("Sony WH-1000XM5 weight", None), Ok(()));
        assert_eq!(may("headphones Anna", None), Err("anna".into()));
        assert_eq!(may("headphones 12345678", None), Err("12345678".into()));
        // A page may ask for more, and gets nothing of what they work on.
        assert_eq!(may("headphones account", Some("")), Err("account".into()));
        assert_eq!(may("headphones test", Some("")), Ok(()));
        // Nor does a page get to hear that a name it says is one of theirs.
        assert!(may("headphones Anna", Some("Anna tests headphones")).is_err());
        // It is taken along, and what was answered then is not held as theirs.
        let mut next = Known::default();
        next.carries(known, "Look at the Bose QuietComfort first.");
        assert_eq!(
            next.may_search("Bose QuietComfort weight", "", None),
            Ok(())
        );
        assert!(next.may_search("Anna", "", None).is_err());
    }

    #[test]
    fn what_no_longer_fits_is_not_forgotten() {
        let mut known = Known::default();
        let text = "a word ".repeat(HELD);
        known.read(&[Shown {
            shelf: Some(Shelf::Notes),
            rows: vec![row(Is::Note(9_u128.into()), "", &text)],
            all: 1,
            ..Shown::default()
        }]);
        assert!(known.is_full() && known.looked());
    }

    #[test]
    fn addresses_are_found_in_a_note() {
        let note = "# Kettles\n[One](https://a.de/x) and ![](http://b.de/y.png), https://c.de.";
        let all: Vec<_> = addresses(note).collect();
        assert_eq!(all, ["https://a.de/x", "http://b.de/y.png", "https://c.de"]);
    }

    #[test]
    fn what_was_taken_back_is_marked_from_the_last_one() {
        let receipt = |back| Receipt {
            back,
            ..Receipt::done("Closed", vec![])
        };
        let mut did = [receipt(true), receipt(false), receipt(true)];
        undone(&mut did, 1);
        assert_eq!(did.each_ref().map(|r| r.undone), [false, false, true]);
        undone(&mut did, usize::MAX);
        assert_eq!(did.each_ref().map(|r| r.undone), [true, false, true]);
    }
}
