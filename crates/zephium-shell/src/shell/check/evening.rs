//! One evening with several at work, through the real engine: other programs
//! take what the person gave them, say how it goes, and the person comes back.
use super::*;
use places::Panel;
use zephium_core::product::{
    Assignment, Doer, Owner, PlanStep, PlannerEdit as Edit, ResourceId, Task, TaskChange,
    TaskContext, TaskState, WorkState,
};
use zephium_host::cards::outside::Coder;

const PLACE: &str = "Zephium 2.0";
/// What is given away: its name, who takes it, what is said while it goes on,
/// how it ends and what is said then.
const GIVEN: [[&str; 5]; 6] = [
    [
        "Open the window from its edge",
        "0",
        "Draws the edge at three sizes",
        "needs",
        "Should the card on the left stay open when you go to a page?",
    ],
    [
        "Read prices from local shops",
        "1",
        "Reads the fourth of nine shops",
        "working",
        "",
    ],
    [
        "Read more kinds of rules",
        "1",
        "Goes through the longest list",
        "ready",
        "Reads 12 more kinds. All 340 examples pass.",
    ],
    [
        "Find why it answers late",
        "2",
        "Listens to the same words again",
        "ready",
        "The first word waits for the second. Not proven yet.",
    ],
    [
        "Draw your hours beside theirs",
        "0",
        "Draws a day with twelve",
        "working",
        "",
    ],
    [
        "Try it on the other computer",
        "2",
        "Builds it there",
        "failed",
        "The disk was full.",
    ],
];

impl<H: Capture> Check<'_, H> {
    fn tell(&self, name: &str, words: &str) -> Result<()> {
        // It is read as soon as it is there, so it has to be there whole.
        let whole = self.out.join(format!("{name}-part"));
        std::fs::write(&whole, words)?;
        Ok(std::fs::rename(whole, self.out.join(name))?)
    }

    fn standings(s: &Shell, state: WorkState) -> usize {
        let given = s.work.given.iter();
        given.filter(|item| item.state == state).count()
    }

    pub(super) async fn evening(&mut self) -> Result<()> {
        let today = self.update(|s, _, _| s.workspace())?;
        self.fresh().await?;
        self.update(|s, w, cx| s.submit(Intent::RenameWorkspace(PLACE.into()), w, cx))?;
        let own = self.update(|s, _, cx| {
            let day = s.today();
            let task = |title: &str, days: i32, time: Option<&str>| Task {
                plan: Box::default(),
                id: ResourceId::generate(),
                title: title.into(),
                notes: String::new(),
                due: Some(day.add_days(days).unwrap_or(day)),
                due_time: time.map(Into::into),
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
            };
            let own = vec![
                task("Dinner with Ada", 0, None),
                task("Look at the three drawings", 0, Some("23:30")),
                task("Reply to the landlord", 0, None),
                task("Record the search for the film", 1, None),
            ];
            let dinner = own[0].id;
            s.commit_plan(Edit::Add(own, None), cx);
            s.commit_plan(Edit::Change(vec![dinner], TaskChange::Complete), cx);
            s.commit_plan(Edit::Limit(GIVEN.len() as u8), cx);
            dinner
        })?;
        ensure!(
            self.wait("own tasks", |s| {
                let tasks = &s.store.state.attention.tasks;
                tasks.values().any(|(t, _)| t.id == own && t.state.closed())
            })
            .await?
        );
        self.enter(&format!("{}a7-iii", self.url)).await?;
        self.update(|s, w, cx| s.escape(w, cx))?;

        let host = self
            .update(|s, _, _| s.connected.outside.clone())?
            .context("no place for other agents")?;
        ensure!(host.enable(true).await.is_ok());
        for _ in 0..100 {
            if host.listening() {
                break;
            }
            self.pause(50).await;
        }
        let known = ["claude", "codex"].map(|kind| {
            let known = Coder::named(&format!("{{\"kind\":\"{kind}\"}}"));
            known.map_or_else(|| kind.to_owned(), |coder| coder.name)
        });
        let names = [&known[0], &known[1], "Juniper"].map(str::to_owned);
        self.tell("evening-names", &format!("{}\n{PLACE}", names.join("\n")))?;
        self.tell("evening-ready", zephium_host::launch::identifier())?;
        self.let_in_until("evening-in").await?;
        let ids = self.update(|s, _, _| {
            let id = |name: &String| s.programs().find(|p| p.1.as_ref() == name).map(|p| p.0);
            names.iter().filter_map(id).collect::<Vec<_>>()
        })?;
        ensure!(record("programs let in", ids.len() == names.len()));

        let mut steps: Vec<_> = GIVEN
            .iter()
            .map(|[title, who, ..]| PlanStep {
                due: None,
                title: (*title).into(),
                assignment: Assignment {
                    doer: Doer::Offered(ids[who.parse::<usize>().unwrap_or(0)]),
                    review: true,
                    start_ms: None,
                    without: vec![],
                },
                after: vec![],
            })
            .collect();
        steps.push(PlanStep {
            due: None,
            title: "Write what is new".into(),
            assignment: Assignment {
                doer: Doer::Person,
                review: false,
                start_ms: None,
                without: vec![],
            },
            after: vec![2],
        });
        let all = steps.len();
        self.update(|s, _, cx| s.commit_plan(Edit::Accept(steps), cx))?;
        ensure!(
            self.wait("work given away", |s| s.work.given.len() == all)
                .await?
        );
        let lines = GIVEN.map(|[title, _, doing, end, last]| [title, doing, end, last].join("\t"));
        self.tell("evening-lines", &lines.join("\n"))?;
        self.tell("evening-given", "")?;
        self.let_in_until("evening-done").await?;
        ensure!(
            self.wait("work reported", |s| {
                use WorkState::*;
                [(Working, 2), (NeedsYou, 1), (Review, 2), (Failed, 1)]
                    .into_iter()
                    .all(|(state, n)| Self::standings(s, state) == n)
            })
            .await?
        );

        // The same pieces stand in every place, once each.
        let once = |s: &Shell| {
            let mut titles: Vec<_> = s.jobs().into_iter().map(|job| job.title).collect();
            let all = titles.len();
            titles.sort();
            titles.dedup();
            all == GIVEN.len() && titles.len() == all
        };
        record("work is one day", self.wait("the day has it", once).await?);
        // What is ready or broken is told, and only a question waits.
        let waits = self.update(|s, _, _| {
            let waits = s.waits().into_iter().map(|need| need.asked);
            waits.collect::<Vec<_>>()
        })?;
        let asked = self.update(|s, _, _| {
            let run = (*waits.first()?)?;
            s.asked_by_program(run).cloned()
        })?;
        let words = asked.as_ref().map(|q| q.words.as_str());
        let question = waits.len() == 1 && words == Some(GIVEN[0][4]);
        record("only the question waits", question);
        self.update(|s, _, cx| {
            s.show_all(cx);
            s.work.unfolds += 1;
            cx.notify();
        })?;
        self.pause(600).await;
        self.picture("evening-1-workspace", None).await?;
        self.key("escape")?;
        self.update(|s, w, cx| {
            let day = s.today();
            s.open_calendar_on(day, false, w, cx);
            s.show_panel(Some(Panel::Time), cx);
        })?;
        self.pause(600).await;
        self.picture("evening-2-time", None).await?;
        self.update(|s, _, cx| s.show_panel(Some(Panel::Tasks), cx))?;
        self.pause(400).await;
        self.picture("evening-3-tasks", None).await?;
        self.update(|s, _, cx| s.show_bell(cx))?;
        self.pause(400).await;
        self.picture("evening-4-bell", None).await?;
        // The same question stands in the opened task, and is answered there.
        if let Some(asked) = asked {
            let id = self.update(|s, _, _| {
                let mut given = s.work.given.iter();
                given.find(|i| i.run == Some(asked.run)).map(|i| i.task)
            })?;
            let id = id.context("the task it asks about is gone")?;
            self.update(|s, w, cx| {
                s.show_panel(Some(Panel::Tasks), cx);
                s.unfold(id, false, w, cx)
            })?;
            self.wait("task opened", |s| s.places.task_open()).await?;
            self.pause(700).await;
            let away = self.update(|s, _, _| !s.bell_out())?;
            record("the bell left with the place", away);
            self.picture("evening-7-asked", None).await?;
            self.update(|s, _, cx| {
                let choice = crate::shell::sessions::Pick::Choice(1);
                s.answer_program(asked.run, asked.id, choice, cx)
            })?;
            let there = |s: &Shell| s.asked_by_program(id).is_none_or(|q| q.answered);
            record(
                "answered from the task",
                self.wait("the answer is kept", there).await?,
            );
            self.pause(500).await;
            self.picture("evening-8-answered", None).await?;
            let start = Instant::now();
            while !self.out.join("evening-collected").exists() {
                ensure!(start.elapsed() < Duration::from_secs(60), "not collected");
                self.pause(100).await;
            }
            self.key("escape")?;
        }
        self.update(|s, w, cx| {
            s.show_panel(None, cx);
            if let Some(today) = today {
                s.switch_workspace(today, w, cx);
            }
        })?;
        ensure!(self.wait("Today again", |s| s.is_today()).await?);
        self.pause(900).await;
        self.picture("evening-5-today", None).await?;

        // It is looked at and done, and what waited for it is the person's turn.
        let named = |s: &Shell, title: &str| {
            let given = s.work.given.iter();
            given.clone().find(|i| i.title == title).map(|i| i.task)
        };
        let (rules, tried) = self
            .update(|s, _, _| Some((named(s, GIVEN[2][0])?, named(s, GIVEN[5][0])?)))?
            .context("given work is gone")?;
        self.update(|s, _, cx| s.tick_task(rules, false, cx))?;
        ensure!(
            self.wait("looked at and done", |s| {
                s.store
                    .state
                    .attention
                    .tasks
                    .get(&rules)
                    .is_none_or(|(t, _)| t.state.closed())
                    && Self::standings(s, WorkState::Review) == 1
            })
            .await?
        );
        self.update(|s, _, cx| s.give_to(tried, Doer::Person, cx))?;
        ensure!(
            self.wait("taken back", |s| s
                .work
                .item(tried)
                .is_none_or(|item| item.assignment.doer == Doer::Person))
                .await?
        );
        self.pause(600).await;
        self.picture("evening-6-after", None).await
    }

    /// Lets in whoever asks, until the other side has said that it is there.
    async fn let_in_until(&mut self, name: &str) -> Result<()> {
        let start = Instant::now();
        while !self.out.join(name).exists() {
            ensure!(
                start.elapsed() < Duration::from_secs(120),
                "{name} took too long"
            );
            self.host()?.borrow_mut().hold_active();
            self.update(|s, _, cx| {
                let front = s.outside.front();
                let id = front.filter(|_| s.connected.permission_reply.is_none());
                if let Some(id) = id.map(|(id, _)| *id) {
                    s.choose_access(id, true, true, cx);
                }
            })?;
            self.pause(100).await;
        }
        Ok(())
    }
}
