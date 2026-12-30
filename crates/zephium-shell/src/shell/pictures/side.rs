//! The left side with nothing, one and very many things in it.

use super::*;
use crate::shell::places::Panel;
use crate::shell::tools::Tool;
use zephium_core::product::{PlannerEdit as Edit, Task};
use zephium_core::tasks::Date;

fn add(shots: &mut Shots, tasks: fn(Date) -> Vec<Task>) -> anyhow::Result<()> {
    shots.bench.update(|s, _, cx| {
        let tasks = tasks(s.today());
        s.commit_plan(Edit::Add(tasks, None), cx);
    })?;
    shots.bench.settle(|_| true, |s| s.settled_tasks())
}

const NAMES: [&str; 10] = [
    "Send the print estimate to Ada",
    "Book the dentist",
    "Order flowers for the entrance, the white ones from last year if they still have them",
    "Pay the electrician",
    "Read the lease once more",
    "Find a frame for the hall",
    "Reply to the landlord",
    "Bring the camera to be repaired",
    "Ask Mara about the paper",
    "Renew the train card",
];

fn many(today: Date) -> Vec<Task> {
    let hours = ["09:00", "11:30", "15:00", "18:15"];
    (0..29)
        .map(|i| {
            let name = NAMES[i % NAMES.len()];
            let title = match i / NAMES.len() {
                0 => name.to_owned(),
                n => format!("{name}, part {}", n + 1),
            };
            let mut task = tools::task(
                &title,
                today.add_days(match i {
                    0..=2 => -1,
                    3..=16 => 0,
                    n => n as i32 - 15,
                }),
            );
            task.due_time = hours.get(i.wrapping_sub(5)).map(|h| (*h).into());
            task
        })
        .collect()
}

pub(super) fn scenes(shots: &mut Shots) -> anyhow::Result<()> {
    shots.bench.update(|s, _, cx| s.bring(Panel::Notes, cx))?;
    shots.take("20-notes-none")?;
    shots.bench.update(|s, w, cx| s.start_note("", w, cx))?;
    shots.take("21-notes-begun")?;
    shots.bench.update(|s, w, cx| {
        s.show_all_notes(w, cx);
        s.split_panel(Panel::Notes, cx)
    })?;
    shots.take("22-notes-none-whole")?;
    shots
        .bench
        .update(|s, w, cx| s.show_tool(Tool::Home, w, cx))?;
    window::fill(shots)?;
    shots.bench.update(|s, _, cx| {
        s.side.pretends = vec![
            (0, "open"),
            (1, "front"),
            (3, "news"),
            (4, "open"),
            (4, "news"),
        ];
        cx.notify();
    })?;
    shots.take("01-apps")?;
    let front = shots.bench.read(|s| {
        let mut cards = s.cards().iter();
        cards
            .find(|c| matches!(c.kind, CardKind::Page(_)))
            .map(|c| c.id)
    });
    shots.bench.update(|s, w, cx| {
        if let Some(page) = front {
            s.open_card(page, w, cx);
        }
        s.show_bell(cx);
        s.quiet(cx);
    })?;
    shots.film("04-bell-comes", 6)?;
    tools::happens(shots)?;
    shots.take("05-bell")?;
    shots.bench.update(|s, _, cx| {
        s.set_tasks(Default::default(), cx);
        s.set_downloads(vec![], cx);
        s.set_suggestions(vec![], cx);
        s.rung(Default::default(), cx);
        s.pretend_rows(vec![], cx);
    })?;
    shots.take("06-bell-nothing")?;
    tools::press(shots, tools::keys("escape", 1))?;
    shots.bench.update(|s, _, cx| s.bring(Panel::Tasks, cx))?;
    shots.take("10-tasks-none")?;
    add(shots, |today| {
        vec![tools::task("Call Leon about the proofs", Some(today))]
    })?;
    shots.take("11-tasks-one")?;
    tools::open(shots, "Call Leon about the proofs")?;
    shots.take("12-tasks-one-open")?;
    shots.bench.update(|s, w, cx| s.escape(w, cx))?;
    add(shots, many)?;
    shots.take("13-tasks-many")?;
    tools::open(shots, "Pay the electrician")?;
    shots.take("14-tasks-many-open")?;
    shots.bench.update(|s, w, cx| {
        s.escape(w, cx);
        s.split_panel(Panel::Tasks, cx);
    })?;
    shots.take("15-tasks-whole")?;
    shots.bench.update(|s, w, cx| {
        s.show_tool(Tool::Home, w, cx);
        s.bring(Panel::Notes, cx)
    })?;
    tools::keep_notes(
        shots,
        &["# Paper sizes\nCut four test sheets before Friday. The A2 ones go to the framer."],
    )?;
    shots.bench.update(|s, w, cx| s.show_all_notes(w, cx))?;
    shots.take("23-notes-one")?;
    let texts: Vec<String> = (0..29)
        .map(|i| {
            let name = NAMES[i % NAMES.len()];
            match i % 3 {
                0 => format!(
                    "# {name}\nThe west wall catches the last light, so the big print goes there."
                ),
                1 => name.to_owned(),
                _ => format!("# {name} {i}\n- Two copies\n- A pen"),
            }
        })
        .collect();
    let texts: Vec<&str> = texts.iter().map(String::as_str).collect();
    tools::keep_notes(shots, &texts)?;
    shots.bench.update(|s, w, cx| s.show_all_notes(w, cx))?;
    shots.take("24-notes-many")?;
    shots.bench.update(|s, w, cx| {
        s.show_tool(Tool::Home, w, cx);
        s.tools.person_asked += 1;
        cx.notify();
    })?;
    shots.take("30-person")?;
    tools::press(shots, tools::keys("escape", 1))?;
    shots.bench.update(|s, _, cx| s.bring(Panel::Time, cx))?;
    shots.take("31-time")?;
    shots
        .bench
        .update(|s, w, cx| s.show_tool(Tool::Home, w, cx))?;
    let at = |x: f32, y: f32| gpui::point(gpui::px(x), gpui::px(y));
    bar::click(shots, at(28., 252.))?;
    shots.take("32-more")?;
    tools::press(shots, tools::keys("escape", 1))?;
    bar::click(shots, at(170., 28.))?;
    shots.take("33-spaces")?;
    tools::press(shots, tools::keys("escape", 1))?;
    shots.bench.update(|s, _, cx| s.keep_card(false, cx))?;
    shots.take("34-hidden")?;
    shots
        .bench
        .update(|s, w, cx| s.show_tool(Tool::Home, w, cx))?;
    shots.take("34-over-page")
}

/// What a program asks: in the bell, and in the task it is about.
pub(super) fn asked(shots: &mut Shots) -> anyhow::Result<()> {
    use crate::model::ResourceId;
    use crate::shell::places::{TaskRow, TaskState as At, TasksView};
    use zephium_core::product::{Assignment, Doer, TaskQuestion, WorkItem, WorkState};
    const TITLE: &str = "Open the window from its edge";
    window::fill(shots)?;
    tools::happens(shots)?;
    add(shots, |today| {
        ["Call Leon about the proofs", TITLE, "Reply to the landlord"]
            .map(|title| tools::task(title, Some(today)))
            .into()
    })?;
    let ask = |words: &'static str, choices: &'static [&'static str]| {
        move |s: &mut Shell, _: &mut gpui::Window, cx: &mut gpui::Context<Shell>| {
            // What is really there is not read over it.
            s.refresh_work(cx);
            s.work.read = None;
            let task = s.task_named(TITLE).unwrap_or_else(ResourceId::generate);
            let (run, client) = (ResourceId::from(7u128), ResourceId::from(8u128));
            let Some(workspace) = s.workspace() else {
                return;
            };
            let assignment = Assignment {
                doer: Doer::Offered(client),
                review: true,
                start_ms: None,
                without: vec![],
            };
            s.work.given = vec![WorkItem {
                task,
                title: TITLE.into(),
                assignment,
                after: vec![],
                run: Some(run),
                state: WorkState::NeedsYou,
                line: words.into(),
                at_ms: 0,
            }];
            let row = TaskRow {
                agent: true,
                run: true,
                workspace: Some((workspace, "Headphones".into())),
                ..TaskRow::new(run, TITLE.to_owned(), At::Waiting)
            };
            s.set_tasks(
                TasksView {
                    tasks: vec![row],
                    outside: vec![],
                },
                cx,
            );
            s.set_program_questions(
                vec![TaskQuestion {
                    id: ResourceId::generate(),
                    run,
                    workspace,
                    client,
                    words: words.into(),
                    choices: choices.iter().map(|c| (*c).into()).collect(),
                    answered: false,
                }],
                cx,
            );
            cx.notify();
        }
    };
    let short = ask(
        "Should the card on the left stay open when you go to a page?",
        &["Keep it open", "Close it"],
    );
    shots.bench.update(short)?;
    shots.bench.update(|s, _, cx| {
        s.bring(Panel::Tasks, cx);
        s.show_bell(cx);
        s.quiet(cx);
    })?;
    shots.take("01-bell")?;
    shots.bench.update(|s, w, cx| {
        let asked = s.working.programs.asked[0].clone();
        s.write_answer(asked.run, asked.id, w, cx);
    })?;
    tools::types(shots, "Only on a wide window")?;
    shots.take("02-bell-own")?;
    shots.bench.update(ask(
        "Two of the drawings don’t agree about the edge. Which one do I follow for the window on the second screen, and may I throw the other away?",
        &[
            "Follow the first and keep the second in the folder with the old drawings",
            "Follow the second, and throw the first away",
            "Wait until I have looked at both",
        ],
    ))?;
    shots.take("03-bell-long")?;
    tools::open(shots, TITLE)?;
    shots.rest()?;
    shots.take("04-task-long")?;
    let short = ask(
        "Should the card on the left stay open when you go to a page?",
        &["Keep it open", "Close it"],
    );
    shots.bench.update(short)?;
    shots.take("05-task")?;
    shots
        .bench
        .update(|s, _, cx| s.split_panel(Panel::Tasks, cx))?;
    shots.take("06-task-whole")
}
