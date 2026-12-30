use super::*;
use zephium_core::{
    product::*,
    tasks::{Date, TaskPriority, TaskStep},
};

const TITLES: [&str; 9] = [
    "Return the studio keys",
    "Send the print estimate to Ada",
    "Prepare the winter catalogue",
    "Call Leon about the proofs",
    "Compare trains to Gdańsk",
    "Review the paper samples",
    "Pick up a frame for the hall",
    "Find a bakery near the apartment",
    "Water the olive tree",
];

pub(super) fn day(s: &mut Shell, n: u8, today: Date, cx: &mut Context<Shell>) {
    let projects = ["Winter exhibition", "Gdańsk", "Home"]
        .into_iter()
        .enumerate()
        .map(|(i, title)| TaskProject {
            id: (100 + i as u128).into(),
            title: title.into(),
            notes: if i == 0 {
                "Opening night at the print studio on 8 January.".into()
            } else {
                String::new()
            },
            ink: 1,
            headings: vec!["Catalogue".into(), "Studio".into(), "Opening night".into()],
        })
        .collect::<Vec<_>>();
    let list = match n {
        2 => TaskList::Upcoming,
        5 => TaskList::Project(projects[0].id),
        _ => TaskList::Today,
    };
    let rows = TITLES
        .into_iter()
        .enumerate()
        .take(if n == 3 { 0 } else { 9 })
        .map(|(i, title)| {
            let date = if n == 2 {
                [1, 1, 2, 2, 2, 5, 5, 10, 14][i]
            } else {
                [-2, -1, 0, 0, 0, 0, 0, 0, 0][i]
            };
            let project = if n == 5 {
                Some(0)
            } else {
                [
                    None,
                    Some(0),
                    Some(0),
                    None,
                    Some(1),
                    Some(0),
                    Some(2),
                    Some(1),
                    None,
                ][i]
            };
            let run = match i {
                4 => Some((55.into(), TaskState::Running)),
                7 => Some((56.into(), TaskState::Done)),
                _ => None,
            };
            let title = if n == 5 {
                [
                    "Send the print estimate to Ada",
                    "Prepare the winter catalogue",
                    "Call Leon about the proofs",
                    "Return the studio keys",
                    "Review the paper samples",
                    "Pick up frames for the large prints",
                    "Check the guest list",
                    "Order flowers for the entrance",
                    "Confirm the photographer",
                ][i]
            } else {
                title
            };
            TaskSummary {
                id: (i as u128 + 1).into(),
                title: title.into(),
                due: today.add_days(date),
                time: match i {
                    3 => Some("11:30".into()),
                    6 => Some("16:00".into()),
                    _ => None,
                },
                deadline: None,
                project: project.map(|j| projects[j].id),
                priority: if i == 1 || i == 2 {
                    TaskPriority::High
                } else {
                    TaskPriority::None
                },
                duration: match i {
                    2 => Some(45),
                    5 => Some(20),
                    8 => Some(5),
                    _ => None,
                },
                labels: vec![],
                heading: (n == 5).then(|| projects[0].headings[i / 3].clone()),
                someday: false,
                state: TaskState::Ready,
                steps: if i == 2 { (1, 3) } else { (0, 0) },
                agent: run.is_some(),
                run,
                workspace: None,
                page: None,
            }
        })
        .collect();
    s.present_tasks(
        list,
        TaskPage {
            rows,
            more: false,
            revision: 0,
        },
        projects,
        cx,
    );
}

pub(super) fn interact(s: &mut Shell, n: u8, today: Date, w: &mut Window, cx: &mut Context<Shell>) {
    match n {
        1=>s.write_in_place("Call Anna tomorrow 5pm #home !high 30min",w,cx),
        4=>s.edit_task(Box::new(zephium_core::product::Task{
            id:3.into(),title:TITLES[2].into(),notes:"Use the warm white stock for the cover. Send Ada a copy before printing.\nhttps://example.org/catalogue".into(),due:Some(today),due_time:None,deadline:None,repeat:None,project:Some(100.into()),
            context:TaskContext{owner:Owner::Person,workspace:None,cards:vec![],source:None,watch:None},
            state:TaskState::Ready,run:false,review:false,plan:Box::new(TaskPlan{duration:Some(45),priority:TaskPriority::High,steps:["Choose a cover photograph","Check captions and credits","Export a print copy"].into_iter().enumerate().map(|(i,title)|TaskStep{id:i.to_string(),title:title.into(),completed:i==0}).collect(),..Default::default()})
        }),false,0,w,cx),
        6=>{s.plan_move(1,false,cx);s.plan_move(3,true,cx);}
        7=>s.split_panel(zephium_shell::places::Panel::Tasks, cx),
        _=>{}
    }
}

pub(super) async fn pins(seed: &mut Seed) -> anyhow::Result<()> {
    seed.workspace("Winter exhibition").await?;
    seed.edit(CanvasEdit::Enter {
        leaving: None,
        sidebar: seed.scope.space,
    })
    .await?;
    let project = TaskProject {
        id: 100.into(),
        title: "Winter exhibition".into(),
        notes: String::new(),
        headings: vec![],
        ink: 1,
    };
    seed.edit(CanvasEdit::Planner(PlannerEdit::Project(project)))
        .await?;
    for (i, title) in [
        "Prepare the winter catalogue",
        "Choose the cover photograph",
    ]
    .into_iter()
    .enumerate()
    {
        let id = (i as u128 + 1).into();
        let task = zephium_core::product::Task {
            id,
            title: title.into(),
            notes: String::new(),
            due: Some(TODAY.parse().unwrap()),
            due_time: None,
            deadline: None,
            repeat: None,
            project: Some(100.into()),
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
            plan: Default::default(),
        };
        seed.edit(CanvasEdit::Planner(PlannerEdit::Add(vec![task], None)))
            .await?;
        seed.edit(CanvasEdit::Planner(PlannerEdit::Pin(
            id,
            zephium_core::product::Bounds {
                x: 0,
                y: i as i32 * 104,
                width: 296,
                height: 76,
            },
        )))
        .await?;
        if i == 1 {
            seed.edit(CanvasEdit::Planner(PlannerEdit::Change(
                vec![id],
                TaskChange::Complete,
            )))
            .await?;
        }
    }
    Ok(())
}
