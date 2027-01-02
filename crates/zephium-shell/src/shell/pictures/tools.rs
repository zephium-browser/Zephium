//! Tasks and notes as they stand beside a page, and in the middle.

use super::*;
use crate::model::ResourceId;
use crate::shell::places::hands::At;
use crate::shell::places::planner::TaskMenu;
use crate::shell::places::Panel;
use zephium_core::product::{
    CardKind, Owner, PlannerEdit as Edit, Task, TaskContext, TaskList, TaskPlan, TaskProject,
    TaskState,
};
use zephium_core::tasks::{Date, TaskPriority as Weight, TaskStep};

pub(in crate::shell) fn task(title: &str, due: Option<Date>) -> Task {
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

pub(super) fn steps(done: usize, names: &[&str]) -> Vec<TaskStep> {
    let steps = names.iter().enumerate();
    steps
        .map(|(i, name)| TaskStep {
            id: ResourceId::generate().to_string(),
            title: (*name).into(),
            completed: i < done,
        })
        .collect()
}

pub(super) fn seed(shots: &mut Shots) -> anyhow::Result<()> {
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
            ink: match title {
                "Home" => 6,
                "New headphones" => 8,
                _ => 1,
            },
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
pub(super) fn page(shots: &mut Shots) -> anyhow::Result<()> {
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

pub(super) fn open(shots: &mut Shots, title: &str) -> anyhow::Result<()> {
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
    shots.bench.update(|s, _, cx| s.bring(Panel::Tasks, cx))?;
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
    ] {
        shots.bench.update(|s, w, cx| {
            if let Some(id) = s.task_named("Choose the headphones") {
                s.task_menu(menu(id), w, cx);
            }
        })?;
        shots.take(n)?;
        press(shots, keys("escape", 1))?;
    }
    shots.bench.update(|s, w, cx| s.escape(w, cx))?;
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
        s.escape(w, cx);
        s.split_panel(Panel::Tasks, cx);
    })?;
    shots.film("15-grows", 8)?;
    shots.take("16-whole")?;
    open(shots, "Prepare the winter catalogue")?;
    shots.take("17-whole-open")?;
    shots.bench.update(|s, w, cx| {
        s.escape(w, cx);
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
        s.escape(w, cx);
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
        s.split_panel(Panel::Tasks, cx);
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

/// Everything a task goes through in the card.
pub(super) fn beside(shots: &mut Shots) -> anyhow::Result<()> {
    field::pages(shots)?;
    page(shots)?;
    shots.bench.update(|s, _, cx| s.bring(Panel::Tasks, cx))?;
    shots.take("01-empty")?;
    seed(shots)?;
    shots.take("02-list")?;
    shots.bench.update(|s, w, cx| s.write_a_task(w, cx))?;
    types(shots, "Send the invoice to Maya tomorrow at 3, high")?;
    shots.take("03-writes")?;
    let part = |shots: &mut Shots, id: &'static str| {
        shots.bench.update(|s, w, cx| s.press_part(id, w, cx))
    };
    part(shots, "day")?;
    shots.film("04-unfolds", 8)?;
    shots.take("05-day")?;
    part(shots, "list")?;
    shots.take("06-lists")?;
    part(shots, "priority")?;
    shots.take("07-priority")?;
    press(shots, keys("enter", 1))?;
    shots.film("08-adds", 10)?;
    shots.take("09-added")?;
    press(shots, keys("down", 3))?;
    shots.take("10-cursor")?;
    press(shots, keys("x", 1))?;
    press(shots, keys("shift-down", 2))?;
    shots.take("11-several")?;
    shots.bench.update(|s, w, cx| s.escape(w, cx))?;
    shots.rest()?;
    press(shots, keys("e", 1))?;
    shots.film("12-ticks", 14)?;
    open(shots, "Choose the headphones")?;
    shots.film("13-opens", 8)?;
    shots.take("14-open")?;
    press(shots, keys("down", 1))?;
    shots.take("15-next")?;
    press(shots, keys("d", 1))?;
    shots.take("16-day-menu")?;
    shots.bench.update(|s, w, cx| s.escape(w, cx))?;
    shots.rest()?;
    shots.bench.update(|s, w, cx| s.escape(w, cx))?;
    shots.take("17-back")
}

/// Presses at a place, or lets go there.
pub(super) fn hand(
    shots: &mut Shots,
    at: gpui::Point<gpui::Pixels>,
    down: bool,
) -> anyhow::Result<()> {
    shots
        .bench
        .cx
        .update_window(shots.bench.window, |_, w, cx| {
            let button = gpui::MouseButton::Left;
            let event = if down {
                gpui::PlatformInput::MouseDown(gpui::MouseDownEvent {
                    button,
                    position: at,
                    click_count: 1,
                    ..Default::default()
                })
            } else {
                gpui::PlatformInput::MouseUp(gpui::MouseUpEvent {
                    button,
                    position: at,
                    click_count: 1,
                    ..Default::default()
                })
            };
            w.dispatch_event(event, cx);
        })?;
    Ok(())
}

/// Carries what is held to a place.
pub(super) fn carry(shots: &mut Shots, to: gpui::Point<gpui::Pixels>) -> anyhow::Result<()> {
    shots
        .bench
        .cx
        .update_window(shots.bench.window, |_, w, cx| {
            let moved = gpui::MouseMoveEvent {
                position: to,
                pressed_button: Some(gpui::MouseButton::Left),
                ..Default::default()
            };
            w.dispatch_event(gpui::PlatformInput::MouseMove(moved), cx);
        })?;
    Ok(())
}

/// All tasks in the middle: the list, one of them open, and the board.
pub(super) fn whole(shots: &mut Shots) -> anyhow::Result<()> {
    field::pages(shots)?;
    page(shots)?;
    seed(shots)?;
    shots
        .bench
        .update(|s, _, cx| s.show_panel(Some(Panel::Tasks), cx))?;
    shots.take("01-list")?;
    let open = |shots: &mut Shots, name: &'static str| {
        shots.bench.update(|s, w, cx| {
            if let Some(id) = s.task_named(name) {
                s.unfold(id, false, w, cx)
            }
        })
    };
    open(shots, "Choose the headphones")?;
    shots.film("02-opens", 8)?;
    shots.take("03-open")?;
    shots.bench.update(|s, w, cx| s.escape(w, cx))?;
    shots.film("04-closes", 8)?;
    let middle = |shots: &mut Shots, name: &str| {
        let seat = shots.bench.read(|s| s.task_seat(name));
        seat.map(|b| b.center())
            .ok_or_else(|| anyhow::anyhow!("no place for {name}"))
    };
    let from = middle(shots, "Reply to the landlord")?;
    let to = middle(shots, "Choose the headphones")?;
    hand(shots, from, true)?;
    carry(
        shots,
        from + gpui::point(
            zephium_ui::tokens::space::s8(),
            zephium_ui::tokens::space::s8(),
        ),
    )?;
    shots.rest()?;
    carry(shots, to)?;
    shots.film("05-carried", 6)?;
    shots.take("06-carried")?;
    hand(shots, to, false)?;
    shots.film("07-lands", 6)?;
    shots.take("08-landed")?;
    shots.bench.update(|s, _, cx| {
        let dir = std::path::PathBuf::from(std::env::var("ZEPHIUM_PAGES").unwrap_or_default());
        let file = std::fs::read(dir.join("teenage.png")).ok();
        let image = file.and_then(|bytes| crate::media::decode(&bytes, 512));
        let pages = s.cards().iter();
        let mut pages = pages.filter(|c| matches!(c.kind, CardKind::Page(_)));
        if let Some((page, image)) = pages.nth(1).map(|c| c.id).zip(image) {
            s.board.borrow_mut().media.pretend_seen(page, image);
        }
        s.tasks_on_board(cx)
    })?;
    shots.take("09-board")?;
    let from = middle(shots, "Reply to the landlord")?;
    let to = middle(shots, "Choose the headphones")?;
    hand(shots, from, true)?;
    carry(
        shots,
        from + gpui::point(
            zephium_ui::tokens::space::s8(),
            zephium_ui::tokens::space::s8(),
        ),
    )?;
    shots.rest()?;
    carry(
        shots,
        to - gpui::point(gpui::Pixels::ZERO, zephium_ui::tokens::space::s24()),
    )?;
    shots.film("10-carried", 8)?;
    shots.take("11-carried")?;
    hand(
        shots,
        to - gpui::point(gpui::Pixels::ZERO, zephium_ui::tokens::space::s24()),
        false,
    )?;
    shots.film("12-lands", 8)?;
    shots.take("13-landed")?;
    // Onto a day of the week.
    let from = middle(shots, "Call Leon about the proofs")?;
    let day = middle(shots, "Choose the headphones")?;
    let high = middle(shots, "Send the print estimate to Ada")?.y;
    let day = gpui::point(day.x, high - zephium_ui::tokens::space::s32() * 3.6);
    let step = zephium_ui::tokens::space::s8();
    hand(shots, from, true)?;
    carry(shots, from + gpui::point(step, step))?;
    shots.rest()?;
    carry(shots, day)?;
    shots.film("15-day", 5)?;
    shots.take("16-day")?;
    hand(shots, day, false)?;
    shots.film("17-day-takes", 6)?;
    shots.take("18-day-took")?;
    open(shots, "Prepare the winter catalogue")?;
    shots.take("14-board-open")
}

pub(super) fn empty(shots: &mut Shots) -> anyhow::Result<()> {
    field::pages(shots)?;
    page(shots)?;
    shots.bench.update(|s, _, cx| s.bring(Panel::Tasks, cx))?;
    shots.take("beside")?;
    shots
        .bench
        .update(|s, _, cx| s.split_panel(Panel::Tasks, cx))?;
    shots.take("whole")?;
    let add = |shots: &mut Shots, tasks: fn(Date) -> Vec<Task>| {
        shots.bench.update(|s, _, cx| {
            let tasks = tasks(s.today());
            s.commit_plan(Edit::Add(tasks, None), cx);
        })?;
        shots.bench.settle(|_| true, |s| s.settled_tasks())
    };
    add(shots, |today| {
        vec![task("Call Leon about the proofs", Some(today))]
    })?;
    shots.take("one")?;
    add(shots, |today| {
        vec![
            Task {
                due_time: Some("09:00".into()),
                ..task("Dentist", today.add_days(1))
            },
            task("Send the print estimate to Ada", today.add_days(1)),
            task("Order flowers for the entrance", today.add_days(3)),
            task("Find a frame for the hall", None),
        ]
    })?;
    shots.take("ahead")
}

/// The day beside the page, the week in the middle, and the focus.
pub(super) fn time(shots: &mut Shots) -> anyhow::Result<()> {
    use zephium_core::product::TaskChange as Change;
    field::pages(shots)?;
    seed(shots)?;
    shots.bench.update(|s, _, cx| {
        super::evening::nobody(s);
        s.bring(Panel::Time, cx)
    })?;
    shots
        .bench
        .settle(|_| true, |s| s.list_called("Home").is_some())?;
    shots.bench.update(|s, _, cx| {
        let today = s.today();
        let [show, home] = ["Winter exhibition", "Home"].map(|list| s.list_called(list));
        let at = |title: &str, day: i32, time: &str, long: u32| Task {
            project: match title {
                "Swim" | "Buy tape" | "Call the insurer" | "Coffee with Mara" => home,
                "Lunch with Leon" | "Train to Warsaw" | "Send the invoice" => None,
                _ => show,
            },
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
    shots.bench.update(|s, _, cx| s.bring(Panel::Time, cx))?;
    shots.rest()?;
    shots.take("01-beside")?;
    shots
        .bench
        .update(|s, _, cx| s.round_ended("Write the opening text", cx))?;
    shots.take("01-round-ended")?;
    shots.bench.update(|s, w, cx| {
        s.end_rounds(cx);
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
        s.escape(w, cx);
        if let Some(id) = s.planned("Swim") {
            s.unfold_at(At::Time, id, w, cx);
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
            s.unfold_at(At::Time, id, w, cx);
        }
    })?;
    shots.take("14-week-open")?;
    shots.bench.update(|s, w, cx| {
        s.escape(w, cx);
        let today = s.today();
        s.open_calendar_on(today, false, w, cx);
    })?;
    shots.take("15-day-whole")?;
    shots.bench.update(|s, w, cx| {
        if let Some(id) = s.planned("Review the proofs") {
            s.unfold_at(At::Time, id, w, cx);
        }
    })?;
    shots.take("15-day-whole-open")?;
    shots.bench.update(|s, w, cx| {
        s.escape(w, cx);
        s.time_for_all(cx);
    })?;
    shots.rest()?;
    shots.take("15-day-whole-planned")?;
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
        // Which part of each hour it took, in tenths.
        let site = |name: &str, tenths: [i64; 11]| {
            let hour = |i: usize| {
                let part = i.checked_sub(8).and_then(|i| tenths.get(i));
                let part = part.copied().unwrap_or(0);
                part * minutes.get(i).copied().unwrap_or(0) * 6_000
            };
            let series: Vec<i64> = (0..24).map(hour).collect();
            SiteTime {
                site: name.into(),
                spent_ms: series.iter().sum(),
                opens: 4,
                series,
            }
        };
        let data = Overview {
            report: TimeReport {
                buckets: (0..24).map(bucket).collect(),
                sites: vec![
                    site("github.com", [2, 5, 6, 3, 0, 4, 5, 2, 3, 0, 0]),
                    site("mail.google.com", [6, 2, 0, 1, 0, 2, 1, 4, 1, 0, 0]),
                    site("wikipedia.org", [0, 1, 1, 4, 0, 1, 2, 1, 1, 0, 0]),
                    site("youtube.com", [0, 0, 1, 0, 8, 1, 0, 0, 3, 7, 9]),
                ],
                ..Default::default()
            },
            workspaces: vec![
                ("Winter exhibition".into(), 212 * 60_000),
                ("Lisbon in spring".into(), 64 * 60_000),
                ("New headphones".into(), 21 * 60_000),
            ],
            focused_today: 75 * 60_000,
            ..Default::default()
        };
        s.present_time(data, cx);
    })?;
    shots.take("17-spent")?;
    shots
        .bench
        .update(|s, _, cx| s.split_panel(Panel::Time, cx))?;
    shots.take("18-spent-beside")
}

/// Before anything is planned.
pub(super) fn empty_time(shots: &mut Shots) -> anyhow::Result<()> {
    field::pages(shots)?;
    page(shots)?;
    shots.bench.update(|s, _, cx| s.bring(Panel::Time, cx))?;
    shots.take("beside")?;
    shots
        .bench
        .update(|s, _, cx| s.split_panel(Panel::Time, cx))?;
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

Try a second proof on *warm white* paper, and look at <https://www.apple.com/iphone/> for the captions.
TASK";

fn write_notes(shots: &mut Shots) -> anyhow::Result<()> {
    let task = task("Hang the first room", None);
    let link = format!("[{}](task:{})", task.title, task.id);
    shots.bench.update(|s, _, cx| {
        let task = Task {
            due: s.today().add_days(1),
            due_time: Some("10:00".into()),
            ..task
        };
        s.commit_plan(Edit::Add(vec![task], None), cx);
    })?;
    shots.bench.settle(|_| true, |s| s.settled_tasks())?;
    let exhibition = EXHIBITION.replace("TASK", &link);
    let press = format!(
        "# Places to print\nThe small press by the river, open until six.\n![Window]({})",
        own_picture()?
    );
    let notes = [
        "# Paper sizes\nCut four test sheets before Friday. The A2 ones go to the framer.",
        "# Gallery visit with the whole family and everyone who said that they would come along\nThe west wall catches the last light, so the big print goes there and not by the door.",
        "Milk, bread, the good olives",
        &press,
        "# Questions for the landlord\nWho pays for the boiler? Can the bikes stay in the yard?",
        "# Lisbon in January\nFly on the 9th, back on the 14th. Alfama is steep with a suitcase.",
        &exhibition,
    ];
    keep_notes(shots, &notes)
}

/// Writes these notes, and waits until the list has them.
pub(super) fn keep_notes(shots: &mut Shots, notes: &[&str]) -> anyhow::Result<()> {
    use zephium_core::notes::NoteCall;
    use zephium_host::product::Book;
    let count = shots.bench.read(|s| s.notes_listed()) + notes.len();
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
    shots.bench.update(|s, _, cx| s.bring(Panel::Notes, cx))?;
    for _ in 0..20 {
        shots.rest()?;
        let there = shots.bench.read(|s| s.notes_listed());
        if there >= count {
            return Ok(());
        }
        shots.bench.update(|s, w, cx| s.list_notes_again(w, cx))?;
    }
    anyhow::bail!("the notes did not come")
}

pub(super) fn notebook(shots: &mut Shots) -> anyhow::Result<()> {
    field::pages(shots)?;
    seed(shots)?;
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
    shots
        .bench
        .update(|s, _, cx| s.split_panel(Panel::Notes, cx))?;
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

/// A picture as it is copied into a note.
fn own_picture() -> anyhow::Result<String> {
    use base64::Engine as _;
    let dir = std::path::PathBuf::from(std::env::var("ZEPHIUM_PAGES").unwrap_or_default());
    let picture = image::open(dir.join("teenage.png"))?.crop_imm(0, 0, 1280, 720);
    let mut bytes = std::io::Cursor::new(Vec::new());
    let small = picture.thumbnail(640, 640).into_rgb8();
    small.write_to(&mut bytes, image::ImageFormat::Jpeg)?;
    let data = base64::engine::general_purpose::STANDARD.encode(bytes.into_inner());
    Ok(format!("data:image/jpeg;base64,{data}"))
}

/// A note on the canvas, read and written in.
pub(super) fn note_card(shots: &mut Shots) -> anyhow::Result<()> {
    field::pages(shots)?;
    let page = |s: &Shell| {
        let mut cards = s.cards().iter();
        cards
            .find(|c| matches!(c.kind, CardKind::Page(_)))
            .map(|c| c.id)
    };
    let page = shots
        .bench
        .read(page)
        .ok_or_else(|| anyhow::anyhow!("no page"))?;
    let picture = own_picture()?;
    let words = format!(
        "# Winter exhibition\n\nThe first room is about **light**. Keep the two small prints \
         together.\n[A page](page:{page})\n## Before the opening\n- [x] Reserve the press\n\
         - [ ] Check the paper stock\n- [ ] Send the final dimensions to Mara\n\
         > Start with the palest ink.\n1. Frames, 420 for twelve\n2. Paper, 96 a ream\n\
         ![Picture]({picture})\nThat is the wall."
    );
    shots.bench.update(|s, _, cx| {
        s.set_travel(Duration::ZERO, cx);
        s.new_note(words);
    })?;
    let note = |s: &Shell| {
        let mut cards = s.cards().iter();
        cards
            .find(|c| matches!(c.kind, CardKind::Note(_)))
            .map(|c| c.id)
    };
    shots.bench.settle(|_| true, |s| note(s).is_some())?;
    let id = shots
        .bench
        .read(note)
        .ok_or_else(|| anyhow::anyhow!("no note"))?;
    shots.bench.update(|s, w, cx| {
        if let Some(at) = s.card(id).map(|c| c.bounds) {
            let at = crate::model::Bounds {
                width: 460,
                height: 760,
                ..at
            };
            s.enqueue(crate::model::Ask::Place(vec![(id, at)]));
        }
        s.go_back(w, cx);
    })?;
    shots.bench.settle(
        |_| true,
        |s| s.card(id).is_some_and(|c| c.bounds.width == 460),
    )?;
    shots.bench.update(|s, _, cx| s.go_to(id, cx))?;
    shots.bench.settle(
        |_| true,
        |s| s.notes.contains_key(&id) && s.focus_note.is_none(),
    )?;
    shots.bench.update(|s, w, cx| s.focus_canvas(w, cx))?;
    shots.take("01-read")?;
    shots.bench.update(|s, w, cx| {
        let note = s.notes[&id].0.clone();
        note.update(cx, |note, cx| note.focus(w, cx));
    })?;
    types(shots, "\n- frames\nlabels")?;
    shots.take("02-written")
}

/// Presses each key as a person does, and lets the window follow.
pub(super) fn press(
    shots: &mut Shots,
    keys: impl Iterator<Item = gpui::Keystroke>,
) -> anyhow::Result<()> {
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

pub(super) fn keys(key: &'static str, times: usize) -> impl Iterator<Item = gpui::Keystroke> {
    (0..times).filter_map(move |_| gpui::Keystroke::parse(key).ok())
}

pub(super) fn types(shots: &mut Shots, lines: &str) -> anyhow::Result<()> {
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
    shots.bench.update(|s, _, cx| s.bring(Panel::Notes, cx))?;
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
    shots
        .bench
        .update(|s, _, cx| s.split_panel(Panel::Notes, cx))?;
    shots.take("07-whole")
}

pub(super) fn empty_notes(shots: &mut Shots) -> anyhow::Result<()> {
    field::pages(shots)?;
    page(shots)?;
    shots.bench.update(|s, _, cx| s.bring(Panel::Notes, cx))?;
    shots.take("beside")?;
    shots.bench.update(|s, w, cx| s.show_all_notes(w, cx))?;
    shots.take("list")?;
    shots
        .bench
        .update(|s, _, cx| s.split_panel(Panel::Notes, cx))?;
    shots.take("whole")?;
    shots.bench.update(|s, w, cx| {
        let text =
            "# Paper sizes\nCut four test sheets before Friday. The A2 ones go to the framer.";
        s.write_note(text, w, cx);
    })?;
    shots.rest()?;
    shots.take("one")
}

pub(super) fn bell(shots: &mut Shots) -> anyhow::Result<()> {
    field::pages(shots)?;
    page(shots)?;
    shots.bench.update(|s, _, cx| s.show_bell(cx))?;
    shots.take("00-nothing")?;
    happens(shots)?;
    shots.take("01-panel")?;
    shots.bench.update(|s, _, cx| s.fold_watches(true, cx))?;
    shots.film("02-watching", 4)?;
    shots.take("03-watching")
}

/// What agents did, with something of every kind they leave.
pub(super) fn work(shots: &mut Shots) -> anyhow::Result<()> {
    use crate::shell::places::{Outcome, TaskRow, TaskState as At, TasksView};
    use zephium_core::product::{Came, Changed};
    page(shots)?;
    let cells = |rows: &[&str]| -> Vec<String> { rows.iter().map(|c| (*c).to_owned()).collect() };
    let table = Came::table(
        cells(&["", "Forty copies", "Ready in"]),
        vec![
            cells(&["Atelier Nord", "148 €", "4 days"]),
            cells(&["Print Harbour", "162 €", "2 days"]),
            cells(&["Folio & Son", "171 €", "6 days"]),
            cells(&["Oficina do Papel", "195 €", "9 days"]),
        ],
    );
    let file = |(name, added, removed): (&str, u32, u32)| Changed {
        name: name.to_owned(),
        added,
        removed,
    };
    let many = [
        ("catalogue.css", 84, 31),
        ("plates.html", 46, 2),
        ("index.html", 12, 9),
        ("notes.md", 5, 0),
        ("print.css", 3, 3),
    ];
    let files = Came::files(many.map(file));
    shots.bench.update(|s, w, cx| {
        let ended = |title: &str, said: &str, when: &str, came| TaskRow {
            agent: true,
            run: true,
            outcome: Some(Outcome {
                line: said.to_owned().into(),
                when: Some(when.to_owned().into()),
                came,
                ..Default::default()
            }),
            ..TaskRow::new(ResourceId::generate(), title.to_owned(), At::Done)
        };
        let tasks = vec![
            ended(
                "Which paper takes ink without bleeding",
                "Uncoated from 150 g. Below that the back of the plate shows through.",
                "16:05",
                None,
            ),
            ended(
                "Compare print shops for the catalogue",
                "Atelier Nord is the cheapest for forty copies",
                "14:20",
                table,
            ),
            ended(
                "Put the plates in two columns",
                "The plates stand in two columns now, and each caption stays with its picture when it is printed.",
                "Yesterday",
                files,
            ),
        ];
        let view = TasksView {
            tasks,
            outside: vec![],
        };
        s.set_tasks(view, cx);
        s.show_panel(Some(Panel::Tasks), cx);
        s.show_runs(w, cx);
    })?;
    shots.rest()?;
    shots.take("whole")
}

/// Something of every kind the bell tells.
pub(super) fn happens(shots: &mut Shots) -> anyhow::Result<()> {
    use crate::shell::downloads::{Downloading, Got};
    use crate::shell::places::{Outcome, Suggestion, TaskRow, TaskState as At, TasksView};
    use zephium_core::product::{Due, Reminders};
    shots.bench.update(|s, w, cx| {
        let row = |title: &str, state, detail: &str| TaskRow {
            detail: detail.to_owned().into(),
            agent: true,
            run: true,
            ..TaskRow::new(ResourceId::generate(), title.to_owned(), state)
        };
        let ended = |title: &str, line: &str, when: &str| TaskRow {
            fresh: true,
            outcome: Some(Outcome {
                came: None,
                pictured: false,
                line: line.to_owned().into(),
                picture: None,
                ended_ms: None,
                when: Some(when.to_owned().into()),
            }),
            ..row(title, At::Done, "")
        };
        let tasks = vec![
            row(
                "Book the table at Osteria",
                At::Waiting,
                "Send the booking for four people on Friday at 19:30?",
            ),
            row("Watch the ferry prices", At::Running, ""),
            ended(
                "Compare three print shops",
                "Atelier Nord is the cheapest for forty copies, and the only one that delivers before the opening.",
                "14:20",
            ),
            ended("Morning", "Two replies wait, and the proofs came.", "07:40"),
        ];
        s.set_tasks(
            TasksView {
                tasks,
                outside: vec![],
            },
            cx,
        );
        s.set_suggestions(vec![Suggestion {
            id: ResourceId::generate(),
            text: "You like to sit at the window".into(),
            from: "Read on osteria.it".into(),
            holds: "for this space".into(),
            steps: vec![],
            watches: false,
        }], cx);
        let today = s.today();
        let due = |title: &str, days, time: &str| Due {
            task: ResourceId::generate(),
            title: title.into(),
            space: None,
            date: today.add_days(days).unwrap_or(today),
            time: time.into(),
            moves: true,
        };
        s.rung(
            Reminders {
                say: None,
                due: vec![
                    due("Call Leon about the proofs", 0, "15:00"),
                    due("Pick up the frames", -1, "16:00"),
                ],
                next: None,
            },
            cx,
        );
        let file = |id: &str, name: &str, site: &str, got| Downloading {
            id: id.to_owned().into(),
            name: name.to_owned().into(),
            site: site.to_owned().into(),
            received: 4_200_000,
            total: Some(4_200_000),
            got,
            insecure: false,
            at: jiff::Timestamp::now().as_second(),
        };
        let coming = vec![
            file("4", "setup.dmg", "example.com", Got::Coming),
            file("3", "Catalogue proofs.pdf", "ateliernord.com", Got::Coming),
            file("2", "fonts.zip", "example.org", Got::Coming),
        ];
        s.set_downloads(coming, cx);
        let ended = vec![
            file("4", "setup.dmg", "example.com", Got::Held),
            file("3", "Catalogue proofs.pdf", "ateliernord.com", Got::Done),
            file(
                "2",
                "fonts.zip",
                "example.org",
                Got::Failed("The connection was lost.".into()),
            ),
        ];
        s.set_downloads(ended, cx);
        let watches = watches(s);
        s.pretend_rows(watches, cx);
        w.refresh();
    })
}

fn watches(
    s: &Shell,
) -> Vec<(
    zephium_host::watching::Watching,
    zephium_host::watching::Waiting,
)> {
    use zephium_host::{product::PagePlace, watching::*};
    let now = jiff::Timestamp::now().as_millisecond();
    let pages = s
        .cards()
        .iter()
        .filter(|c| matches!(c.kind, CardKind::Page(_)));
    let data = [
        ("this is under $900", "949 USD", "849 USD", true),
        ("it says Available", "Sold out", "Available", false),
    ];
    type Data = (&'static str, &'static str, &'static str, bool);
    let row = |(card, (words, before, after, fresh)): (zephium_core::product::CardId, Data)| {
        let mut row = Watching::preview(
            s.store.scope().0,
            Options {
                at: PagePlace {
                    url: s.card_url(card)?,
                    selector: "main".into(),
                    quote: String::new(),
                },
                card,
                words: String::from(words),
                minutes: LOCAL_MINUTES,
                until: None,
                signed: false,
                urgent: false,
                account: None,
                complete: None,
            },
            now,
        )?;
        if let Some(plan) = &mut row.plan {
            plan.findings.push(Finding {
                id: "1".into(),
                before: Some(String::from(before)),
                after: String::from(after),
                at: now - 1_200_000,
                seen: !fresh,
                task: None,
            });
        }
        let wait = row.waiting(now, true);
        Some((row, wait))
    };
    pages.map(|c| c.id).zip(data).filter_map(row).collect()
}
