use super::*;
use flow::{FlowIntent as I, PieceView, Reading, StepKind, Why};
use std::time::Instant;
use tokio::sync::mpsc;

#[derive(Default)]
pub(in crate::shell) struct Workflow {
    action: Option<Task<()>>,
    halt: Option<tokio::sync::watch::Sender<bool>>,
    pick: Option<Task<()>>,
    watch: Option<Task<()>>,
    recorder: Option<Rc<wf::Recorder>>,
    draft: Option<wf::Recorded>,
    changes: Option<mpsc::Sender<wf::PickChange>>,
    pause: Option<wf::Pause>,
    pub(in crate::shell) board: Option<p::ResourceId>,
    pub(in crate::shell) rect: Option<Rect>,
    pub(super) problems: Vec<(SharedString, Why)>,
    again: Option<(p::Workflow, p::ResourceId)>,
    command: SharedString,
    pub(in crate::shell) waiting: bool,
    pub(in crate::shell) manual: bool,
    frame: bool,
    pub(in crate::shell) pointing: bool,
}
impl Workflow {
    pub(super) fn busy(&self) -> bool {
        self.action.is_some()
            || self.recorder.is_some()
            || self.draft.is_some()
            || self.pick.is_some()
    }
}

fn why(e: wf::Error) -> Why {
    use wf::{Error as E, Reason as R};
    match e {
        E::Conflict => Why::ChangedElsewhere,
        E::Step { why, .. } | E::Refused(why) => match why {
            R::SignIn => Why::SignIn,
            R::Challenge => Why::ProveHuman,
            R::DocumentChanged => Why::PageChanged,
            R::DocumentUnavailable => Why::PageClosed,
            R::PrivateWindow => Why::PrivateWindow,
            R::PickerClosed => Why::PointingClosed,
            R::InvalidName => Why::BadName,
            R::DuplicatePiece => Why::AlreadyCollected,
            R::Cancelled => Why::Stopped,
            R::Timeout => Why::TooSlow,
            R::ButtonChanged => Why::ButtonChanged,
            R::ValueChanged => Why::DifferentValue,
            R::Covered => Why::Covered,
            R::Field => Why::FieldMoved,
            R::CaptureFailed => Why::NoPicture,
            R::ItemGone => Why::ItemGone,
            _ => Why::CannotReadAgain,
        },
        E::InvalidWorkflow | E::StoreRejected => Why::NotSaved,
        E::InvalidScope => Why::PageClosed,
        _ => Why::StepFailed,
    }
}

impl Shell {
    pub(super) fn stop_workflow(&self) {
        if let Some(halt) = &self.connected.workflow.halt {
            halt.send_replace(true);
        }
    }
    pub(super) fn handle_flow(&mut self, i: I, w: &mut Window, cx: &mut Context<Self>) {
        match i {
            I::AllowOnce | I::Stop | I::DoItMyself => {
                if self.connected.workflow.waiting {
                    return;
                }
                let sent = if let Some(id) = self.connected.agent.permission {
                    self.connected.agent.control.as_ref().is_some_and(|c| {
                        if matches!(i, I::Stop) {
                            c.pause()
                        } else {
                            c.decide(id, matches!(i, I::AllowOnce))
                        }
                        .is_ok()
                    })
                } else if let Some(q) = self.connected.workflow.pause.take() {
                    let answer = match i {
                        I::AllowOnce if matches!(q.step, p::Step::Action { .. }) => {
                            wf::Decision::AllowOnce
                        }
                        I::DoItMyself => wf::Decision::HandledByPerson,
                        _ => wf::Decision::Cancel,
                    };
                    q.reply.send(answer).is_ok()
                } else {
                    return;
                };
                if sent {
                    self.connected.workflow.waiting = true;
                    cx.notify()
                } else {
                    self.notice("This request is no longer active", cx)
                }
            }
            I::CancelPointing => {
                self.connected.workflow.pointing = false;
                self.connected.workflow.pick = None;
                self.connected.workflow.changes = None;
                self.point(None, cx);
            }
            I::Keep | I::Follow(_) | I::Larger | I::Smaller => {
                let Some(tx) = &self.connected.workflow.changes else {
                    return;
                };
                let change = match i {
                    I::Larger => wf::PickChange::Larger,
                    I::Smaller => wf::PickChange::Smaller,
                    I::Follow(f) => wf::PickChange::Follow(match f {
                        flow::Follow::Item => wf::Follow::Item,
                        flow::Follow::Top(n) => wf::Follow::Top(n),
                    }),
                    _ => wf::PickChange::Keep,
                };
                if tx.try_send(change).is_err() {
                    self.notice("Wait for the selection to update", cx)
                }
            }
            I::PointAgain(id) => {
                let state = &self.store.state;
                let Some(piece) = state.canvas.pieces.get(&id) else {
                    return;
                };
                let Some((workflow, url)) = state.attention.workflows.values().find_map(|f| {
                    Some((
                        f.clone(),
                        f.collects.iter().find(|c| c.id == piece.id)?.at.url.clone(),
                    ))
                }) else {
                    return;
                };
                let page = self.cards().iter().find_map(|card| {
                    let address = self.store.address(card.id)?;
                    (address == url).then_some(card.id)
                });
                let Some(page) = page else {
                    return self.notice("Open the original page to point again", cx);
                };
                self.connected.workflow.again = Some((workflow, piece.id));
                self.open_card(page, w, cx);
                self.notice("Choose Grab to point at the replacement", cx)
            }
            I::Grab => self.grab(w, cx),
            I::Record => self.record_work(w, cx),
            I::CancelRecording | I::Discard => {
                let f = &mut self.connected.workflow;
                if f.action.is_some() && f.draft.is_some() {
                    return;
                }
                f.action = None;
                f.pointing = false;
                f.pick = None;
                f.watch = None;
                f.changes = None;
                f.recorder = None;
                f.draft = None;
                self.point(None, cx);
                self.recording(None, cx);
                self.close_review(cx)
            }
            I::PauseRecording(paused) => {
                let f = &mut self.connected.workflow;
                if f.pick.is_some() || f.action.is_some() {
                    return;
                }
                let Some(rec) = f.recorder.clone() else {
                    return;
                };
                f.action = Some(cx.spawn(async move |this, cx| {
                    let result = rec.pause(paused).await;
                    let _ = this.update(cx, |s, cx| {
                        s.connected.workflow.action = None;
                        if result.is_ok()
                            && let Some(view) = &mut s.flow.recorder
                        {
                            view.paused = paused;
                            cx.notify()
                        } else {
                            s.notice("Recording is no longer available", cx)
                        }
                    });
                }));
            }
            I::FinishRecording => {
                let f = &mut self.connected.workflow;
                if f.pick.is_some() || f.action.is_some() {
                    return;
                }
                let Some(rec) = f.recorder.take() else { return };
                let rec = match Rc::try_unwrap(rec) {
                    Ok(rec) => rec,
                    Err(rec) => {
                        f.recorder = Some(rec);
                        return self.notice("Recording is still busy", cx);
                    }
                };
                f.watch = None;
                f.action = Some(cx.spawn_in(w, async move |this, cx| {
                    let result = rec.stop().await;
                    let _ = this.update_in(cx, |s, w, cx| {
                        s.connected.workflow.action = None;
                        s.recording(None, cx);
                        match result {
                            Ok(d) => s.review_recording(d, w, cx),
                            Err(e) => s.notice(flow::say(why(e)), cx),
                        }
                    });
                }));
            }
            I::Save {
                name,
                command,
                steps,
                schedule,
            } => {
                let f = &mut self.connected.workflow;
                if f.action.is_some() {
                    return;
                }
                let Some(mut draft) = f.draft.clone() else {
                    return;
                };
                let schedule = schedule.map(|(hour, minute, days)| p::Schedule {
                    hour,
                    minute,
                    weekdays: days.into_iter().map(|d| d + 1).collect(),
                });
                if let Err(e) = draft.review(steps, schedule) {
                    return self.notice(flow::say(why(e)), cx);
                }
                f.action = Some(cx.spawn_in(w, async move |this, cx| {
                    let result = draft.save(name, command).await;
                    let _ = this.update_in(cx, |s, w, cx| {
                        s.connected.workflow.action = None;
                        match result {
                            Ok((id, outcome)) => {
                                s.connected.workflow.draft = None;
                                s.close_review(cx);
                                if outcome.is_some() {
                                    s.show_board(id, w, cx)
                                }
                            }
                            Err(e) => s.notice(flow::say(why(e)), cx),
                        }
                    });
                }));
            }
            I::Run(id) => {
                if self.connected.workflow.busy() || self.connected.agent.driver.is_some() {
                    return self.notice("Finish the current run first", cx);
                }
                let Some(host) = self.workflows() else {
                    return self.notice("Workflows need an ordinary workspace", cx);
                };
                let Some(workflow) = self.store.state.attention.workflows.get(&id).cloned() else {
                    return;
                };
                if self.place != Place::Canvas {
                    self.go_back(w, cx)
                }
                let Ok(mut run) = host.run_reviewed(workflow.clone()) else {
                    return self.notice("Could not start this workflow", cx);
                };
                self.set_run(
                    Some(RunView {
                        id: 0,
                        asked: workflow.command.clone().into(),
                        now: Now::Starting,
                        pages: Vec::new(),
                    }),
                    w,
                    cx,
                );
                let f = &mut self.connected.workflow;
                f.halt = Some(run.cancellation());
                f.command = workflow.command.into();
                f.problems.clear();
                f.board = Some(workflow.id);
                f.action = Some(cx.spawn_in(w, async move |this, cx| {
                    while let Some(event) = run.events.recv().await {
                        let end = matches!(
                            event,
                            wf::Progress::Finished(_)
                                | wf::Progress::Stopped(_)
                                | wf::Progress::Failed { .. }
                        );
                        if this
                            .update_in(cx, |s, w, cx| s.workflow_progress(event, w, cx))
                            .is_err()
                            || end
                        {
                            return;
                        }
                    }
                    let _ = this.update_in(cx, |s, w, cx| {
                        s.workflow_progress(
                            wf::Progress::Failed {
                                why: wf::Error::Unavailable,
                                outcome: None,
                            },
                            w,
                            cx,
                        )
                    });
                }));
            }
        }
    }

    fn record_work(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.connected.workflow.busy() || self.connected.agent.driver.is_some() {
            return;
        }
        if self.open_page_id().is_none() {
            return self.notice("Open a page and choose Record", cx);
        }
        let Some(host) = self.workflows() else {
            return self.notice("Recording needs an ordinary page", cx);
        };
        self.connected.workflow.action = Some(cx.spawn_in(w, async move |this, cx| {
            let result = host.record().await;
            let _ = this.update_in(cx, |s, w, cx| {
                s.connected.workflow.action = None;
                let rec = match result {
                    Ok(rec) => rec,
                    Err(e) => return s.notice(flow::say(why(e)), cx),
                };
                let mut updates = rec.steps.clone();
                let steps = updates
                    .borrow_and_update()
                    .iter()
                    .cloned()
                    .map(Into::into)
                    .collect();
                s.connected.workflow.recorder = Some(Rc::new(rec));
                s.recording(
                    Some(flow::RecorderView {
                        command: "".into(),
                        steps,
                        started: Instant::now(),
                        paused: false,
                    }),
                    cx,
                );
                s.return_focus(w, cx);
                s.connected.workflow.watch = Some(cx.spawn(async move |this, cx| {
                    while updates.changed().await.is_ok() {
                        let steps = updates
                            .borrow_and_update()
                            .iter()
                            .cloned()
                            .map(Into::into)
                            .collect();
                        if this
                            .update(cx, |s, cx| {
                                if let Some(view) = &mut s.flow.recorder {
                                    view.steps = steps;
                                    cx.notify()
                                }
                            })
                            .is_err()
                        {
                            return;
                        }
                    }
                    let _ = this.update(cx, |s, cx| {
                        s.connected.workflow.recorder = None;
                        s.recording(None, cx);
                        s.notice(flow::say(Why::RecordingEnded), cx)
                    });
                }));
            });
        }));
    }
    fn review_recording(&mut self, d: wf::Recorded, w: &mut Window, cx: &mut Context<Self>) {
        use p::Step::*;
        let steps = d
            .workflow()
            .steps
            .iter()
            .zip(d.sentences())
            .enumerate()
            .map(|(from, (step, sentence))| {
                let kind = match step {
                    Visit(_) | Open { .. } => StepKind::Visit,
                    Read(_) => StepKind::Read,
                    Action { .. } => StepKind::Changes,
                    Instruction(_) => StepKind::Note,
                    Ask { .. } => StepKind::Ask,
                };
                flow::ReviewStep {
                    from,
                    sentence: sentence.into(),
                    kind,
                    collect: matches!(step, Read(_)).then_some(true),
                }
            })
            .collect();
        // Named after the page it was done on, until the person says better.
        let page = self
            .open_page_id()
            .and_then(|id| self.card(id))
            .map(|c| c.title.chars().take(60).collect::<String>())
            .filter(|title| !title.trim().is_empty());
        if self.place != Place::Canvas {
            self.go_back(w, cx)
        }
        let name = page.as_ref().unwrap_or(&d.workflow().name);
        let command = page
            .as_deref()
            .and_then(command_for)
            .map(|command| self.free_command(command))
            .unwrap_or_else(|| d.workflow().command.clone());
        self.review(name, &command, steps, w, cx);
        if let Some(r) = &mut self.flow.review {
            r.timed = false;
        }
        self.connected.workflow.draft = Some(d);
    }
    fn grab(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(card) = self.open_page_id() else {
            return;
        };
        let Some(host) = self.workflows() else {
            return self.notice("Grab needs an ordinary page", cx);
        };
        let name = self.card(card).map_or_else(
            || "Piece".into(),
            |c| c.title.chars().take(60).collect::<String>(),
        );
        self.quiet(cx);
        let f = &mut self.connected.workflow;
        if self.connected.agent.driver.is_some()
            || f.pick.is_some()
            || f.action.is_some()
            || self.flow.recorder.as_ref().is_some_and(|r| r.paused)
        {
            return;
        }
        let (previews, mut rx) = mpsc::channel(1);
        let (tx, changes) = mpsc::channel(1);
        f.changes = Some(tx);
        let rec = f.recorder.clone();
        let again = f.again.take().filter(|(workflow, id)| {
            workflow
                .collects
                .iter()
                .any(|c| c.id == *id && self.info.get(&card).is_some_and(|p| p.url == c.at.url))
        });
        let (ready, mut started) = tokio::sync::oneshot::channel();
        f.pick = Some(cx.spawn_in(w, async move |this, cx| {
            let picker = wf::Picker {
                ready,
                previews,
                changes,
            };
            let pick = async {
                if let Some(rec) = rec {
                    rec.pick_review(name.clone(), picker).await?;
                    return Ok(None);
                }
                let previous = again
                    .as_ref()
                    .map(|(w, _)| (w.name.clone(), w.command.clone()));
                let d = host.pick_review(name.clone(), picker, again).await?;
                let (title, command) = previous
                    .unwrap_or_else(|| (name.clone(), format!("/piece-{}", d.workflow().id)));
                d.save(title, command).await.map(|(id, _)| Some(id))
            };
            tokio::pin!(pick);
            let mut active = false;
            let result = loop {
                tokio::select! {
                    result = &mut pick => break result,
                    ready = &mut started, if !active => {
                        active=true;
                        if ready.is_ok() && this.update(cx,|s,cx|{
                            s.connected.workflow.pointing=true;
                            cx.notify();
                        }).is_err(){return}
                    }
                    Some(p) = rx.recv() => {
                        let [x,y,width,height] = p.at;
                        let follow=match p.follow{
                            wf::Follow::Top(n)=>flow::Follow::Top(n),
                            _=>flow::Follow::Item,
                        };
                        if this.update(cx,|s,cx|{
                            s.point(Some(flow::GrabView{
                                card, at:(x,y,width,height), name:name.clone().into(),
                                preview:p.text.into(), list:p.list, follow,
                            }),cx)
                        }).is_err(){return}
                    }
                }
            };
            let _ = this.update_in(cx, |s, w, cx| {
                s.connected.workflow.pick = None;
                s.connected.workflow.pointing = false;
                s.connected.workflow.changes = None;
                s.point(None, cx);
                match result {
                    Ok(Some(id)) => s.show_board(id, w, cx),
                    Ok(None) => {}
                    Err(e) => s.notice(flow::say(why(e)), cx),
                }
            });
        }));
    }

    pub(super) fn workflow_progress(
        &mut self,
        event: wf::Progress,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use wf::Progress::*;
        let f = &mut self.connected.workflow;
        f.waiting = false;
        f.pause = None;
        f.manual = false;
        self.flow.stop = None;
        match event {
            Step { index, .. } => {
                let text = format!("{} · Step {}", f.command, index + 1);
                let command = f.command.clone();
                if self.connected.agent.driver.is_none() {
                    self.set_run(
                        Some(RunView {
                            id: 0,
                            asked: command,
                            now: Now::Working(text.into()),
                            pages: Vec::new(),
                        }),
                        w,
                        cx,
                    )
                }
            }
            Waiting(q) => {
                let (url, step, manual) = match &q.step {
                    p::Step::Action { at, .. } => {
                        (at.url.as_str(), format!("Press “{}”", at.quote), false)
                    }
                    p::Step::Ask { url, name } => (url.as_str(), name.clone(), true),
                    p::Step::Instruction(name) => ("", name.clone(), true),
                    _ => return,
                };
                let site = media::site_name(url).unwrap_or_else(|| "this step".into());
                let view = flow::StopView {
                    command: f.command.clone(),
                    step: step.into(),
                    site: site.into(),
                    kind: flow::Consequence::Irreversible,
                    target: None,
                };
                f.manual = manual;
                f.pause = Some(q);
                self.stop_before(Some(view), cx)
            }
            terminal => {
                let outcome = match terminal {
                    Finished(o) | Stopped(o) => Some(o),
                    Failed { why: e, outcome } => {
                        f.problems.push((f.command.clone(), why(e)));
                        outcome
                    }
                    _ => None,
                };
                let id = f.board;
                f.halt = None;
                f.action = None;
                if self.connected.agent.driver.is_none() {
                    self.set_run(None, w, cx)
                }
                if let Some(id) = id
                    && outcome.is_some()
                {
                    self.show_board(id, w, cx)
                } else if outcome.is_none() {
                    self.notice("The workflow could not finish", cx)
                }
            }
        }
        cx.notify();
    }
    fn show_board(&mut self, id: p::ResourceId, w: &mut Window, cx: &mut Context<Self>) {
        if self.place != Place::Canvas {
            self.go_back(w, cx)
        }
        self.connected.workflow.board = Some(id);
        self.connected.workflow.frame = true;
        self.project_pieces(cx);
    }
    pub(super) fn frame_board(&mut self, cx: &mut Context<Self>) {
        if let Some(rect) = self.connected.workflow.rect {
            self.look_beside(rect, cx)
        }
    }
    pub(in crate::shell) fn project_pieces(&mut self, cx: &mut Context<Self>) {
        let state = &self.store.state;
        let mut pieces = Vec::new();
        let mut board = None;
        for (&board_id, result) in state.canvas.boards.iter().rev() {
            let Some(card) = state.canvas.run_cards.get(&board_id) else {
                continue;
            };
            let p::CardKind::WorkflowBoard(id) = card.kind else {
                continue;
            };
            if self.connected.workflow.board.is_some_and(|want| want != id) {
                continue;
            }
            let Some(flow) = state.attention.workflows.get(&id) else {
                continue;
            };
            let mut rows = Vec::new();
            for piece in &result.pieces {
                let Some(c) = flow.collects.iter().find(|c| c.id == piece.id) else {
                    continue;
                };
                let Some((&id, _)) = state.canvas.pieces.iter().find(|(_, p)| p.id == piece.id)
                else {
                    continue;
                };
                let view = self.piece_view(id, piece, c);
                rows.push(view);
            }
            let view = flow::BoardView {
                command: if flow.name.trim().is_empty() {
                    flow.command.clone().into()
                } else {
                    flow.name.clone().into()
                },
                // A run with nothing to add says its own name again.
                summary: if result.summary == flow.name {
                    "".into()
                } else {
                    result.summary.clone().into()
                },
                when: if rows
                    .iter()
                    .any(|r| matches!(r.fresh, flow::Fresh::Stale { .. }))
                {
                    "Last available".into()
                } else {
                    "Latest run".into()
                },
                pieces: rows,
                problems: self.connected.workflow.problems.clone(),
            };
            let width = if view.pieces.len() > 1 { 760. } else { 420. };
            let (_, height) = flow::board_places(&view, width);
            let mut at = self.free_spot();
            if let Some(answer) = self.answer_bounds(cx) {
                at.x = at.x.max(answer.end().x + 80.)
            }
            if let Some(map) = self.search.read(cx).bounds() {
                at.x = at.x.max(map.end().x + 80.)
            }
            board = Some((view, Rect::new(at.x, at.y, width, height)));
            break;
        }
        for (&id, piece) in state.canvas.pieces.iter() {
            let Some(c) = state
                .attention
                .workflows
                .values()
                .flat_map(|w| &w.collects)
                .find(|c| c.id == piece.id)
            else {
                continue;
            };
            if let Some(card) = self.card(id) {
                pieces.push((self.piece_view(id, piece, c), card.bounds.rect()))
            }
        }
        self.connected.workflow.rect = board.as_ref().map(|(_, r)| *r);
        self.flow_layer.update(cx, |l, cx| {
            l.set_pieces(pieces, cx);
            l.set_board(board, cx)
        });
        if self.connected.workflow.frame && self.connected.workflow.rect.is_some() {
            self.connected.workflow.frame = false;
            self.frame_board(cx)
        }
    }
    fn piece_view(&self, id: p::CardId, piece: &p::Piece, c: &p::Collection) -> PieceView {
        use wf::Value as V;
        let reading = match V::stored(c, piece) {
            Some(V::Money { .. } | V::Number(_)) => Reading::Value {
                value: piece.value.clone().into(),
                change: None,
                better: None,
            },
            Some(V::Count { amount, noun }) => Reading::Count {
                amount,
                noun: noun.into(),
            },
            Some(V::List(v)) => Reading::List(v.into_iter().map(Into::into).collect()),
            Some(V::Table(rows)) => Reading::Table(
                rows.into_iter()
                    .map(|v| v.into_iter().map(Into::into).collect())
                    .collect(),
            ),
            Some(_) => Reading::Text(piece.value.clone().into()),
            None => Reading::Picture,
        };
        let since = super::place::day_of(piece.captured_ms).map_or_else(
            || "earlier".into(),
            |day| places::words::say_day(day, self.today()).into(),
        );
        let fresh = if piece.stale {
            flow::Fresh::Stale {
                since,
                why: Why::CannotReadAgain,
            }
        } else {
            flow::Fresh::Read(since)
        };
        let site = media::site(&c.at.url).unwrap_or_default();
        let b = self.board.borrow();
        let picture = b.media.picture(id).map(|image| {
            let size = image.size(0);
            search::Picture {
                width: size.width.0 as u32,
                height: size.height.0 as u32,
                image: Some(image),
            }
        });
        PieceView {
            id,
            name: c.name.clone().into(),
            icon: b.site_icon(&site),
            site: site.into(),
            reading,
            picture,
            fresh,
            history: vec![],
        }
    }
}

impl Shell {
    /// The command, with a number behind it when another workflow has it.
    fn free_command(&self, command: String) -> String {
        let taken = |c: &str| self.flow.workflows.iter().any(|w| *w.command == *c);
        if !taken(&command) {
            return command;
        }
        (2..=self.flow.workflows.len() + 2)
            .map(|n| format!("{command}-{n}"))
            .find(|c| !taken(c))
            .unwrap_or(command)
    }
}

/// What one could type to run something of this name: its first words.
fn command_for(name: &str) -> Option<String> {
    let mut command = String::new();
    let words = name
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty());
    for word in words {
        if command.chars().count() + word.chars().count() > 24 {
            break;
        }
        command.push(if command.is_empty() { '/' } else { '-' });
        command.push_str(&word.to_lowercase());
    }
    (!command.is_empty()).then_some(command)
}
