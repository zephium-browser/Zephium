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
