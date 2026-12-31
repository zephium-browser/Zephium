//! What the person did, laid out in time and then done in that order, with the
//! clock at each moment.

use super::{asked, clock, coding, draw, shelves, words, Dice, Size};
use crate::cards::Profile;
use crate::door::Product;
use anyhow::{anyhow, Context as _, Result};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use zephium_core::{
    ids::ProfileId,
    ports::store::Store as _,
    product::*,
    search::SearchEngine,
    tasks::{Date, TaskPriority, TaskStep},
};
use zephium_product::{Book, CanvasEdit};
use zephium_search::{
    Access, HiddenPage, PageFailure, Reading, Request, ResultsPage, ResultsSource, Source as _,
};

/// One thing they did.
enum Act {
    Today,
    Workspace(usize, String),
    Search {
        workspace: Option<usize>,
        words: String,
        rows: Vec<[String; 3]>,
    },
    Pages {
        workspace: Option<usize>,
        group: Vec<(String, String)>,
    },
    Visit(String, String),
    List(TaskProject),
    Task(Box<Task>),
    Change(ResourceId, TaskChange),
    Note {
        words: String,
        workspace: Option<usize>,
    },
    Code {
        work: &'static coding::Work,
        workspace: Option<usize>,
    },
    Ask {
        question: asked::Question,
        workspace: Option<usize>,
    },
}

#[derive(Default)]
struct Plan(Vec<(i64, Act)>);

impl Plan {
    fn at(&mut self, ms: i64, act: Act) {
        self.0.push((ms.min(clock::end() - 1000), act));
    }
}

/// Local time `ago` days before the last one.
fn at(ago: u32, hour: u32, minute: u32) -> i64 {
    let day = last_day()
        .checked_sub(jiff::Span::new().days(i64::from(ago)))
        .unwrap_or_else(|_| last_day());
    day.at((hour % 24) as i8, (minute % 60) as i8, 0, 0)
        .to_zoned(jiff::tz::TimeZone::system())
        .map_or_else(|_| clock::end(), |z| z.timestamp().as_millisecond())
}

fn last_day() -> jiff::civil::Date {
    jiff::Timestamp::from_millisecond(clock::end())
        .map(|t| t.to_zoned(jiff::tz::TimeZone::system()).date())
        .unwrap_or_default()
}

/// A day counted from the last one: negative is before it.
fn date(from: i32) -> Option<Date> {
    let day = last_day()
        .checked_add(jiff::Span::new().days(i64::from(from)))
        .ok()?;
    Date::new(day.year() as u16, day.month() as u8, day.day() as u8)
}

/// Writes the month into a profile that is thrown away afterwards, and leaves
/// the clock at its end.
pub async fn write(profile: &Profile, size: Size, notes: &Path) -> Result<()> {
    anyhow::ensure!(profile.temporary() && !profile.private, "a throwaway only");
    let plan = plan(size);
    let mut hand = Hand::new(profile).await?;
    hand.notes = notes.to_owned();
    let mut took = BTreeMap::<&str, (u32, Duration)>::new();
    for (ms, act) in plan.0 {
        clock::set(ms);
        let (kind, began) = (act.kind(), Instant::now());
        hand.act(ms, act).await?;
        let of = took.entry(kind).or_default();
        *of = (of.0 + 1, of.1 + began.elapsed());
    }
    clock::set(clock::end());
    // Where the time went, door by door.
    for (kind, (times, all)) in took {
        println!("life: {kind} x{times} {all:.1?} ({:.1?} each)", all / times);
    }
    let began = Instant::now();
    let mut subjects: Vec<_> = hand.workspaces.iter().collect();
    subjects.sort_by_key(|(i, _)| **i);
    let workspaces: Vec<WorkspaceId> = subjects.into_iter().map(|(_, id)| *id).collect();
    shelves::fill(profile, &hand.product, size, &workspaces).await?;
    println!("life: shelves {:.1?}", began.elapsed());
    hand.finish().await
}

impl Act {
    fn kind(&self) -> &'static str {
        match self {
            Self::Today => "today",
            Self::Workspace(..) => "workspace",
            Self::Search { .. } => "search",
            Self::Pages { .. } => "pages",
            Self::Visit(..) => "visit",
            Self::List(..) => "list",
            Self::Task(..) => "task",
            Self::Change(..) => "task change",
            Self::Note { .. } => "note",
            Self::Ask { .. } => "ask",
            Self::Code { .. } => "coding",
        }
    }
}

fn plan(size: Size) -> Plan {
    let mut plan = Plan::default();
    let dice = &mut Dice::new(0x5A45_5048);
    let days = size.days();
    let subjects = subjects(size);
    for ago in (0..days).rev() {
        plan.at(at(ago, 7, 40), Act::Today);
    }
    for (i, subject) in subjects.iter().enumerate() {
        let (first, last) = subject.span;
        let begins = at(first, 8, 30 + i as u32 % 20);
        plan.at(begins, Act::Workspace(i, subject.name.clone()));
        let mut pages = subject.pages.clone();
        let mut sessions = Vec::new();
        while !pages.is_empty() {
            let n = (3 + dice.below(4)).min(pages.len());
            sessions.push(pages.drain(..n).collect::<Vec<_>>());
        }
        let many = sessions.len();
        for (n, group) in sessions.into_iter().enumerate() {
            // Spread from the first day to the last, the first one at once.
            let ago = match many {
                1 => first,
                _ => first - ((first - last) as usize * n / (many - 1)) as u32,
            };
            let ms = at(ago, 9, (i * 3 + n * 7) as u32 % 60);
            for (url, title) in &group {
                plan.at(ms + 30_000, Act::Visit(url.clone(), title.clone()));
            }
            plan.at(
                ms,
                Act::Pages {
                    workspace: Some(i),
                    group,
                },
            );
        }
    }
    searches(&mut plan, dice, size, &subjects);
    daily(&mut plan, dice, days);
    tasks(&mut plan, size);
    notes(&mut plan, dice, size, &subjects);
    questions(&mut plan, size, &subjects);
    let project = subjects.iter().position(|s| s.name.starts_with("Tidepool"));
    for (n, work) in coding::WORK.iter().enumerate() {
        if work.ago < days {
            let ms = at(work.ago, 10, 15 + n as u32);
            let after = project.map_or(ms, |i| ms.max(at(subjects[i].span.0, 9, 50)));
            plan.at(
                after,
                Act::Code {
                    work,
                    workspace: project,
                },
            );
        }
    }
    plan.0.sort_by_key(|(ms, _)| *ms);
    // The app breaks a tie by id, and an id is random within its moment. No two
    // things happen in the same one, so that every writing orders them alike.
    let mut last = i64::MIN;
    for (ms, _) in &mut plan.0 {
        *ms = (*ms).max(last.saturating_add(2_000));
        last = *ms;
    }
    plan
}

/// The colour of each of their lists.
const LISTS_INKS: [u8; 7] = [1, 6, 8, 3, 4, 2, 9];

struct Subject {
    name: String,
    span: (u32, u32),
    searches: Vec<&'static str>,
    pages: Vec<(String, String)>,
}

fn lines(of: &'static str) -> impl Iterator<Item = (String, String)> {
    let lines = of.lines().filter_map(|line| line.trim().split_once('|'));
    lines.map(|(url, title)| (format!("https://{url}"), title.to_owned()))
}

fn subjects(size: Size) -> Vec<Subject> {
    let days = size.days();
    let of = |s: &words::Subject, name: String, shift: u32| {
        let span = |ago: u32| (ago + shift).min(days - 1);
        Subject {
            name,
            span: (span(s.span.0), span(s.span.1)),
            searches: s.searches.to_vec(),
            pages: lines(s.pages).collect(),
        }
    };
    let plain = words::SUBJECTS.iter();
    match size {
        Size::Day => {
            let few = plain.take(2);
            few.map(|s| of(s, s.workspace.into(), 0)).collect()
        }
        Size::Week => {
            let few = plain.take(5);
            few.map(|s| of(s, s.workspace.into(), 0)).collect()
        }
        Size::Month => plain.map(|s| of(s, s.workspace.into(), 0)).collect(),
        Size::Year => {
            const AGAIN: [&str; 9] = [
                "",
                " · notes",
                " · spring",
                " · second pass",
                " · summer",
                " · for Ola",
                " · autumn",
                " · archive",
                " · ideas",
            ];
            (0..100)
                .map(|i| {
                    let s = &words::SUBJECTS[i % words::SUBJECTS.len()];
                    let round = i / words::SUBJECTS.len();
                    let name = format!("{}{}", s.workspace, AGAIN[round % AGAIN.len()]);
                    let mut subject = of(s, name, round as u32 * 40);
                    // Older ones are smaller, and their pages are their own.
                    if round > 0 {
                        subject.pages.truncate(2 + i % 9);
                        for (url, _) in &mut subject.pages {
                            url.push_str(&format!("?round={round}"));
                        }
                    }
                    subject
                })
                .collect()
        }
    }
}

fn searches(plan: &mut Plan, dice: &mut Dice, size: Size, subjects: &[Subject]) {
    let days = size.days();
    let total = size.searches();
    let everyday: Vec<(String, String)> = lines(words::DAILY).collect();
    for n in 0..total {
        // Spread evenly over the days, the newest last.
        let ago = days - 1 - (n * days as usize / total) as u32;
        let hour = 8 + dice.below(if ago == 0 { 2 } else { 14 }) as u32;
        let minute = dice.below(60) as u32;
        let open: Vec<usize> = (0..subjects.len())
            .filter(|i| {
                let (first, last) = subjects[*i].span;
                first >= ago && last <= ago
            })
            .collect();
        // The big ones are asked about most.
        let weight: usize = open.iter().map(|i| subjects[*i].pages.len()).sum();
        let mut pick = dice.below(weight);
        let subject = open.iter().copied().find(|i| {
            let size = subjects[*i].pages.len();
            let here = pick < size;
            pick = pick.saturating_sub(size);
            here
        });
        let (words, workspace, pages) = match subject.filter(|_| dice.below(100) < 68) {
            Some(i) => {
                let s = &subjects[i];
                // Early ones in the list are what they come back to.
                let one = dice
                    .below(s.searches.len())
                    .min(dice.below(s.searches.len() + 2));
                let one = one.min(s.searches.len() - 1);
                let stays = dice.below(100) < 22;
                (s.searches[one].to_owned(), stays.then_some(i), &s.pages)
            }
            None => {
                let all = words::EVERYDAY;
                let one = dice.below(all.len()).min(dice.below(all.len() + 6));
                (all[one.min(all.len() - 1)].to_owned(), None, &everyday)
            }
        };
        let mut rows = Vec::new();
        let from = dice.below(pages.len());
        for k in 0..pages.len().min(6) {
            let (url, title) = &pages[(from + k) % pages.len()];
            let says = words::SAYS[dice.below(words::SAYS.len())];
            rows.push([url.clone(), title.clone(), format!("{words}: {says}")]);
        }
        let ms = at(ago, hour, minute);
        if dice.below(100) < 45 {
            let (url, title) = (rows[0][0].clone(), rows[0][1].clone());
            plan.at(ms + 40_000, Act::Visit(url, title));
        }
        plan.at(
            ms,
            Act::Search {
                workspace,
                words,
                rows,
            },
        );
    }
}

/// The places somebody opens every day, and a few pages that only land on
/// Today.
fn daily(plan: &mut Plan, dice: &mut Dice, days: u32) {
    let all: Vec<(String, String)> = lines(words::DAILY).collect();
    for ago in (0..days).rev() {
        for n in 0..6 + dice.below(7) {
            let (url, title) = all[dice.below(all.len())].clone();
            let hour = 8 + if ago == 0 { n % 3 } else { n } as u32;
            plan.at(at(ago, hour, dice.below(60) as u32), Act::Visit(url, title));
        }
        if ago == 0 || dice.below(100) < 60 {
            let n = 1 + dice.below(3);
            let from = dice.below(all.len());
            let group = (0..n)
                .map(|k| all[(from + k) % all.len()].clone())
                .collect();
            plan.at(
                at(ago, 8, 10 + dice.below(40) as u32),
                Act::Pages {
                    workspace: None,
                    group,
                },
            );
        }
    }
}

fn tasks(plan: &mut Plan, size: Size) {
    let days = size.days();
    let past = |ago: u32| ago.min(days - 1);
    let lists: Vec<TaskProject> = words::LISTS
        .iter()
        .zip(LISTS_INKS)
        .enumerate()
        .map(|(n, ((title, notes, headings), ink))| TaskProject {
            id: made_at(at(days - 1, 7, 50), n),
            title: (*title).into(),
            notes: (*notes).into(),
            headings: headings.iter().map(|h| (*h).into()).collect(),
            ink,
        })
        .collect();
    for list in &lists {
        plan.at(at(days - 1, 7, 50), Act::List(list.clone()));
    }
    let rows = words::TASKS.lines().filter(|l| l.contains('|'));
    let keep = match size {
        Size::Day => 4,
        Size::Week => 2,
        Size::Month | Size::Year => 1,
    };
    for (n, row) in rows.enumerate() {
        let parts: Vec<&str> = row.split('|').map(str::trim).collect();
        let [title, list, written, due, time, done, marks] = parts[..] else {
            continue;
        };
        if n % keep != 0 {
            continue;
        }
        let list = list.parse::<usize>().ok().and_then(|i| lists.get(i));
        let written = past(written.parse().unwrap_or(1));
        let mut task = blank(title);
        task.project = list.map(|l| l.id);
        task.due = due.parse().ok().and_then(date);
        task.due_time = (!time.is_empty()).then(|| time.to_owned());
        let mut then = Vec::new();
        for mark in marks.split_whitespace() {
            let (key, value) = mark.split_once(':').unwrap_or((mark, ""));
            match key {
                "!" => task.plan.priority = TaskPriority::Low,
                "!!" => task.plan.priority = TaskPriority::Medium,
                "!!!" => task.plan.priority = TaskPriority::High,
                "!!!!" => task.plan.priority = TaskPriority::Urgent,
                "daily" => task.repeat = every(1, zephium_core::tasks::RepeatUnit::Day),
                "weekly" => task.repeat = every(1, zephium_core::tasks::RepeatUnit::Week),
                "monthly" => task.repeat = every(1, zephium_core::tasks::RepeatUnit::Month),
                "h" => task.plan.heading = Some(value.replace('_', " ")),
                "m" => task.plan.duration = value.parse().ok(),
                "s" => task.plan.steps = steps(value),
                "someday" => task.plan.someday = true,
                "agent" => task.context.owner = Owner::Agent,
                "doing" => then.push(TaskState::Running),
                "waiting" => then.push(TaskState::Waiting),
                label => {
                    if let Some(label) = label.strip_prefix('#') {
                        task.plan.labels.push(label.into());
                    }
                }
            }
        }
        let morning = at(written, 8, 5 + n as u32 % 50);
        task.id = made_at(morning, 100 + n);
        let id = task.id;
        plan.at(morning, Act::Task(Box::new(task)));
        if let Ok(ago) = done.parse::<u32>() {
            let ms = at(past(ago), 10, n as u32 % 40).max(morning + 60_000);
            plan.at(ms, Act::Change(id, TaskChange::Complete));
        }
        for state in then {
            plan.at(at(0, 9, 30), Act::Change(id, TaskChange::MoveTo(state)));
        }
    }
    let rounds = match size {
        Size::Day => 0,
        Size::Week => 1,
        Size::Month => 2,
        Size::Year => 24,
    };
    for n in 0..rounds * words::DONE.len() {
        let ago = 1 + (n * (days as usize - 1) / (rounds * words::DONE.len())) as u32;
        let ago = past(ago);
        let mut task = blank(words::DONE[(n * 7) % words::DONE.len()]);
        task.id = made_at(at(ago, 8, 20), 1000 + n);
        task.due = date(-(ago as i32));
        task.project = lists.get(5 + n % 2).map(|l| l.id);
        let id = task.id;
        plan.at(at(ago, 8, 20), Act::Task(Box::new(task)));
        plan.at(
            at(ago, 11 + (n % 9) as u32, n as u32 % 60),
            Act::Change(id, TaskChange::Complete),
        );
    }
}

/// An id as one made then would be, the same at every writing: the app orders
/// by id where nothing else tells two apart.
fn made_at(ms: i64, n: usize) -> ResourceId {
    ResourceId::from(((ms as u128) << 80) | n as u128)
}

fn every(every: u16, unit: zephium_core::tasks::RepeatUnit) -> Option<zephium_core::tasks::Repeat> {
    Some(zephium_core::tasks::Repeat {
        every,
        unit,
        weekdays: 0,
        month_day: None,
        from: zephium_core::tasks::RepeatFrom::Due,
        until: None,
    })
}

fn steps(of: &str) -> Vec<TaskStep> {
    let (done, all) = of.split_once('/').unwrap_or(("0", of));
    let (done, all): (usize, usize) = (done.parse().unwrap_or(0), all.parse().unwrap_or(0));
    const NAMES: [&str; 5] = [
        "Gather what is there",
        "First pass",
        "Check it against the notes",
        "Send it round",
        "Put it away",
    ];
    (0..all.min(NAMES.len()))
        .map(|i| TaskStep {
            id: ResourceId::generate().to_string(),
            title: NAMES[i].into(),
            completed: i < done,
        })
        .collect()
}

fn blank(title: &str) -> Task {
    Task {
        plan: Box::default(),
        id: ResourceId::generate(),
        title: title.into(),
        notes: String::new(),
        due: None,
        due_time: None,
        deadline: None,
        repeat: None,
        project: None,
        context: TaskContext {
            owner: Owner::Person,
            workspace: None,
            cards: vec![],
            source: None,
            watch: None,
        },
        state: TaskState::Ready,
        run: false,
        review: false,
    }
}

fn notes(plan: &mut Plan, dice: &mut Dice, size: Size, subjects: &[Subject]) {
    use base64::Engine as _;
    let days = size.days();
    let mut all: Vec<String> = words::NOTES.iter().map(|n| (*n).to_owned()).collect();
    let mut interview = words::INTERVIEW_HEAD.to_owned();
    for (n, (asked, said)) in words::INTERVIEW.iter().cycle().take(28).enumerate() {
        // A question is a heading the first time only.
        let head = match n < words::INTERVIEW.len() {
            true => format!("## {asked}"),
            false => format!("**{asked}**"),
        };
        interview.push_str(&format!(
            "\n{head}\n`{:02}:{:02}` {said}\n",
            n * 2,
            n * 37 % 60
        ));
    }
    all.push(interview);
    let count = match size {
        Size::Day => 4,
        Size::Week => 12,
        Size::Month => all.len(),
        Size::Year => all.len() * 8,
    };
    let workspace = |words: &str| {
        const ABOUT: [(&str, &str); 8] = [
            ("Film", "Pottery"),
            ("Shot list", "Pottery"),
            ("Interview", "Pottery"),
            ("Loft", "Flat"),
            ("Flats,", "Flat"),
            ("Long file", "Tidepool"),
            ("Japan", "Japan"),
            ("Kurs", "Farbkorrektur"),
        ];
        let head = words.lines().next().unwrap_or_default();
        let (_, name) = ABOUT.iter().find(|(mark, _)| head.contains(mark))?;
        subjects.iter().position(|s| s.name.starts_with(name))
    };
    for n in 0..count {
        let mut words = all[n % all.len()].clone();
        if n >= all.len() {
            let round = n / all.len() + 1;
            words = words.replacen('\n', &format!(" ({round})\n"), 1);
        }
        while words.contains("PICTURE") {
            let data = base64::engine::general_purpose::STANDARD.encode(draw::shot(dice));
            let picture = format!("![Photo](data:image/jpeg;base64,{data})");
            words = words.replacen("PICTURE", &picture, 1);
        }
        let words = words.replace("\nTITLE", "");
        let ago = (days - 1) - (n * (days as usize - 1) / count) as u32;
        let ms = at(ago, 11 + dice.below(8) as u32, dice.below(60) as u32);
        let workspace = workspace(&words);
        plan.at(ms, Act::Note { words, workspace });
    }
}

fn questions(plan: &mut Plan, size: Size, subjects: &[Subject]) {
    let days = size.days();
    let everyday: Vec<(String, String)> = lines(words::DAILY).collect();
    let rows = words::ASKED.lines().filter(|l| l.contains('|'));
    let asked = rows.enumerate().filter_map(|(n, row)| {
        let mut parts = row.splitn(5, '|');
        let left = match parts.next()? {
            "a" => asked::Left::Answered,
            "w" => asked::Left::Waiting,
            "f" => asked::Left::Failed,
            _ => asked::Left::Running,
        };
        let subject = parts.next()?.parse::<usize>().ok();
        let ago: u32 = parts.next()?.parse().ok()?;
        Some((n, left, subject, ago, parts.next()?, parts.next()?))
    });
    for (n, left, subject, ago, words, says) in asked {
        // A shorter life has only what was asked in it.
        if ago >= days {
            continue;
        }
        let workspace = subject.filter(|i| *i < subjects.len());
        let pages = workspace.map_or(&everyday, |i| &subjects[i].pages);
        let question = asked::Question {
            words,
            left,
            says,
            pages: pages.iter().skip(n % 3).take(5).cloned().collect(),
        };
        let ms = at(ago, 10, 5 + n as u32);
        // It came after the workspace was made.
        let after = workspace.map_or(ms, |i| ms.max(at(subjects[i].span.0, 9, 45)));
        plan.at(
            after,
            Act::Ask {
                question,
                workspace,
            },
        );
    }
}

/// A page of results as it was read.
struct Read(String);

impl ResultsSource for Read {
    fn load(&self, url: url::Url) -> Reading<Result<ResultsPage, PageFailure>> {
        let html = self.0.clone();
        Box::pin(async move {
            Ok(ResultsPage {
                url,
                html,
                truncated: false,
            })
        })
    }
}

fn escaped(words: &str) -> String {
    words
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('\'', "&#39;")
}

async fn found(words: &str, rows: &[[String; 3]]) -> Result<zephium_search::Subject> {
    let rows = rows.iter().map(|row| {
        let [url, title, text] = row.each_ref().map(|s| escaped(s));
        format!("<article><h2><a href='{url}'>{title}</a></h2><p>{text}</p></article>")
    });
    let source = Read(format!("<main>{}</main>", rows.collect::<String>()));
    let page = HiddenPage {
        reader: &source,
        engine: SearchEngine::DuckDuckGo,
    };
    let request = Request::new(words, zephium_search::Mode::Everything);
    page.search(request, Access::Private, |_| {})
        .await
        .map_err(|e| anyhow!("{words}: {e:?}"))
}

/// Does each thing through the door a person's own action goes through.
struct Hand<'a> {
    profile: &'a Profile,
    product: Product,
    scope: Scope,
    revision: Revision,
    today: Option<WorkspaceId>,
    workspaces: HashMap<usize, WorkspaceId>,
    dice: Dice,
    /// Where the notes are files.
    notes: PathBuf,
    /// A few drawn once: drawing one for every page is what would take long.
    pictures: Vec<Vec<u8>>,
}

fn refused<E: std::fmt::Debug>(of: E) -> anyhow::Error {
    anyhow!("{of:?}")
}

fn files(under: &Path) -> HashSet<PathBuf> {
    let mut all = HashSet::new();
    let mut folders = vec![under.to_owned()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            match entry.file_type() {
                Ok(kind) if kind.is_dir() => folders.push(entry.path()),
                _ => drop(all.insert(entry.path())),
            }
        }
    }
    all
}

/// The card an operation made.
fn made(op: &Operation) -> Option<CardId> {
    op.changes.iter().find_map(|c| match c {
        Change::Card(_, id) => Some(*id),
        _ => None,
    })
}

impl<'a> Hand<'a> {
    async fn new(profile: &'a Profile) -> Result<Self> {
        let product = profile.product();
        let scope = Scope {
            profile: profile.id(),
            space: SpaceId::generate(),
            workspace: None,
        };
        let snapshot = product.snapshot(scope).await.map_err(refused)?;
        anyhow::ensure!(snapshot.spaces.is_empty(), "somebody is here already");
        let mut hand = Self {
            profile,
            product,
            scope,
            revision: snapshot.revision,
            today: None,
            workspaces: HashMap::new(),
            dice: Dice::new(0x4C49_4645),
            notes: PathBuf::new(),
            pictures: {
                let dice = &mut Dice::new(0x5041_4745);
                (0..16).map(|_| draw::page(dice)).collect()
            },
        };
        hand.submit(Intent::SaveSpace(Space {
            id: scope.space,
            name: "Personal".into(),
            order: 0,
            look: Default::default(),
            context: String::new(),
        }))
        .await?;
        let apps = [
            ("Gmail", "https://mail.google.com/"),
            ("Calendar", "https://calendar.google.com/"),
            ("GitHub", "https://github.com/"),
            ("YouTube", "https://www.youtube.com/"),
            ("Figma", "https://www.figma.com/"),
            ("Allegro", "https://allegro.pl/"),
        ];
        for (order, (title, url)) in apps.into_iter().enumerate() {
            hand.submit(Intent::SaveApp(App {
                id: ResourceId::generate(),
                title: title.into(),
                url: url.into(),
                order: order as i32,
            }))
            .await?;
        }
        Ok(hand)
    }

    async fn edit(
        &mut self,
        workspace: Option<WorkspaceId>,
        edit: CanvasEdit,
    ) -> Result<Operation> {
        let scope = Scope {
            workspace,
            ..self.scope
        };
        let op = self
            .product
            .edit(scope, self.revision, edit)
            .await
            .map_err(refused)?;
        self.revision = op.revision;
        Ok(op)
    }

    async fn submit(&mut self, intent: Intent) -> Result<Operation> {
        self.edit(self.today, CanvasEdit::Intent(intent)).await
    }

    fn place(&self, workspace: Option<usize>) -> Option<WorkspaceId> {
        workspace
            .and_then(|i| self.workspaces.get(&i).copied())
            .or(self.today)
    }

    fn visit(&self, url: &str, title: &str) {
        let profile: ProfileId = self.profile.id();
        self.profile
            .store
            .record_visit(profile, url.into(), title.into());
        // It is stamped when it is written, so it is written now.
        self.profile.store.flush();
    }

    async fn act(&mut self, ms: i64, act: Act) -> Result<()> {
        match act {
            Act::Today => {
                self.today = None;
                let op = self.submit(Intent::Today).await?;
                self.today = op.workspace;
            }
            Act::Workspace(i, name) => {
                let op = self.submit(Intent::CreateWorkspace(name)).await?;
                let id = op.workspace.context("no workspace")?;
                self.workspaces.insert(i, id);
            }
            Act::Search {
                workspace,
                words,
                rows,
            } => {
                let place = self.place(workspace);
                let subject = found(&words, &rows).await?;
                let open = CanvasEdit::Intent(Intent::Open {
                    content: Open::Search(words.clone()),
                    origin: Origin::Field,
                });
                let op = self.edit(place, open).await?;
                let card = made(&op).context("no card")?;
                let Intent::SearchFinished { results, .. } =
                    subject.archive(card).map_err(refused)?
                else {
                    anyhow::bail!("nothing to keep");
                };
                let finish = CanvasEdit::FinishSearch {
                    card,
                    opened: op.revision,
                    title: subject.display_name(),
                    results,
                };
                self.edit(place, finish).await?;
                let mut url = url::Url::parse("https://duckduckgo.com/")?;
                url.query_pairs_mut().append_pair("q", &words);
                self.profile
                    .store
                    .record_search(self.profile.id(), words, url.into());
                self.profile.store.flush();
            }
            Act::Pages { workspace, group } => {
                let place = self.place(workspace);
                let pages = group.iter().map(|(url, title)| {
                    let page = Open::Page {
                        url: url.clone(),
                        title: title.clone(),
                    };
                    (page, None)
                });
                let open = Intent::Open {
                    content: Open::Batch(pages.collect()),
                    origin: Origin::Field,
                };
                self.edit(place, CanvasEdit::Intent(open)).await?;
                for (url, _) in group {
                    let picture = self.pictures[self.dice.below(self.pictures.len())].clone();
                    self.product
                        .keep_picture(url, ms / 1000, picture)
                        .await
                        .map_err(refused)?;
                }
            }
            Act::Visit(url, title) => self.visit(&url, &title),
            Act::List(list) => {
                let edit = CanvasEdit::Planner(PlannerEdit::Project(list));
                self.edit(self.today, edit).await?;
            }
            Act::Task(task) => {
                let edit = CanvasEdit::Planner(PlannerEdit::Add(vec![*task], None));
                self.edit(self.today, edit).await?;
            }
            Act::Change(id, change) => {
                let edit = CanvasEdit::Planner(PlannerEdit::Change(vec![id], change));
                self.edit(self.today, edit).await?;
            }
            Act::Note { words, workspace } => {
                let before = files(&self.notes);
                self.note(words, workspace).await?;
                // A file says when it was written by the clock of the machine.
                let when = std::time::UNIX_EPOCH + Duration::from_millis(ms as u64);
                for path in files(&self.notes).difference(&before) {
                    let file = std::fs::File::options().write(true).open(path)?;
                    file.set_modified(when)?;
                }
            }
            Act::Code { work, workspace } => {
                let scope = Scope {
                    workspace: self.place(workspace),
                    ..self.scope
                };
                coding::run(&self.product, scope, work).await?;
                let now = self.product.snapshot(scope).await.map_err(refused)?;
                self.revision = now.revision;
            }
            Act::Ask {
                question,
                workspace,
            } => {
                let scope = Scope {
                    workspace: self.place(workspace),
                    ..self.scope
                };
                asked::ask(&self.product, scope, question).await?;
                // It wrote in its own turn.
                let now = self.product.snapshot(scope).await.map_err(refused)?;
                self.revision = now.revision;
            }
        }
        Ok(())
    }

    async fn note(&mut self, words: String, workspace: Option<usize>) -> Result<()> {
        use zephium_core::notes::{NoteCall, NoteResponse};
        let call = NoteCall::Create {
            request_id: ResourceId::generate().to_string(),
            markdown: words,
        };
        let scope = Scope {
            workspace: self.today,
            ..self.scope
        };
        let response = self
            .product
            .book(scope, Book::Call(call))
            .await
            .map_err(refused)?;
        let NoteResponse::Applied { summary, .. } = response else {
            anyhow::bail!("the note was not written: {response:?}");
        };
        // Some also lie on the canvas of what they are about.
        if let Some(place) = workspace.and_then(|i| self.workspaces.get(&i).copied()) {
            let open = Intent::Open {
                content: Open::Note {
                    profile: self.profile.id(),
                    id: ResourceId::parse(&summary.id).context("note id")?,
                    title: summary.title.clone(),
                },
                origin: Origin::Field,
            };
            self.edit(Some(place), CanvasEdit::Intent(open)).await?;
        }
        Ok(())
    }

    /// Today stands before them when the window opens.
    async fn finish(mut self) -> Result<()> {
        self.submit(Intent::Enter).await?;
        anyhow::ensure!(self.profile.store.flush(), "not saved");
        Ok(())
    }
}
