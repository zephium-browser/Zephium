//! Tasks and notes as they stand beside a page, and in the middle.

use super::*;
use crate::model::ResourceId;
use crate::shell::places::planner::TaskMenu;
use crate::shell::places::Panel;
use zephium_core::product::{
    CardKind, Owner, PlannerEdit as Edit, Task, TaskContext, TaskList, TaskPlan, TaskProject,
    TaskState,
};
use zephium_core::tasks::{Date, TaskPriority as Weight, TaskStep};

fn task(title: &str, due: Option<Date>) -> Task {
    Task {
        plan: Box::default(),
        id: ResourceId::generate(),
        title: title.into(),
        notes: String::new(),
        due,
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

fn steps(done: usize, names: &[&str]) -> Vec<TaskStep> {
    let steps = names.iter().enumerate();
    steps
        .map(|(i, name)| TaskStep {
            id: ResourceId::generate().to_string(),
            title: (*name).into(),
            completed: i < done,
        })
        .collect()
}

fn seed(shots: &mut Shots) -> anyhow::Result<()> {
    shots.bench.update(|s, _, cx| {
        let today = s.today();
        let day = |n: i32| today.add_days(n);
        let projects = [
            ("Winter exhibition", "Opening night at the print studio on 8 January."),
            ("New headphones", ""),
            ("Home", ""),
        ]
        .map(|(title, notes)| TaskProject {
            id: ResourceId::generate(),
            title: title.into(),
            notes: notes.into(),
            headings: if notes.is_empty() {
                vec![]
            } else {
                vec!["Catalogue".into(), "Opening night".into()]
            },
        });
        let [show, sound, home] = projects.each_ref().map(|p| Some(p.id));
        let page = |n: usize| {
            let mut pages = s.cards().iter().filter(|c| matches!(c.kind, CardKind::Page(_)));
            pages.nth(n).map(|c| c.id).into_iter().collect::<Vec<_>>()
        };
        let here = s.workspace();
        let mut tasks = vec![
            Task {
                due_time: Some("15:00".into()),
                project: sound,
                notes: "Under 400, and they have to be quiet on a plane.".into(),
                plan: Box::new(TaskPlan {
                    duration: Some(30),
                    steps: steps(
                        2,
                        &["Read three reviews", "Try them on at the shop", "Ask about returns"],
                    ),
                    ..Default::default()
                }),
                context: TaskContext {
                    owner: Owner::Person,
                    workspace: here,
                    cards: page(1),
                    source: None,
                    watch: None,
                },
                ..task("Choose the headphones", day(0))
            },
            Task {
                project: show,
                plan: Box::new(TaskPlan {
                    priority: Weight::Urgent,
                    ..Default::default()
                }),
                ..task("Send the print estimate to Ada", day(-1))
            },
            Task {
                due_time: Some("11:30".into()),
                project: show,
                plan: Box::new(TaskPlan {
                    heading: Some("Catalogue".into()),
                    duration: Some(20),
                    ..Default::default()
                }),
                ..task("Call Leon about the proofs", day(0))
            },
            task("Reply to the landlord", day(0)),
            Task {
                project: show,
                plan: Box::new(TaskPlan {
                    priority: Weight::High,
                    heading: Some("Catalogue".into()),
                    labels: vec!["print".into()],
                    steps: steps(1, &["Cover", "Captions", "Print copy"]),
                    ..Default::default()
                }),
                deadline: day(9),
                ..task(
                    "Prepare the winter catalogue with all the photographs from last year’s opening",
                    day(0),
                )
            },
            Task {
                project: home,
                ..task("Water the olive tree", day(0))
            },
            Task {
                project: show,
                plan: Box::new(TaskPlan {
                    heading: Some("Opening night".into()),
                    ..Default::default()
                }),
                ..task("Order flowers for the entrance", day(3))
            },
            Task {
                due_time: Some("09:00".into()),
                ..task("Dentist", day(6))
            },
            Task {
                project: home,
                ..task("Find a frame for the hall", None)
            },
            Task {
                plan: Box::new(TaskPlan {
                    someday: true,
                    ..Default::default()
                }),
                ..task("Look at trains to Gdańsk", None)
            },
        ];
        tasks.extend(["Pay the studio rent", "Book the photographer"].map(|t| task(t, day(0))));
        let finished = tasks[10..].iter().map(|t| t.id).collect::<Vec<_>>();
        let doing = tasks[0].id;
        for project in projects {
            s.commit_plan(Edit::Project(project), cx);
        }
        s.commit_plan(Edit::Add(tasks, None), cx);
        use zephium_core::product::TaskChange as Change;
        s.commit_plan(Edit::Change(finished, Change::Complete), cx);
        s.commit_plan(Edit::Change(vec![doing], Change::MoveTo(TaskState::Running)), cx);
    })?;
    shots.bench.settle(|_| true, |s| s.settled_tasks())
}

/// The first page fills the middle.
fn page(shots: &mut Shots) -> anyhow::Result<()> {
    shots.bench.update(|s, w, cx| {
        s.quiet(cx);
        let page = s
            .cards()
            .iter()
            .find(|c| matches!(c.kind, CardKind::Page(_)));
        if let Some(id) = page.map(|c| c.id) {
            s.open_card(id, w, cx);
        }
    })?;
    shots.rest()
}

fn open(shots: &mut Shots, title: &str) -> anyhow::Result<()> {
    shots.bench.update(|s, w, cx| {
        if let Some(id) = s.task_named(title) {
            s.open_pin(id, w, cx);
        }
    })
}

pub(super) fn tasks(shots: &mut Shots) -> anyhow::Result<()> {
    field::pages(shots)?;
    seed(shots)?;
    page(shots)?;
    shots
        .bench
        .update(|s, _, cx| s.show_panel(Some(Panel::Tasks), cx))?;
    shots.film("01-comes", 8)?;
    shots.take("02-beside")?;
    shots.bench.update(|s, _, cx| {
        s.agent_works(
            "Reply to the landlord",
            TaskState::NeedsYou,
            "Needs your OK to send on Gmail",
        );
        s.agent_works("Call Leon", TaskState::Running, "Reading 3 pages");
        cx.notify();
    })?;
    shots.take("03-agent")?;
    open(shots, "Choose the headphones")?;
    shots.film("04-unfolds", 6)?;
    shots.take("05-open")?;
    for (n, menu) in [
        ("06-day", TaskMenu::Day as fn(ResourceId) -> TaskMenu),
        ("07-state", TaskMenu::State),
        ("08-project", TaskMenu::Project),
        ("09-priority", TaskMenu::Priority),
        ("10-more", TaskMenu::Task),
        ("10-add", TaskMenu::Add),
    ] {
        shots.bench.update(|s, w, cx| {
            if let Some(id) = s.task_named("Choose the headphones") {
                s.task_menu(menu(id), w, cx);
            }
        })?;
        shots.take(n)?;
        shots.bench.update(|s, _, _| s.menu = None)?;
    }
    shots.bench.update(|s, w, cx| s.places_escape(w, cx))?;
    shots.take("11-folded")?;
    shots
        .bench
        .update(|s, w, cx| s.write_in_place("Call Anna tomorrow 17:00 #home for 30 min", w, cx))?;
    shots.take("12-writing")?;
    shots.bench.update(|s, w, cx| {
        s.write_in_place("", w, cx);
        s.task_menu(TaskMenu::Lists, w, cx);
    })?;
    shots.take("13-lists")?;
    shots.bench.update(|s, w, cx| {
        s.menu = None;
        s.run_command("/", w, cx);
        s.write_in_place("win", w, cx);
    })?;
    shots.take("14-found")?;
    shots.bench.update(|s, w, cx| {
        s.places_escape(w, cx);
        s.split_panel(cx);
    })?;
    shots.film("15-grows", 8)?;
    shots.take("16-whole")?;
    open(shots, "Prepare the winter catalogue")?;
    shots.take("17-whole-open")?;
    shots.bench.update(|s, w, cx| {
        s.places_escape(w, cx);
        s.tasks_on_board(cx);
    })?;
    shots.rest()?;
    shots.bench.update(|s, _, cx| {
        s.agent_works(
            "Reply to the landlord",
            TaskState::NeedsYou,
            "Needs your OK to send on Gmail",
        );
        s.agent_works("Call Leon", TaskState::Running, "Reading 3 pages");
        cx.notify();
    })?;
    shots.take("18-board")?;
    open(shots, "Prepare the winter catalogue")?;
    shots.take("19-board-open")?;
    shots.bench.update(|s, w, cx| {
        s.places_escape(w, cx);
        s.tasks_in_list(TaskList::Anytime, w, cx);
    })?;
    shots.take("20-anytime")?;
    shots.bench.update(|s, w, cx| {
        use crate::shell::places::{TaskRow, TaskState as At, TasksView};
        let row = |title: &str, at, detail: &str| TaskRow {
            detail: detail.to_owned().into(),
            run: true,
            agent: true,
            ..TaskRow::new(ResourceId::generate(), title.to_owned(), at)
        };
        s.split_panel(cx);
        s.set_tasks(
            TasksView {
                tasks: vec![
                    row("Reply to the landlord", At::Waiting, ""),
                    row("Compare headphones under 400", At::Running, ""),
                    row(
                        "Trains to Gdańsk",
                        At::Done,
                        "Leave at 7:40, change in Warsaw",
                    ),
                ],
                ..Default::default()
            },
            cx,
        );
        s.places.done_open = true;
        s.show_runs(w, cx);
    })?;
    shots.take("21-agents-work")?;
    Ok(())
}

pub(super) fn empty(shots: &mut Shots) -> anyhow::Result<()> {
    field::pages(shots)?;
    page(shots)?;
    shots
        .bench
        .update(|s, _, cx| s.show_panel(Some(Panel::Tasks), cx))?;
    shots.take("beside")?;
    shots.bench.update(|s, _, cx| s.split_panel(cx))?;
    shots.take("whole")
}

/// The day beside the page, the week in the middle, and the focus.
pub(super) fn time(shots: &mut Shots) -> anyhow::Result<()> {
    use zephium_core::product::TaskChange as Change;
    field::pages(shots)?;
    seed(shots)?;
    shots.bench.update(|s, _, cx| {
        let today = s.today();
        let at = |title: &str, day: i32, time: &str, long: u32| Task {
            due_time: Some(time.into()),
            plan: Box::new(TaskPlan {
                duration: Some(long),
                ..Default::default()
            }),
            ..task(title, today.add_days(day))
        };
        let mut tasks = vec![
            at("Write the opening text", 0, "09:00", 90),
            at("Coffee with Mara", 0, "13:00", 45),
            at("Review the proofs", 0, "15:15", 30),
            at("Swim", 0, "18:30", 60),
            at("Call the insurer", 1, "15:00", 60),
            at("Pack the crates", 1, "15:00", 60),
            at("Look through the lights", 1, "17:00", 90),
            at("Write to the printer", 1, "17:00", 60),
            at("Collect the keys", 1, "17:15", 30),
            at("Buy tape", 1, "17:30", 30),
            at("Hang the first room", 1, "10:00", 180),
            at("Lunch with Leon", 1, "13:30", 60),
            at("Print the captions", 2, "09:30", 60),
            at("Choose the paper with the printer", 2, "10:00", 90),
            at("Train to Warsaw", 3, "07:40", 170),
            at("Pick up the frames", -1, "16:00", 45),
        ];
        let done = at("Send the invoice", 0, "10:45", 30);
        let id = done.id;
        tasks.push(done);
        s.commit_plan(Edit::Add(tasks, None), cx);
        s.commit_plan(Edit::Change(vec![id], Change::Complete), cx);
    })?;
    shots.bench.settle(|_| true, |s| s.settled_tasks())?;
    page(shots)?;
    shots
        .bench
        .update(|s, _, cx| s.show_panel(Some(Panel::Time), cx))?;
    shots.rest()?;
    shots.take("01-beside")?;
    shots.bench.update(|s, w, cx| {
        if let Some(day) = s.today().add_days(1) {
            s.open_calendar_on(day, false, w, cx);
        }
    })?;
    shots.take("01-same-hour")?;
    shots.bench.update(|s, w, cx| {
        let today = s.today();
        s.open_calendar_on(today, false, w, cx);
        s.loose_tasks(cx)
    })?;
    shots.take("02-without-a-day")?;
    shots
        .bench
        .update(|s, w, cx| s.draw_slot([19 * 60 + 30, 21 * 60], false, w, cx))?;
    shots.take("03-draws")?;
    shots
        .bench
        .update(|s, w, cx| s.draw_slot([19 * 60 + 30, 21 * 60], true, w, cx))?;
    shots.rest()?;
    types(shots, "Dinner with Ada")?;
    shots.take("04-names")?;
    press(shots, keys("enter", 1))?;
    shots.rest()?;
    shots
        .bench
        .update(|s, _, cx| s.hold_slot("Swim", 17 * 60, cx))?;
    shots.take("05-moves")?;
    shots.bench.update(|s, w, cx| {
        s.places_escape(w, cx);
        if let Some(id) = s.planned("Swim") {
            s.unfold(id, false, w, cx);
        }
    })?;
    shots.take("06-open")?;
    shots.bench.update(|s, _, cx| {
        s.fold_task(cx);
        s.calendar_month(cx);
    })?;
    shots.take("07-month")?;
    shots.bench.update(|s, w, cx| {
        let today = s.today();
        s.open_calendar_on(today, false, w, cx);
        s.calendar_week(cx);
        s.unfold_focus(false, cx);
    })?;
    shots.film("08-focus-unfolds", 5)?;
    shots.take("09-focus")?;
    shots.bench.update(|s, _, cx| s.unfold_focus(true, cx))?;
    shots.take("10-sites")?;
    shots.bench.update(|s, _, cx| {
        let on = s.planned("Choose the headphones");
        s.start_focus(80, on, cx);
        s.unfold_focus(false, cx);
    })?;
    shots.take("11-running")?;
    shots.bench.update(|s, _, cx| s.fold_focus(cx))?;
    shots.take("11-running-line")?;
    shots.bench.update(|s, w, cx| {
        s.end_rounds(cx);
        let today = s.today();
        s.open_calendar_on(today, true, w, cx);
    })?;
    shots.film("12-grows", 5)?;
    shots.take("13-week")?;
    shots.bench.update(|s, w, cx| {
        if let Some(id) = s.planned("Print the captions") {
            s.unfold(id, false, w, cx);
        }
    })?;
    shots.take("14-week-open")?;
    shots.bench.update(|s, w, cx| {
        s.places_escape(w, cx);
        let today = s.today();
        s.open_calendar_on(today, false, w, cx);
    })?;
    shots.take("15-day-whole")?;
    shots.bench.update(|s, _, cx| s.show_time_spent(true, cx))?;
    shots.take("16-spent-none")?;
    shots.bench.update(|s, _, cx| {
        use zephium_core::time::{BucketTime, Overview, SiteTime, TimeReport};
        let minutes = [
            0, 0, 0, 0, 0, 0, 0, 0, 24, 51, 38, 44, 12, 27, 55, 40, 31, 18, 6,
        ];
        let bucket = |i: usize| BucketTime {
            browse_ms: minutes.get(i).copied().unwrap_or(0) * 60_000,
            work_ms: 0,
        };
        let site = |name: &str, minutes: i64| SiteTime {
            site: name.into(),
            spent_ms: minutes * 60_000,
            opens: 4,
            series: vec![],
        };
        let data = Overview {
            report: TimeReport {
                buckets: (0..24).map(bucket).collect(),
                sites: vec![
                    site("youtube.com", 84),
                    site("github.com", 71),
                    site("wikipedia.org", 26),
                ],
                ..Default::default()
            },
            workspaces: vec![("Winter exhibition".into(), 212 * 60_000)],
            focused_today: 75 * 60_000,
            ..Default::default()
        };
        s.present_time(data, cx);
    })?;
    shots.take("17-spent")?;
    shots.bench.update(|s, _, cx| s.split_panel(cx))?;
    shots.take("18-spent-beside")
}

/// Before anything is planned.
pub(super) fn empty_time(shots: &mut Shots) -> anyhow::Result<()> {
    field::pages(shots)?;
    page(shots)?;
    shots
        .bench
        .update(|s, _, cx| s.show_panel(Some(Panel::Time), cx))?;
    shots.take("beside")?;
    shots.bench.update(|s, _, cx| s.split_panel(cx))?;
    shots.take("whole")
}

const EXHIBITION: &str = "# Winter exhibition
The first room is about **light**. Keep the two small prints together, with a little more air above them.

PAGE
## Before the opening
- [x] Reserve the press
- [ ] Check the paper stock
- [ ] Send the final dimensions to Mara

> Start with the palest ink and work towards the shadows.

### Prices so far
1. Frames, 420 for twelve
2. Paper, 96 a ream

Try a second proof on *warm white* paper, and look at <https://www.apple.com/iphone/> for the captions.";

fn write_notes(shots: &mut Shots) -> anyhow::Result<()> {
    use zephium_core::notes::NoteCall;
    use zephium_host::product::Book;
    let notes = [
        "# Paper sizes\nCut four test sheets before Friday. The A2 ones go to the framer.",
        "# Gallery visit with the whole family and everyone who said that they would come along\nThe west wall catches the last light, so the big print goes there and not by the door.",
        "Milk, bread, the good olives",
        "# Places to print",
        "# Questions for the landlord\nWho pays for the boiler? Can the bikes stay in the yard?",
        "# Lisbon in January\nFly on the 9th, back on the 14th. Alfama is steep with a suitcase.",
        EXHIBITION,
    ];
    let count = notes.len();
    shots.bench.update(|s, _, _| {
        let page = s
            .cards()
            .iter()
            .find(|c| c.title.starts_with("Whiplash"))
            .map(|c| format!("[Whiplash](page:{})", c.id))
            .unwrap_or_default();
        for text in notes {
            drop(s.store.link.book(Book::Call(NoteCall::Create {
                request_id: ResourceId::generate().to_string(),
                markdown: text.replace("PAGE", &page),
            })));
        }
    })?;
    shots
        .bench
        .update(|s, _, cx| s.show_panel(Some(Panel::Notes), cx))?;
    for _ in 0..20 {
        shots.rest()?;
        let there = shots.bench.read(|s| s.notes_listed());
        if there == count {
            return Ok(());
        }
        shots.bench.update(|s, w, cx| s.list_notes_again(w, cx))?;
    }
    anyhow::bail!("the notes did not come")
}

pub(super) fn notebook(shots: &mut Shots) -> anyhow::Result<()> {
    field::pages(shots)?;
    page(shots)?;
    write_notes(shots)?;
    shots.take("01-beside")?;
    shots.bench.update(|s, w, cx| {
        let id = s.note_named("Winter exhibition");
        s.note_menu(id, w, cx);
    })?;
    shots.take("02-menu")?;
    shots.bench.update(|s, w, cx| {
        s.menu = None;
        s.write_in_place("lis", w, cx);
    })?;
    shots.take("03-found")?;
    shots.bench.update(|s, w, cx| s.write_in_place("", w, cx))?;
    shots.rest()?;
    shots.bench.update(|s, w, cx| {
        s.open_named_note("Winter exhibition", w, cx);
    })?;
    shots.take("04-open")?;
    shots
        .bench
        .update(|s, w, cx| s.write_line(14, "/", w, cx))?;
    shots.take("05-slash")?;
    shots
        .bench
        .update(|s, w, cx| s.write_line(14, "See @", w, cx))?;
    shots.take("06-mention")?;
    shots
        .bench
        .update(|s, w, cx| s.mark_line(1, 22..27, w, cx))?;
    shots.take("07-marked")?;
    shots.bench.update(|s, _, cx| s.split_panel(cx))?;
    shots.film("08-grows", 8)?;
    shots.take("09-whole")?;
    shots
        .bench
        .update(|s, w, cx| s.open_named_note("Places to print", w, cx))?;
    shots.take("10-short")?;
    shots.bench.update(|s, _, cx| s.notes_fail(cx))?;
    shots.take("11-failed")?;
    Ok(())
}

/// Presses each key as a person does, and lets the window follow.
fn press(shots: &mut Shots, keys: impl Iterator<Item = gpui::Keystroke>) -> anyhow::Result<()> {
    let bench = &mut *shots.bench;
    for key in keys {
        bench.cx.update_window(bench.window, |_, w, cx| {
            w.draw(cx).clear(cx);
            w.dispatch_keystroke(key, cx);
        })?;
        bench.cx.run_until_parked();
    }
    Ok(())
}

fn keys(key: &'static str, times: usize) -> impl Iterator<Item = gpui::Keystroke> {
    (0..times).filter_map(move |_| gpui::Keystroke::parse(key).ok())
}

fn types(shots: &mut Shots, lines: &str) -> anyhow::Result<()> {
    let keys = lines.chars().map(|c| match c {
        '\n' => gpui::Keystroke {
            key: "enter".into(),
            ..Default::default()
        },
        c => gpui::Keystroke {
            key: c.to_lowercase().to_string(),
            key_char: Some(c.to_string()),
            ..Default::default()
        },
    });
    press(shots, keys)
}

/// A note as it comes into being, key by key.
pub(super) fn writing(shots: &mut Shots) -> anyhow::Result<()> {
    field::pages(shots)?;
    page(shots)?;
    shots
        .bench
        .update(|s, _, cx| s.show_panel(Some(Panel::Notes), cx))?;
    shots.rest()?;
    shots.bench.update(|s, w, cx| s.start_note("", w, cx))?;
    shots.rest()?;
    types(shots, "# Next edition")?;
    shots.take("01-title")?;
    types(shots, "\nThe west room gets the **light**")?;
    shots.take("02-bold")?;
    types(
        shots,
        " first, so the large prints go there.\n## Before Friday\n",
    )?;
    types(
        shots,
        "[] Order twelve frames\nSend the sizes to Mara\nAsk about the *warm* paper",
    )?;
    shots.take("03-list")?;
    press(shots, keys("shift-left", 5))?;
    shots.take("04-marked")?;
    press(shots, keys("shift-up", 2))?;
    shots.take("05-lines")?;
    types(shots, "x")?;
    press(shots, keys("cmd-z", 1))?;
    press(shots, keys("end", 1))?;
    types(
        shots,
        "\n\n1. One\nTwo\n\n> Start with the palest ink.\n\n```\nlet ink = 3;",
    )?;
    shots.take("06-more")?;
    shots.bench.update(|s, _, cx| s.split_panel(cx))?;
    shots.take("07-whole")
}

pub(super) fn empty_notes(shots: &mut Shots) -> anyhow::Result<()> {
    field::pages(shots)?;
    page(shots)?;
    shots
        .bench
        .update(|s, _, cx| s.show_panel(Some(Panel::Notes), cx))?;
    shots.take("beside")?;
    shots.bench.update(|s, w, cx| s.show_all_notes(w, cx))?;
    shots.take("list")?;
    shots.bench.update(|s, _, cx| s.split_panel(cx))?;
    shots.take("whole")
}
