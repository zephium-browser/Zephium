//! The way there of the answer on the canvas: how far each step is, who it
//! can be given to, and what the person does with it.
use std::path::PathBuf;

use zephium_host::cards::outside::Coder;
use zephium_host::cards::runs::Travel;
use zephium_ui::maker::{Maker, MakerMark};
use zephium_ui::parts::{Avatar, Menu, MenuItem, RunState, Stand, Turning};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::size;

use super::super::places::words::say_day;
use super::*;
use answer::road::{By, LegView, Made, OnRoad, RoadView};
use p::{Doer, WorkRead, WorkState, WorkView};

#[derive(Default)]
pub(in crate::shell) struct Road {
    /// How far the tasks of this workspace are.
    items: Vec<p::WorkItem>,
    read: Option<(p::Scope, p::Revision)>,
    reading: Option<Task<()>>,
    /// The agents on this computer, looked for once.
    coders: Option<Vec<Coder>>,
    /// Where they let one work last.
    folder: Option<PathBuf>,
}

fn maker(name: &str) -> Option<Maker> {
    let name = name.to_lowercase();
    let known = [
        ("claude", Maker::Anthropic),
        ("codex", Maker::OpenAi),
        ("gemini", Maker::Google),
    ];
    let known = known.into_iter().find(|(word, _)| name.contains(word));
    known.map(|(_, maker)| maker)
}

fn at(state: WorkState) -> (Stand, RunState) {
    match state {
        WorkState::Planned => (Stand::Todo, RunState::Starting),
        WorkState::Working => (Stand::Doing, RunState::Working(Turning::Going)),
        WorkState::NeedsYou => (Stand::Waiting, RunState::Waiting),
        WorkState::Review => (Stand::Asks, RunState::Done),
        WorkState::Done => (Stand::Done, RunState::Done),
        WorkState::Failed => (Stand::Todo, RunState::Failed),
        WorkState::Paused => (Stand::Waiting, RunState::Stopped),
        WorkState::Cancelled => (Stand::Dropped, RunState::Stopped),
    }
}

impl Shell {
    fn coders(&mut self) -> &[Coder] {
        let road = &mut self.connected.agent.road;
        road.coders.get_or_insert_with(Coder::here)
    }

    /// Who does a step, by their mark and their name.
    fn by(&self, doer: &Doer) -> (By, gpui::SharedString) {
        match doer {
            Doer::Person => {
                let (name, face) = self.whose();
                (By::You(name, face), "You".into())
            }
            Doer::Zephium => (By::Zephium, "Zephium".into()),
            Doer::Coding { agent, .. } => {
                let name = Coder::of(agent).map_or("An agent".into(), |c| c.name());
                (By::Agent(maker(&name)), name.into())
            }
            Doer::Workflow(id) => {
                let flows = &self.store.state.attention.workflows;
                let name = flows.get(id).map_or("A workflow", |w| &w.name);
                (By::Workflow, name.to_owned().into())
            }
            Doer::Offered(_) | Doer::Session(_) => (By::Agent(None), "Another agent".into()),
        }
    }

    pub(super) fn road_view(&self, doc: &runs::Document, open: bool) -> Option<Arc<RoadView>> {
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
        let coder = agent.road.coders.as_deref().and_then(|c| c.first());
        let legs = road.legs.iter().enumerate().map(|(i, leg)| {
            let doer = &leg.step.assignment.doer;
            let title = leg.step.title.clone().into();
            let makes: gpui::SharedString = leg.makes.clone().into();
            let day = leg.step.due.map(|due| say_day(due, today).into());
            let day: gpui::SharedString = day.unwrap_or_default();
            let Some(item) = item(i).filter(|_| begun) else {
                let asks = leg.code && *doer == Doer::Person;
                let (by, who) = match (asks, coder) {
                    (true, Some(coder)) => {
                        let name = coder.name();
                        (By::Agent(maker(&name)), name.into())
                    }
                    _ => self.by(doer),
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
                    at: RunState::Starting,
                    by,
                    who,
                    ends: false,
                    opens: false,
                    makes,
                    made: None,
                };
            };
            let (stand, at) = at(item.state);
            let (by, who) = self.by(&item.assignment.doer);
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
        if coding && agent.road.coders.is_none() {
            self.coders();
            self.draw_answer(cx);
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
                if s.store.scope().0 != now.0 {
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
                self.coders();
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
        let Some(coder) = self.coders().first().cloned() else {
            return self.on_the_way(Some((open, Doer::Person)), true);
        };
        self.choose_folder(coder, open, true, cx);
    }

    /// Where it may work is for the person to say, each time.
    fn choose_folder(
        &mut self,
        coder: Coder,
        steps: Vec<usize>,
        begins: bool,
        cx: &mut Context<Self>,
    ) {
        let paths = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(format!("Let {} work here", coder.name()).into()),
        });
        let key = self.connected.agent.key;
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(mut paths))) = paths.await else {
                return;
            };
            let Some(folder) = paths.pop() else { return };
            let _ = this.update(cx, |s, cx| {
                if s.connected.agent.key != key {
                    return;
                }
                s.give(&coder, folder, steps, begins, cx);
            });
        })
        .detach();
    }

    fn give(
        &mut self,
        coder: &Coder,
        folder: PathBuf,
        steps: Vec<usize>,
        begins: bool,
        cx: &mut Context<Self>,
    ) {
        let Ok(doer) = coder.takes(folder.clone()) else {
            return self.notice("It cannot work in that folder", cx);
        };
        self.connected.agent.road.folder = Some(folder);
        self.on_the_way(Some((steps, doer)), begins);
    }

    /// Everybody a step can be given to.
    pub(in crate::shell) fn doer_menu(&self, i: usize, cx: &Context<Self>) -> Option<Menu> {
        let doc = self.connected.agent.document.as_ref()?;
        let leg = doc.road.as_ref()?.legs.get(i)?;
        let now = match self.task_of(i) {
            Some(item) => &item.assignment.doer,
            None => &leg.step.assignment.doer,
        };
        let open = leg.code && *now == Doer::Person;
        let (name, face) = self.whose();
        let give = |id: &'static str, name: &'static str, doer: Doer| {
            let ticked = !open && *now == doer;
            let item = self.item(id, name, cx, move |s, _, _| {
                s.on_the_way(Some((vec![i], doer.clone())), false)
            });
            if ticked {
                item.ticked()
            } else {
                item
            }
        };
        let mut own: Vec<MenuItem> = vec![
            give("step-you", "You", Doer::Person).avatar(Avatar::new(name).face(face)),
            give("step-zephium", "Zephium", Doer::Zephium).lead(crate::shell::creature::small(
                crate::shell::creature::State::Rests,
                size::icon_l(),
            )),
        ];
        let flows = &self.store.state.attention.workflows;
        own.extend(flows.iter().take(6).enumerate().map(|(n, (id, flow))| {
            let id = *id;
            self.item(("step-flow", n), flow.name.clone(), cx, move |s, _, _| {
                s.on_the_way(Some((vec![i], Doer::Workflow(id))), false)
            })
            .sign(Sign::Play)
        }));
        let menu = Menu::new("who-does-it", size::menu_wide()).group(own);
        let road = &self.connected.agent.road;
        let coders = road.coders.iter().flatten();
        let agents: Vec<_> = coders
            .enumerate()
            .map(|(n, coder)| {
                let name = coder.name();
                let mark = maker(&name).map(|maker| MakerMark::new(maker).size(size::icon_m()));
                let folder = road.folder.clone();
                let within = folder.as_ref().and_then(|f| f.file_name());
                let within = within.map(|f| format!("in {}", f.to_string_lossy()));
                let does = matches!(now, Doer::Coding { agent, .. }
                    if Coder::of(agent).as_ref() == Some(coder));
                let coder = coder.clone();
                let item = self.item(("step-coder", n), name, cx, move |s, _, cx| match &folder {
                    Some(folder) => s.give(&coder, folder.clone(), vec![i], false, cx),
                    None => s.choose_folder(coder.clone(), vec![i], false, cx),
                });
                let item = match mark {
                    Some(mark) => item.lead(mark),
                    None => item.sign(Sign::Agent),
                };
                let item = match within {
                    Some(within) => item.end(within),
                    None => item,
                };
                if does {
                    item.ticked()
                } else {
                    item
                }
            })
            .collect();
        if agents.is_empty() {
            return Some(menu);
        }
        let mut agents = agents;
        if road.folder.is_some()
            && let Some(coder) = road.coders.iter().flatten().find(|c| {
                matches!(now, Doer::Coding { agent, .. } if Coder::of(agent).as_ref() == Some(*c))
            })
        {
            let coder = coder.clone();
            agents.push(
                self.item("step-folder", "Another folder…", cx, move |s, _, cx| {
                    s.choose_folder(coder.clone(), vec![i], false, cx)
                })
                .sign(Sign::Folder),
            );
        }
        Some(menu.titled("On this computer", agents))
    }
}
