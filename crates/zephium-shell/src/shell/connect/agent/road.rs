//! The way there of the answer on the canvas: how far each step is, who it
//! can be given to, and what the person does with it.
use std::path::PathBuf;

use zephium_host::cards::outside::Coder;
use zephium_host::cards::runs::Travel;
use zephium_ui::parts::Stand;

use super::super::places::words::say_day;
use super::super::work::At;
use super::*;
use answer::road::{By, LegView, Made, OnRoad, RoadView};
use p::{Doer, WorkRead, WorkState, WorkView};

#[derive(Default)]
pub(in crate::shell) struct Road {
    /// How far the tasks of this workspace are.
    items: Vec<p::WorkItem>,
    read: Option<(p::Scope, p::Revision)>,
    reading: Option<Task<()>>,
}

fn stand(at: At) -> Stand {
    match at {
        At::Planned | At::Failed => Stand::Todo,
        At::Working => Stand::Doing,
        At::Asks => Stand::Waiting,
        At::Ready => Stand::Asks,
        At::Done => Stand::Done,
        At::Stopped => Stand::Waiting,
    }
}

impl Shell {
    /// Who does a step, by their mark and their name.
    fn by(&self, doer: &Doer, id: p::ResourceId) -> (By, gpui::SharedString) {
        if *doer == Doer::Person {
            let (name, face) = self.whose();
            return (By::You(name, face), "You".into());
        }
        let doer = self.doer(doer, id);
        let name = doer.name();
        (By::Other(self.doer_face(&doer)), name)
    }

    /// The first agent on this computer, where nobody was chosen yet.
    fn some_coder(&self) -> Option<&Coder> {
        self.work.coders.iter().flatten().next()
    }

    pub(super) fn road_view(
        &self,
        doc: &runs::Document,
        open: bool,
        id: p::ResourceId,
    ) -> Option<Arc<RoadView>> {
        let road = doc.road.as_ref()?;
        let agent = &self.connected.agent;
        let items = &agent.road.items;
        let item = |i: usize| {
            let task = road.tasks.get(i)?;
            items.iter().find(|item| item.task == *task)
        };
        // Taking it back takes the tasks away, and it can be started again.
        let read = agent
            .road
            .read
            .is_some_and(|(s, _)| s == self.store.scope().0);
        let begun =
            !road.tasks.is_empty() && (!read || (0..road.legs.len()).any(|i| item(i).is_some()));
        let today = self.today();
        let coder = self.some_coder();
        let legs = road.legs.iter().enumerate().map(|(i, leg)| {
            let doer = &leg.step.assignment.doer;
            let title = leg.step.title.clone().into();
            let makes: gpui::SharedString = leg.makes.clone().into();
            let day = leg.step.due.map(|due| say_day(due, today).into());
            let day: gpui::SharedString = day.unwrap_or_default();
            let Some(item) = item(i).filter(|_| begun) else {
                let asks = leg.code && *doer == Doer::Person;
                let (by, who) = match (asks, coder) {
                    (true, Some(coder)) => self.by(&somewhere(coder), id),
                    _ => self.by(doer, id),
                };
                let line = match doer {
                    Doer::Coding { folder, .. } => folder
                        .file_name()
                        .map(|name| format!("In {}", name.to_string_lossy()).into())
                        .unwrap_or_default(),
                    _ if asks && coder.is_some() => "In a folder you choose".into(),
                    _ => day,
                };
                return LegView {
                    title,
                    line,
                    loud: false,
                    stand: if begun { Stand::Dropped } else { Stand::Todo },
                    at: At::Planned,
                    by,
                    who,
                    ends: false,
                    opens: false,
                    makes,
                    made: None,
                };
            };
            let at = At::of(item.state);
            let stand = match item.state {
                WorkState::Cancelled => Stand::Dropped,
                _ => stand(at),
            };
            let (by, who) = self.by(&item.assignment.doer, item.task);
            let mine = item.assignment.doer == Doer::Person;
            let row = item
                .run
                .and_then(|run| self.store.state.runs.entries.get(&run));
            let over = matches!(item.state, WorkState::Done | WorkState::Review);
            let made = row.filter(|_| over).and_then(|row| {
                let doc = row.document.as_deref()?;
                let layout = doc.layout();
                let words = layout.words.iter().map(|w| runs::spoken(w));
                let said = words.collect::<Vec<_>>().join(" ");
                let picture = doc
                    .sources
                    .iter()
                    .find_map(|s| self.board.borrow().media.picture(s.card));
                let head = layout.head.clone().unwrap_or_else(|| said.clone());
                (!head.is_empty()).then(|| Made {
                    words: if said == head { "".into() } else { said.into() },
                    head: head.into(),
                    picture,
                })
            });
            LegView {
                title,
                line: match (item.state, mine) {
                    (WorkState::Planned, _) | (_, true) => day,
                    _ => item.line.clone().into(),
                },
                loud: matches!(item.state, WorkState::NeedsYou | WorkState::Review),
                stand,
                at,
                by,
                who,
                ends: mine && !stand.closed() || item.state == WorkState::Review,
                opens: item.run.is_some(),
                makes,
                made,
            }
        });
        Some(Arc::new(RoadView {
            legs: legs.collect(),
            begun,
            open,
        }))
    }

    /// Reads how far its steps are, when something moved.
    pub(in crate::shell) fn follow_road(&mut self, cx: &mut Context<Self>) {
        let agent = &mut self.connected.agent;
        let Some(road) = agent.document.as_ref().and_then(|d| d.road.as_ref()) else {
            return;
        };
        let coding = road.legs.iter().any(|leg| leg.code);
        let begun = !road.tasks.is_empty();
        if coding {
            self.find_coders(cx);
        }
        let now = (self.store.scope().0, self.store.state.attention.revision);
        let road = &mut self.connected.agent.road;
        if !begun || road.read == Some(now) {
            return;
        }
        road.read = Some(now);
        let read = self.store.link.work(WorkRead::Plan);
        let reading = cx.spawn(async move |this, cx| {
            let Ok(WorkView::Plan(page, _)) = read.await else {
                return;
            };
            let _ = this.update(cx, |s, cx| {
                if s.store.link.sealed() || s.store.scope().0 != now.0 {
                    return;
                }
                let runs: Vec<_> = page.rows.iter().filter_map(|item| item.run).collect();
                s.connected.agent.road.items = page.rows;
                // What they made is shown in its place, also after a restart.
                for run in runs {
                    let known = s.store.state.runs.entries.contains_key(&run);
                    if !known && s.connected.agent.requested.insert(run) {
                        let key = runs::Key {
                            profile: now.0.profile,
                            space: now.0.space,
                            workspace: match now.0.workspace {
                                Some(id) => id,
                                None => return,
                            },
                            run,
                        };
                        let ask = m::Ask::Run(RunAsk::Inspect(key));
                        s.track(s.store.link.ask(ask), true, None);
                    }
                }
                s.draw_answer(cx);
            });
        });
        self.connected.agent.road.reading = Some(reading);
    }

    /// Gives it on, or starts it, once that is stored.
    pub(in crate::shell) fn on_the_way(&mut self, give: Option<(Vec<usize>, Doer)>, begin: bool) {
        let change = Travel { give, begin };
        let Some(key) = self.connected.agent.key else {
            return;
        };
        self.then(m::Ask::Run(RunAsk::Road(key, change)), |s, done, _, cx| {
            if done.is_none() {
                s.notice("That could not be changed", cx);
            }
            s.connected.agent.road.read = None;
            s.follow_road(cx);
        });
    }

    fn task_of(&self, i: usize) -> Option<&p::WorkItem> {
        let doc = self.connected.agent.document.as_ref()?;
        let task = doc.road.as_ref()?.tasks.get(i)?;
        let items = &self.connected.agent.road.items;
        items.iter().find(|item| item.task == *task)
    }

    pub(super) fn on_road(&mut self, does: OnRoad, w: &mut Window, cx: &mut Context<Self>) {
        match does {
            OnRoad::Give(i, at) => {
                self.find_coders(cx);
                self.open_menu(crate::shell::menu::Subject::Step(i), at, w, cx)
            }
            OnRoad::Start => self.start_road(cx),
            OnRoad::End(i) => {
                if let Some(task) = self.task_of(i).map(|item| item.task) {
                    self.enqueue(m::Ask::Edit(p::Intent::Complete(task)));
                }
            }
            OnRoad::Open(i) => {
                if let Some(run) = self.task_of(i).and_then(|item| item.run) {
                    self.select_agent(run, w, cx)
                }
            }
        }
    }

    fn start_road(&mut self, cx: &mut Context<Self>) {
        let doc = self.connected.agent.document.as_ref();
        let Some(road) = doc.and_then(|d| d.road.as_ref()) else {
            return;
        };
        let open: Vec<usize> = (0..road.legs.len())
            .filter(|i| {
                let leg = &road.legs[*i];
                leg.code && leg.step.assignment.doer == Doer::Person
            })
            .collect();
        if open.is_empty() {
            return self.on_the_way(None, true);
        }
        // Without an agent on this computer that work stays theirs.
        let Some(coder) = self.some_coder().cloned() else {
            return self.on_the_way(Some((open, Doer::Person)), true);
        };
        self.choose_folder(coder, open, cx);
    }

    /// Where it may work is for the person to say, each time.
    fn choose_folder(&mut self, coder: Coder, steps: Vec<usize>, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(format!("Let {} work here", coder.name).into()),
        });
        let key = self.connected.agent.key;
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(mut paths))) = paths.await else {
                return;
            };
            let Some(folder) = paths.pop() else { return };
            let _ = this.update(cx, |s, _| {
                if s.store.link.sealed() || s.connected.agent.key != key {
                    return;
                }
                let agent = coder.agent;
                s.on_the_way(Some((steps, Doer::Coding { agent, folder })), true);
            });
        })
        .detach();
    }

    /// Who does a step of the way now. Nobody, where one is still chosen.
    pub(in crate::shell) fn on_the_way_now(
        &self,
        i: usize,
    ) -> Option<(p::ResourceId, Option<Doer>)> {
        let agent = &self.connected.agent;
        if let Some(item) = self.task_of(i) {
            return Some((item.task, Some(item.assignment.doer.clone())));
        }
        let road = agent.document.as_ref().and_then(|d| d.road.as_ref());
        let leg = road.and_then(|road| road.legs.get(i));
        let doer = leg.map(|leg| match self.some_coder() {
            Some(coder) if leg.code && leg.step.assignment.doer == Doer::Person => somewhere(coder),
            _ => leg.step.assignment.doer.clone(),
        });
        Some((agent.key?.run, doer))
    }

    pub(in crate::shell) fn steps_of_the_way(&self) -> Vec<p::PlanStep> {
        let doc = self.connected.agent.document.as_ref();
        let road = doc.and_then(|d| d.road.as_ref());
        road.map(|road| road.steps()).unwrap_or_default()
    }
}

/// One that works in a folder which is still to be chosen.
fn somewhere(coder: &Coder) -> Doer {
    Doer::Coding {
        agent: coder.agent.clone(),
        folder: PathBuf::new(),
    }
}
