use super::*;
use zephium_core::product::{Assignment, Doer, PlanStep, PlannerEdit, Scope};
use zephium_host::cards::outside::Outside;
use zephium_ui::parts::{inline::InputState, Ask, Button, TextField};
use zephium_ui::sign::Sign;

enum Prepared {
    Started(m::ResourceId),
    Planned(PlanStep),
}

pub(super) struct Proposal {
    scope: Scope,
    id: u64,
    task: String,
    name: String,
    when: Option<i64>,
    kind: Action,
    folder: Option<Entity<InputState>>,
}

fn time(value: &str) -> Option<Option<i64>> {
    if value == "now" {
        return Some(None);
    }
    if value.len() != 16 || !value.is_ascii() {
        return None;
    }
    let date = value.parse::<jiff::civil::DateTime>().ok()?;
    let at = jiff::tz::TimeZone::system()
        .to_ambiguous_zoned(date)
        .unambiguous()
        .ok()?
        .timestamp();
    (at > jiff::Timestamp::now()).then_some(Some(at.as_millisecond()))
}
fn assignment(title: &str, doer: Doer, start_ms: Option<i64>) -> PlanStep {
    PlanStep {
        title: title.into(),
        due: None,
        assignment: Assignment {
            doer,
            review: true,
            start_ms,
            without: vec![],
        },
        after: vec![],
    }
}
fn normalized(text: &str) -> String {
    text.trim().trim_end_matches(['.', '?', '!']).to_lowercase()
}
fn phrase(stop: &flow::StopView) -> Option<String> {
    use flow::Consequence as C;
    let target = stop.target.as_deref()?.trim();
    let (verb, preposition) = match stop.kind {
        C::Send => ("Send", "to"),
        C::Publish => ("Publish", "on"),
        C::Delete => ("Delete", "from"),
        _ => return None,
    };
    if target.is_empty() || stop.always.is_some() || stop.step.trim().is_empty() {
        return None;
    }
    let step = stop.step.trim().trim_end_matches(['.', '?', '!']);
    let step = step.strip_prefix(verb).unwrap_or(step).trim();
    let words = format!("{verb} {step} {preposition} {target}");
    if step.is_empty()
        || words.len() > 140
        || zephium_host::voice::contains_recognized_secret(&words)
        || words
            .chars()
            .any(|c| !c.is_alphanumeric() && !matches!(c, ' ' | '-' | '.' | '’' | '\''))
    {
        return None;
    }
    Some(words)
}

pub(super) fn agreement(stop: &flow::StopView, heard: &str) -> bool {
    phrase(stop).is_some_and(|p| normalized(&p) == normalized(heard))
}

impl Shell {
    pub(in crate::shell) fn spoken_agreement(&self, stop: &flow::StopView) -> Option<String> {
        self.voice.live.as_ref().filter(|a| !a.muted)?;
        phrase(stop)
    }

    pub(super) fn answer_live(
        &mut self,
        view: &Snapshot,
        words: &str,
        cx: &mut Context<Self>,
    ) -> Status {
        if view.serial != self.flow_serial()
            || self.connected.workflow.waiting
            || self.connected.workflow.manual
            || normalized(&view.heard) != normalized(words)
            || self.always_enters().is_some()
        {
            return Status::Unavailable;
        }
        let Some(stop) = &self.flow.stop else {
            return Status::Unavailable;
        };
        let intent = if normalized(words) == "stop the run" {
            flow::FlowIntent::Stop(view.serial)
        } else if agreement(stop, words) {
            flow::FlowIntent::AllowOnce(view.serial)
        } else {
            return Status::NeedsPermission;
        };
        self.flow_intent(intent, cx);
        Status::Submitted
    }

    pub(super) fn propose_voice(
        &mut self,
        kind: Action,
        text: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Status {
        let (name, when, task) = match kind {
            Action::Save if text == "note" => {
                let Some(talk) = self
                    .voice
                    .live
                    .as_ref()
                    .map(|a| a.history.trim())
                    .filter(|s| !s.is_empty())
                else {
                    return Status::Unavailable;
                };
                ("note", None, talk)
            }
            Action::Save => {
                let Some(titles) = text.strip_prefix("tasks\n") else {
                    return Status::Unavailable;
                };
                if titles.trim().is_empty()
                    || titles.lines().count() > 16
                    || titles.lines().any(|t| t.trim().is_empty())
                {
                    return Status::Unavailable;
                }
                ("tasks", None, titles)
            }
            Action::Coding | Action::Assign => {
                if self.voice.coding.is_some() {
                    return Status::Unavailable;
                }
                let Some((name, task)) = text.split_once('\n') else {
                    return Status::Unavailable;
                };
                let (when, task) = if kind == Action::Assign {
                    let Some((when, task)) = task.split_once('\n') else {
                        return Status::Unavailable;
                    };
                    let Some(at) = time(when) else {
                        return Status::Unavailable;
                    };
                    (at, task)
                } else {
                    (None, task)
                };
                if name.trim().is_empty()
                    || name.len() > 40
                    || !name.bytes().all(|b| b.is_ascii_alphabetic() || b == b' ')
                    || task.trim().is_empty()
                    || task.contains('\n')
                {
                    return Status::Unavailable;
                }
                (name.trim(), when, task)
            }
            _ => return Status::Unavailable,
        };
        let coding =
            kind == Action::Coding || (kind == Action::Assign && !matches!(name, "me" | "Zephium"));
        if coding && self.connected.outside.is_none() {
            return Status::Unavailable;
        }
        let task = task.to_owned();
        let folder = coding.then(|| {
            cx.new(|cx| InputState::new(w, cx).placeholder("Full path to the project folder"))
        });
        let scope = self.store.scope().0;
        let Some(active) = &mut self.voice.live else {
            return Status::Unavailable;
        };
        self.question_serial += 1;
        active.proposal = Some(Proposal {
            scope,
            id: self.question_serial,
            task,
            name: name.into(),
            when,
            kind,
            folder,
        });
        cx.notify();
        Status::Waiting
    }

    pub(in crate::shell) fn drop_voice_proposal(&mut self, cx: &mut Context<Self>) {
        if let Some(active) = &mut self.voice.live
            && active.proposal.take().is_some()
        {
            cx.notify()
        }
    }

    pub(in crate::shell) fn voice_review(
        &self,
        wide: gpui::Pixels,
        cx: &mut Context<Self>,
    ) -> Option<Ask> {
        let active = self.voice.live.as_ref()?;
        let p = active.proposal.as_ref()?;
        let id = p.id;
        let (title, action) = match p.kind {
            Action::Save if p.name == "note" => ("Keep this conversation as a note?", "Save note"),
            Action::Save => ("Add these tasks?", "Add tasks"),
            Action::Assign => ("Assign this task?", "Assign"),
            _ => ("Give this work to a coding agent?", "Start agent"),
        };
        let mut sheet = Ask::new(("voice-review", id as usize), Sign::Agent, title)
            .width(wide)
            .bare();
        if p.kind != Action::Save {
            sheet = sheet
                .fact("Who", p.name.clone())
                .fact("Work", p.task.clone());
            if let Some(at) = p
                .when
                .and_then(|ms| jiff::Timestamp::from_millisecond(ms).ok())
            {
                sheet = sheet.fact(
                    "When",
                    at.to_zoned(jiff::tz::TimeZone::system())
                        .datetime()
                        .to_string(),
                )
            } else {
                sheet = sheet.fact("When", "Now")
            }
        } else if p.name == "tasks" {
            sheet = sheet.fact("Tasks", p.task.clone())
        } else {
            sheet = sheet.means(if active.incomplete {
                "Some words were omitted from this note. Audio is never saved."
            } else {
                "Saves the words of both speakers in this workspace. Audio is never saved."
            })
        }
        if let Some(input) = &p.folder {
            sheet = sheet.inside(TextField::new(
                input,
                "Folder",
                wide - zephium_ui::tokens::space::s16() * 2.
                    - zephium_ui::tokens::size::control_l()
                    - zephium_ui::tokens::space::s12(),
            ))
        }
        let cancel = Button::new("voice-review-cancel", "Cancel").on_press(self.on_shell(
            cx,
            move |s, _, cx| {
                if s.voice
                    .live
                    .as_ref()
                    .and_then(|a| a.proposal.as_ref())
                    .is_some_and(|p| p.id == id)
                {
                    s.drop_voice_proposal(cx)
                }
            },
        ));
        Some(
            sheet.answer(cancel).answer(
                Button::new("voice-review-go", action)
                    .on_press(self.on_shell(cx, move |s, w, cx| s.accept_work(id, w, cx))),
            ),
        )
    }

    fn accept_work(&mut self, id: u64, w: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = self.voice.live.as_ref().and_then(|a| a.proposal.as_ref()) else {
            return;
        };
        if p.id != id
            || p.scope != self.store.scope().0
            || self.store.link.private
            || self.flow.stop.is_some()
            || !self.outside.is_empty()
            || !self.asking.is_empty()
        {
            return;
        }
        let folder = p
            .folder
            .as_ref()
            .map(|f| std::path::PathBuf::from(f.read(cx).value().trim()));
        if folder
            .as_ref()
            .is_some_and(|f| !f.is_absolute() || f.parent().is_none())
        {
            return self.notice("Enter the full path of a project folder.", cx);
        }
        let Some(p) = self.voice.live.as_mut().and_then(|a| a.proposal.take()) else {
            return;
        };
        cx.notify();
        if p.kind == Action::Save {
            if p.name == "note" {
                self.new_note(p.task)
            } else {
                self.add_voice_tasks(p.task.lines(), cx)
            }
        } else if let Some(folder) = folder {
            let Some(host) = self.connected.outside.clone() else {
                return;
            };
            let scope = p.scope;
            self.voice.coding = Some(cx.spawn_in(w, async move |weak, cx| {
                let result = tokio::spawn(async move {
                    if p.kind == Action::Coding {
                        host.start_named(scope, p.name, p.task, folder)
                            .await
                            .map(Prepared::Started)
                    } else {
                        Outside::coding_doer(p.name, folder)
                            .await
                            .map(|d| Prepared::Planned(assignment(&p.task, d, p.when)))
                    }
                })
                .await;
                let _ = weak.update_in(cx, |s, w, cx| {
                    s.voice.coding = None;
                    if s.store.scope().0 != scope {
                        return;
                    }
                    match result {
                        Ok(Ok(Prepared::Started(run))) => s.view_agent(run, w, cx),
                        Ok(Ok(Prepared::Planned(step))) => s.accept_step(step),
                        _ => s.notice("Check the agent and project folder.", cx),
                    }
                });
            }));
        } else {
            self.accept_step(assignment(
                &p.task,
                if p.name == "me" {
                    Doer::Person
                } else {
                    Doer::Zephium
                },
                p.when,
            ))
        }
    }

    fn accept_step(&mut self, step: PlanStep) {
        self.then(
            m::Ask::Planner(self.store.state.revision, PlannerEdit::Accept(vec![step])),
            |s, done, _, cx| {
                if done.is_some() {
                    s.confirmed("Task added", cx)
                } else {
                    s.notice("Couldn’t assign that task.", cx)
                }
            },
        );
    }
}
