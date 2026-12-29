//! Who does a task. It is the person's until they give it away, and nothing
//! speaks of anybody else before that.

use super::*;
use crate::shell::places::act;
use crate::shell::work::{self, At};
use gpui::{prelude::*, PathPromptOptions, SharedString, Window};
use std::path::{Path, PathBuf};
use zephium_core::preferences::Preference;
use zephium_host::cards::outside::Coder;
use zephium_ui::{
    parts::{Button, ButtonKind, ButtonSize, Chip, Menu, MenuItem, Typed as _},
    sign::Sign,
    tokens::{size, space, text, ActiveLook as _},
};

/// Recorded workflows it offers; the rest is found where they are kept.
const WORKFLOWS: usize = 6;

/// What is given away.
#[derive(Clone, Copy, PartialEq)]
pub(in crate::shell) enum Whose {
    Task(ResourceId),
    /// A step of a plan that has not begun.
    Step(ResourceId, usize),
    /// A step of the way the answer on the canvas comes with.
    Way(usize),
}

pub(in crate::shell::places) fn folder_name(folder: &Path) -> SharedString {
    let name = folder.file_name().unwrap_or(folder.as_os_str());
    name.to_string_lossy().into_owned().into()
}

/// How far it is, in words.
fn says(item: &p::WorkItem) -> &'static str {
    match At::of(item.state) {
        At::Planned if !item.after.is_empty() => "Waits for what comes before it",
        At::Planned if item.assignment.start_ms.is_some() => "Starts by itself",
        At::Planned if matches!(item.assignment.doer, p::Doer::Offered(_)) => "Not taken yet",
        At::Planned => "Starts as soon as there is room",
        At::Working => "Works on it",
        At::Asks => "Asks you",
        At::Ready => "Ready to look at",
        At::Done => "Done",
        At::Stopped => "Stopped",
        At::Failed => "Couldn’t finish it",
    }
}

impl Shell {
    /// The mark of who has a task, and how far it is with them, for its row.
    pub(super) fn who_has(
        &self,
        id: ResourceId,
        cx: &Context<Self>,
    ) -> Option<(At, SharedString, gpui::AnyElement)> {
        let item = self.work.item(id)?;
        let doer = &item.assignment.doer;
        if *doer == p::Doer::Person || item.state == p::WorkState::Done {
            return None;
        }
        let at = At::of(item.state);
        let line = item.line.trim();
        let words = match at {
            At::Working | At::Asks if !line.is_empty() && line != item.title => {
                SharedString::from(line.to_owned())
            }
            _ => says(item).into(),
        };
        let face = self.doer_face(&self.doer(doer, item.run.unwrap_or(id)));
        let mark = work::mark(&face, at, size::icon_m(), &cx.look());
        Some((at, words, mark))
    }

    /// Whether anybody else ever did something here. Before that a task says
    /// nothing of giving it away; its menus do.
    pub(super) fn others_help(&self) -> bool {
        !self.work.given.is_empty() || self.agent_worked() || self.programs().next().is_some()
    }

    /// An agent has done something, or is at it. A task of the person's own
    /// is none of its business.
    pub(super) fn agent_worked(&self) -> bool {
        let tasks = &self.places.tasks.tasks;
        tasks.iter().any(|t| t.agent || t.run)
    }

    /// Looks once for the coding agents on this machine.
    pub(in crate::shell) fn find_coders(&mut self, cx: &mut Context<Self>) {
        if self.work.coders.is_some() || self.store.link.private {
            return;
        }
        self.work.coders = Some(Vec::new());
        cx.spawn(async move |weak, cx| {
            let found = cx.background_spawn(async { Coder::installed() }).await;
            let _ = weak.update(cx, |s, cx| {
                s.work.coders = Some(found);
                cx.notify();
            });
        })
        .detach();
    }

    /// The folder agents worked in last, here if they did.
    fn coding_folder(&self, workspace: Option<p::WorkspaceId>) -> Option<PathBuf> {
        let folder = |item: &p::WorkItem| match &item.assignment.doer {
            p::Doer::Coding { folder, .. } => Some(folder.clone()),
            _ => None,
        };
        let given = self.work.given.iter();
        let mut given = given.filter(|item| {
            let row = self.places_task(item.task);
            workspace.is_some() && row.and_then(|t| t.workspace.map(|(id, _)| id)) == workspace
        });
        given.find_map(folder)
    }

    fn workspace_of(&self, id: ResourceId) -> Option<p::WorkspaceId> {
        let plan = &self.places.planner;
        let open = plan.editor.as_ref().filter(|e| e.task.id == id);
        open.and_then(|e| e.task.context.workspace)
            .or_else(|| {
                let row = plan.rows().iter().find(|r| r.id == id)?;
                row.workspace
            })
            .or_else(|| self.workspace())
    }

    /// From now on it is theirs. A time that is still to come is kept.
    pub(in crate::shell) fn give_to(
        &mut self,
        id: ResourceId,
        doer: p::Doer,
        cx: &mut Context<Self>,
    ) {
        self.give_parts(id, doer, vec![], cx)
    }

    /// The same, without some of its parts.
    pub(in crate::shell) fn give_parts(
        &mut self,
        id: ResourceId,
        doer: p::Doer,
        without: Vec<p::Along>,
        cx: &mut Context<Self>,
    ) {
        let start_ms = self
            .about(id)
            .and_then(|t| {
                let (h, m) = t.time.as_deref()?.split_once(':')?;
                let minutes = h.parse::<i64>().ok()? * 60 + m.parse::<i64>().ok()?;
                Some(work::midnight(t.due?)? + minutes * 60_000)
            })
            .filter(|at| doer != p::Doer::Person && *at > self.clock_ms());
        let given = p::Assignment {
            review: doer != p::Doer::Person,
            doer,
            start_ms,
            without,
        };
        self.keep_opened(cx);
        self.commit_plan(Edit::Assign(id, given), cx);
    }

    fn hand(&mut self, what: Whose, doer: p::Doer, w: &mut Window, cx: &mut Context<Self>) {
        match what {
            Whose::Task(id) if matches!(doer, p::Doer::Coding { .. }) => {
                self.offer_task(id, doer, w, cx)
            }
            Whose::Task(id) => self.give_to(id, doer, cx),
            Whose::Step(plan, at) => self.change_plan(plan, cx, |steps| {
                if let Some(step) = steps.get_mut(at) {
                    step.assignment.review = doer != p::Doer::Person;
                    step.assignment.doer = doer;
                }
            }),
            Whose::Way(at) => self.on_the_way(Some((vec![at], doer)), false),
        }
    }

    fn give_in_folder(
        &mut self,
        what: Whose,
        coder: Coder,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(format!("Let {} work here", coder.name).into()),
        });
        let scope = self.store.scope().0;
        cx.spawn_in(window, async move |weak, cx| {
            let Ok(Ok(Some(mut paths))) = paths.await else {
                return;
            };
            let Some(folder) = paths.pop() else { return };
            let _ = weak.update_in(cx, |s, w, cx| {
                if !s.store.link.sealed() && s.store.scope().0 == scope {
                    let agent = coder.agent;
                    s.hand(what, p::Doer::Coding { agent, folder }, w, cx);
                }
            });
        })
        .detach();
    }

    pub(in crate::shell) fn who_menu(&self, what: Whose, cx: &Context<Self>) -> Menu {
        let look = cx.look();
        let (id, now) = match what {
            Whose::Task(id) => (
                id,
                self.work.item(id).map(|item| item.assignment.doer.clone()),
            ),
            Whose::Step(plan, at) => {
                let step = self.plan_steps(plan).and_then(|steps| steps.get(at));
                (plan, step.map(|step| step.assignment.doer.clone()))
            }
            Whose::Way(at) => match self.on_the_way_now(at) {
                Some(step) => step,
                None => return Menu::new("who-menu", size::menu_wide()),
            },
        };
        let give = |key: SharedString, name: SharedString, doer: p::Doer| {
            let on = now.as_ref().unwrap_or(&p::Doer::Person) == &doer;
            let face = self.doer_face(&self.doer(&doer, id));
            let mine = doer == p::Doer::Person;
            let item = self.item(key, name, cx, move |s, w, cx| {
                s.hand(what, doer.clone(), w, cx)
            });
            let item = if mine {
                item.sign(Sign::Person)
            } else {
                item.lead(work::mark(&face, At::Planned, size::icon_m(), &look))
            };
            if on {
                item.ticked()
            } else {
                item
            }
        };
        let mut others: Vec<MenuItem> = Vec::new();
        if self.is_on(Preference::Agents, true) && self.is_on(Preference::Work, true) {
            others.push(give("zephium".into(), "Zephium".into(), p::Doer::Zephium));
        }
        let folder = self.coding_folder(self.workspace_of(id)).or_else(|| {
            // Another step of the same plan has one.
            let steps = match what {
                Whose::Task(_) => return None,
                Whose::Step(plan, _) => self.plan_steps(plan)?.clone(),
                Whose::Way(_) => self.steps_of_the_way(),
            };
            steps.iter().find_map(|step| match &step.assignment.doer {
                p::Doer::Coding { folder, .. } => Some(folder.clone()),
                _ => None,
            })
        });
        for coder in self.work.coders.iter().flatten() {
            let known = folder.clone().map(|folder| p::Doer::Coding {
                agent: coder.agent.clone(),
                folder,
            });
            let key = SharedString::from(format!("coder-{}", coder.name));
            let ask = coder.clone();
            let choose = move |s: &mut Self, w: &mut Window, cx: &mut Context<Self>| {
                s.give_in_folder(what, ask.clone(), w, cx)
            };
            others.push(match (known, folder.as_deref()) {
                (Some(doer), Some(at)) => {
                    let end = folder_name(at);
                    let inside = vec![
                        give("here".into(), end.clone(), doer.clone()),
                        self.item("elsewhere", "Another folder…", cx, choose)
                            .sign(Sign::Folder),
                    ];
                    give(key, coder.name.clone().into(), doer)
                        .end(end)
                        .opens(Menu::new("folder-menu", size::menu_choices()).group(inside))
                }
                _ => {
                    let doer = p::Doer::Coding {
                        agent: coder.agent.clone(),
                        folder: PathBuf::new(),
                    };
                    let face = self.doer_face(&self.doer(&doer, id));
                    let name = format!("{}…", coder.name);
                    self.item(key, name, cx, choose).lead(work::mark(
                        &face,
                        At::Planned,
                        size::icon_m(),
                        &look,
                    ))
                }
            });
        }
        // A connected program takes it the next time it looks here.
        for (program, name) in self.programs() {
            let key = format!("program-{program}");
            others.push(give(key.into(), name, p::Doer::Offered(program)));
        }
        let workflows = self.store.state.attention.workflows.iter();
        let workflows: Vec<_> = workflows
            .take(WORKFLOWS)
            .map(|(flow, known)| {
                let name = SharedString::from(known.name.clone());
                give(
                    format!("flow-{flow}").into(),
                    name,
                    p::Doer::Workflow(*flow),
                )
            })
            .collect();
        let me = give("me".into(), "You".into(), p::Doer::Person);
        let mut menu = Menu::new("who-menu", size::menu_wide() + space::s32() * 2.).group(vec![me]);
        if !others.is_empty() {
            menu = menu.group(others);
        }
        if !workflows.is_empty() {
            menu = menu.titled("Workflows", workflows);
        }
        menu
    }

    /// Who has it, on a task that was given away.
    pub(super) fn who_chip(&self, id: ResourceId, cx: &Context<Self>) -> Option<Chip> {
        let item = self.work.item(id)?;
        let doer = &item.assignment.doer;
        if *doer == p::Doer::Person {
            return None;
        }
        let known = self.doer(doer, item.run.unwrap_or(id));
        let mut words = known.name();
        if let p::Doer::Coding { folder, .. } = doer {
            words = format!("{words} in {}", folder_name(folder)).into();
        }
        if let Some(at) = item.assignment.start_ms.filter(|at| *at > self.clock_ms()) {
            words = format!("{words}, at {}", work::hour(at)).into();
        }
        let mark = work::mark(
            &self.doer_face(&known),
            At::Planned,
            size::icon_s(),
            &cx.look(),
        );
        Some(Chip::new("task-who", words).flat().picture(mark))
    }

    /// How far it is with whoever has it, and what the person can do now.
    pub(super) fn who_line(&self, id: ResourceId, cx: &Context<Self>) -> Option<gpui::AnyElement> {
        let look = cx.look();
        let item = self.work.item(id)?;
        let doer = &item.assignment.doer;
        if *doer == p::Doer::Person {
            return None;
        }
        let at = At::of(item.state);
        let face = self.doer_face(&self.doer(doer, item.run.unwrap_or(id)));
        let asked = self.asked_by_program(id);
        let asks = self.program_asks(id, cx);
        let says = match asked.map(|q| (self.program_name(q.client), q.answered)) {
            Some((who, true)) => format!("{who} gets your answer when it looks here next"),
            Some((who, false)) => format!("{who} asks you"),
            None => says(item).to_owned(),
        };
        let line = item.line.trim();
        let line =
            (asked.is_none() && !line.is_empty() && line != item.title).then(|| line.to_owned());
        let run = item.run;
        let press = |key: &'static str, name: &'static str, main: bool| {
            let kind = if main {
                ButtonKind::Usual
            } else {
                ButtonKind::Bare
            };
            Button::new(key, name).kind(kind).size(ButtonSize::Small)
        };
        let show = |name: &'static str, main: bool| {
            run.map(|run| {
                press("who-show", name, main).on_press(act(cx, move |s, w, cx| {
                    s.fold_task(cx);
                    s.open_work(run, w, cx)
                }))
            })
        };
        let again = item.assignment.clone();
        let again = act(cx, move |s, _, cx| {
            let again = p::Assignment {
                start_ms: None,
                ..again.clone()
            };
            s.commit_plan(Edit::Assign(id, again), cx)
        });
        let back = press("who-back", "Take it back", false)
            .on_press(act(cx, move |s, _, cx| s.give_to(id, p::Doer::Person, cx)));
        let mut buttons = Vec::new();
        match at {
            _ if asked.is_some() => buttons.push(Some(back)),
            At::Asks => buttons.extend([show("Answer", true), Some(back)]),
            At::Ready => {
                // What it changed is not in the folder before they say so.
                let apart = run.and_then(|run| self.waits_apart(run, cx));
                let bring = apart.map(|card| {
                    press("who-bring", "Bring it in", true)
                        .on_press(act(cx, move |s, _, cx| s.bring_in(card, cx)))
                });
                let done = press("who-done", "It’s done", bring.is_none())
                    .on_press(act(cx, move |s, _, cx| s.tick_task(id, false, cx)));
                buttons.extend([bring, Some(done), show("Look at it", false)]);
            }
            At::Failed | At::Stopped => buttons.extend([
                Some(press("who-again", "Try again", true).on_press(again)),
                show("What happened", false),
                Some(back),
            ]),
            At::Done => buttons.push(show("Look at it", false)),
            At::Planned | At::Working => buttons.extend([show("Show the work", false), Some(back)]),
        }
        // A button without a ground begins where its word does.
        let raised = asked.is_none()
            && (matches!(at, At::Ready | At::Failed | At::Stopped)
                || at == At::Asks && run.is_some());
        let words = gpui::div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .child(
                gpui::div()
                    .step(text::body())
                    .text_color(if at == At::Asks {
                        look.status.wait.text
                    } else {
                        look.ink.primary
                    })
                    .child(says),
            )
            .children(line.map(|line| {
                gpui::div()
                    .step(text::small())
                    .text_color(look.ink.secondary)
                    .line_clamp(3)
                    .child(line)
            }))
            .children(asks.map(|asks| {
                let answers = gpui::div()
                    .flex()
                    .flex_wrap()
                    .gap(space::s6())
                    .py(space::s6())
                    .children(asks.answers);
                gpui::div()
                    .child(
                        gpui::div()
                            .step(text::body())
                            .text_color(look.ink.primary)
                            .child(asks.words),
                    )
                    .child(answers)
                    .children(asks.own.map(|own| gpui::div().pb(space::s6()).child(own)))
            }));
        Some(
            gpui::div()
                .flex()
                .flex_col()
                .gap(space::s4())
                .py(space::s4())
                .child(
                    gpui::div()
                        .flex()
                        .gap(space::s8())
                        .child(work::mark(&face, at, size::icon_m(), &look))
                        .child(words),
                )
                .child(
                    gpui::div()
                        .flex()
                        .flex_wrap()
                        .gap(space::s4())
                        .pl(if raised {
                            size::icon_m() + space::s8()
                        } else {
                            size::icon_m() - space::s2()
                        })
                        .children(buttons.into_iter().flatten()),
                )
                .into_any_element(),
        )
    }
}
