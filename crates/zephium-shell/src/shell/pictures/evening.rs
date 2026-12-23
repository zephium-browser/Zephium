//! Coming back in the evening, with six at work and with nobody.

use super::tools::{steps, task};
use super::*;
use crate::model::ResourceId;
use crate::shell::places::planner::TaskMenu;
use crate::shell::places::{Panel, Suggestion};
use crate::shell::work::{Asked, At, Doer, Job, Pretend};
use zephium_core::product::{
    self as p, PlannerEdit as Edit, Task, TaskChange, TaskContext, TaskPlan, WorkState,
};
use zephium_host::cards::outside::Coder;

fn moment(s: &Shell, day: i32, hour: i8, minute: i8) -> i64 {
    let today = s.today().add_days(day).unwrap();
    jiff::civil::date(today.year() as i16, today.month() as i8, today.day() as i8)
        .at(hour, minute, 0, 0)
        .to_zoned(jiff::tz::TimeZone::system())
        .unwrap()
        .timestamp()
        .as_millisecond()
}

/// Everybody who works on it, as it was at ten past ten.
fn six(s: &mut Shell) {
    let seen = s.cards();
    let seen = seen
        .iter()
        .find_map(|card| s.board.borrow().media.picture(card.id));
    let at = |h, m| Some(moment(s, 0, h, m));
    let here = s
        .workspace()
        .map(|id| (id, s.store.state.canvas.workspace.name.clone().into()));
    let claude = || Doer::Agent("Claude Code".into());
    let codex = || Doer::Agent("Codex".into());
    let job = |title: &'static str, doer, state, line: &'static str, from, to| Job {
        id: ResourceId::generate(),
        title: title.into(),
        doer,
        at: state,
        line: line.into(),
        from,
        to,
        place: here.clone(),
    };
    let jobs = vec![
        job(
            "Search",
            codex(),
            At::Stopped,
            "The disk was full, 22 minutes lost",
            at(19, 10),
            at(21, 12),
        ),
        job(
            "Ad blocker",
            codex(),
            At::Ready,
            "Reads 12 more kinds of rules",
            at(18, 40),
            at(21, 26),
        ),
        job(
            "Voice",
            codex(),
            At::Ready,
            "Found why it answers late, not proven yet",
            at(20, 15),
            at(21, 48),
        ),
        job(
            "Window",
            claude(),
            At::Asks,
            "Asks since 20:40",
            at(19, 25),
            None,
        ),
        job(
            "Tools",
            claude(),
            At::Working,
            "Draws your hours beside theirs",
            at(18, 55),
            None,
        ),
        job(
            "Main agent",
            claude(),
            At::Working,
            "Turns answers into cards",
            at(20, 5),
            None,
        ),
        job(
            "Search",
            codex(),
            At::Working,
            "Reads prices from local shops",
            at(21, 34),
            None,
        ),
        job(
            "Windows check",
            codex(),
            At::Working,
            "Builds on the Windows PC",
            at(21, 5),
            None,
        ),
        job(
            "Full check of everything",
            Doer::Zephium,
            At::Planned,
            "Starts by itself",
            at(23, 15),
            None,
        ),
    ];
    let asks = vec![Asked {
        about: "Window asks since 20:40",
        asks: "Should the card on the left stay open when you go to a page?",
        means: "It floats over the page now. If it stays, every page is 262 points narrower.",
        answers: vec!["Let it stay", "Let it float"],
        place: s.workspace(),
    }];
    s.work.pretend = Some(Pretend {
        pictures: seen.map(|seen| (jobs[1].id, seen)).into_iter().collect(),
        now: moment(s, 0, 22, 10),
        away: Some(moment(s, 0, 20, 50)),
        jobs,
        asks,
    });
}

/// A day of somebody who never gave anything away.
fn nobody(s: &mut Shell) {
    s.work.pretend = Some(Pretend {
        pictures: Default::default(),
        now: moment(s, 0, 9, 40),
        away: None,
        jobs: vec![],
        asks: vec![],
    });
}

fn plan(shots: &mut Shots, evening: bool) -> anyhow::Result<()> {
    shots.bench.update(|s, _, cx| {
        let today = s.today();
        let here = s.workspace().filter(|_| evening);
        let at = |title: &str, day: i32, time: &str, long: u32| Task {
            due_time: (!time.is_empty()).then(|| time.into()),
            plan: Box::new(TaskPlan {
                duration: (long > 0).then_some(long),
                ..Default::default()
            }),
            context: TaskContext {
                workspace: here,
                ..task(title, None).context
            },
            ..task(title, today.add_days(day))
        };
        let (tasks, over) = if evening {
            let mut dinner = at("Dinner with Ada", 0, "19:45", 60);
            dinner.context.workspace = None;
            let mut landlord = at("Reply to the landlord", 0, "", 0);
            landlord.context.workspace = None;
            (
                vec![
                    at("Look at the three drawings", 0, "22:30", 30),
                    landlord,
                    at("Record the search for the film", 1, "", 0),
                    at("Decide on the licence", 2, "", 0),
                ],
                vec![dinner],
            )
        } else {
            let mut catalogue = at("Prepare the winter catalogue", 0, "", 0);
            catalogue.plan.steps = steps(1, &["Cover", "Captions", "Print copy"]);
            (
                vec![
                    catalogue,
                    at("Call Leon about the proofs", 0, "11:30", 20),
                    at("Choose the headphones", 0, "15:00", 30),
                    at("Swim", 0, "18:30", 60),
                    at("Reply to the landlord", 0, "", 0),
                    at("Buy tape and labels", 0, "", 0),
                ],
                vec![
                    at("Water the olive tree", 0, "", 0),
                    at("Send the print estimate to Ada", 0, "", 0),
                ],
            )
        };
        let done = over.iter().map(|t| t.id).collect();
        s.commit_plan(Edit::Add([tasks, over].concat(), None), cx);
        s.commit_plan(Edit::Change(done, TaskChange::Complete), cx);
    })?;
    shots.bench.settle(|_| true, |s| s.settled_tasks())
}

fn project(shots: &mut Shots, name: &str) -> anyhow::Result<()> {
    let before = shots.bench.read(|s| s.workspace());
    shots.bench.update(|s, _, _| {
        s.then(
            m::Ask::Edit(Intent::CreateWorkspace(name.into())),
            Shell::switched,
        );
    })?;
    shots.bench.settle(
        |_| true,
        |s| s.workspace() != before && s.waiting_edits.borrow().is_empty(),
    )
}

pub(super) fn evening(shots: &mut Shots) -> anyhow::Result<()> {
    project(shots, "Zephium 2.0")?;
    field::pages(shots)?;
    plan(shots, true)?;
    shots.bench.update(|s, _, cx| {
        six(s);
        s.quiet(cx);
        s.work.unfolds += 1;
        cx.notify();
        s.show_all(cx);
    })?;
    shots.take("01-workspace")?;
    shots.bench.update(|s, w, cx| {
        let today = s.today();
        s.open_calendar_on(today, false, w, cx);
        s.show_panel(Some(Panel::Time), cx);
    })?;
    shots.take("02-time")?;
    shots.bench.update(|s, w, cx| {
        s.show_panel(None, cx);
        let day = s
            .store
            .state
            .places
            .active
            .iter()
            .find(|row| row.day.is_some());
        if let Some(id) = day.map(|row| row.id) {
            s.switch_workspace(id, w, cx);
        }
    })?;
    shots.rest()?;
    shots.take("03-today")
}

/// The words beside a workspace's name, by names of every length.
pub(super) fn names(shots: &mut Shots) -> anyhow::Result<()> {
    let names = [
        "Zephium 2.0",
        "I want to know how many people read my website without cookies",
        "Donaudampfschifffahrtsgesellschaftskapitän",
        "Haushaltsversicherungsunterlagen für die Steuererklärung",
    ];
    for (i, name) in names.into_iter().enumerate() {
        project(shots, name)?;
        field::pages(shots)?;
        shots.bench.update(|s, _, cx| {
            six(s);
            s.quiet(cx);
            cx.notify();
        })?;
        shots.take(&format!("{i}-asks"))?;
        if i == 1 {
            shots.bench.update(|s, w, cx| s.new_field(w, cx))?;
            shots.film(&format!("{i}-field"), 8)?;
            shots.bench.update(|s, w, cx| s.field.close(w, cx))?;
            shots.rest()?;
        }
        shots.bench.update(|s, _, cx| {
            if let Some(pretend) = &mut s.work.pretend {
                pretend.asks.clear();
                pretend.jobs.retain(|job| job.title == "Ad blocker");
            }
            cx.notify();
        })?;
        shots.take(&format!("{i}-ready"))?;
    }
    Ok(())
}

pub(super) fn morning(shots: &mut Shots) -> anyhow::Result<()> {
    for name in ["A flat in Lisbon", "New headphones", "Winter exhibition"] {
        project(shots, name)?;
        field::pages(shots)?;
    }
    plan(shots, false)?;
    shots.bench.update(|s, w, cx| {
        nobody(s);
        s.quiet(cx);
        let day = s
            .store
            .state
            .places
            .active
            .iter()
            .find(|row| row.day.is_some());
        if let Some(id) = day.map(|row| row.id) {
            s.switch_workspace(id, w, cx);
        }
    })?;
    shots.rest()?;
    shots.take("01-today")?;
    shots.bench.update(|s, w, cx| {
        let today = s.today();
        s.open_calendar_on(today, false, w, cx);
        s.show_panel(Some(Panel::Time), cx);
    })?;
    shots.take("02-time")
}

/// Tasks that are with somebody else, and a plan that has not begun.
pub(super) fn given(shots: &mut Shots) -> anyhow::Result<()> {
    project(shots, "Winter exhibition")?;
    field::pages(shots)?;
    plan(shots, false)?;
    let coder = |kind: &str| format!("{{\"kind\":\"{kind}\"}}");
    let step = |title: &str, doer: p::Doer, after: Vec<u8>| p::PlanStep {
        due: None,
        title: title.into(),
        assignment: p::Assignment {
            review: doer != p::Doer::Person,
            doer,
            start_ms: None,
            without: vec![],
        },
        after,
    };
    let code = |kind: &str| p::Doer::Coding {
        agent: coder(kind),
        folder: std::env::temp_dir().join("exhibition-site"),
    };
    let steps = vec![
        step("Compare three printers", p::Doer::Zephium, vec![]),
        step("Build the opening page", code("codex"), vec![0]),
        step("Write the captions", code("claude"), vec![0]),
        step("Choose the paper", p::Doer::Person, vec![0]),
    ];
    let mut proposed = steps.clone();
    shots.bench.update(|s, _, cx| {
        s.commit_plan(Edit::Accept(steps), cx);
    })?;
    shots
        .bench
        .settle(|_| true, |s| s.settled_tasks() && s.work.given.len() == 4)?;
    shots.rest()?;
    shots.bench.update(|s, _, cx| {
        s.work.coders = Some(
            ["claude", "codex"]
                .iter()
                .filter_map(|kind| Coder::named(&coder(kind)))
                .collect(),
        );
        for item in &mut s.work.given {
            let (state, line) = match item.title.as_str() {
                "Compare three printers" => (
                    WorkState::Review,
                    "Two print on matte paper by Friday. The third needs ten days.",
                ),
                "Build the opening page" => (WorkState::Working, "Sets the first pictures"),
                "Write the captions" => (WorkState::NeedsYou, "In English as well?"),
                _ => continue,
            };
            item.state = state;
            item.line = line.into();
        }
        s.quiet(cx);
        s.show_panel(Some(Panel::Tasks), cx);
    })?;
    shots.rest()?;
    shots.take("01-list")?;
    for (name, title) in [
        ("02-ready", "Compare three printers"),
        ("03-asks", "Write the captions"),
    ] {
        shots.bench.update(|s, w, cx| {
            if let Some(id) = s.task_named(title) {
                s.open_pin(id, w, cx);
            }
        })?;
        shots.take(name)?;
    }
    shots.bench.update(|s, w, cx| {
        if let Some(id) = s.task_named("Buy tape and labels") {
            s.open_pin(id, w, cx);
        }
    })?;
    // The menu hangs on the button once that has been drawn.
    shots.rest()?;
    shots.bench.update(|s, w, cx| {
        if let Some(id) = s.task_named("Buy tape and labels") {
            s.task_menu(TaskMenu::Who(id), w, cx);
        }
    })?;
    shots.take("04-who")?;
    super::tools::press(shots, super::tools::keys("escape", 1))?;
    proposed.push(step("Send the invitations", p::Doer::Person, vec![1, 2]));
    shots.bench.update(|s, _, cx| {
        s.menu = None;
        s.quiet(cx);
        s.set_suggestions(
            vec![Suggestion {
                id: ResourceId::generate(),
                text: "".into(),
                from: "".into(),
                holds: "".into(),
                watches: false,
                steps: proposed,
            }],
            cx,
        );
        s.show_panel(Some(Panel::Needs), cx);
    })?;
    shots.rest()?;
    shots.take("05-plan")
}
