use super::*;
use flow::{FlowIntent as I, PieceView, Reading, StepKind, Why};
use std::sync::Arc;
use std::time::Instant;
use tokio::sync::mpsc;
use zephium_host::cards::schedules::{Choice, WorkflowAsk, WorkflowView};

#[derive(Default)]
pub(in crate::shell) struct Workflow {
    action: Option<Task<()>>,
    playback: Option<Arc<WorkflowView>>,
    pick: Option<Task<()>>,
    watch: Option<Task<()>>,
    recorder: Option<Rc<wf::Recorder>>,
    morning: Option<p::CardId>,
    draft: Option<wf::Recorded>,
    changes: Option<mpsc::Sender<wf::PickChange>>,

    pub(in crate::shell) board: Option<p::ResourceId>,
    pub(in crate::shell) rect: Option<Rect>,
    /// The card that stands for the board.
    card: Option<p::CardId>,
    pub(super) problems: Vec<(SharedString, Why)>,
    again: Option<(p::Workflow, p::ResourceId)>,

    pub(in crate::shell) waiting: bool,
    pub(in crate::shell) manual: bool,
    frame: bool,
    pub(in crate::shell) pointing: bool,
}
impl Workflow {
    /// The board on the canvas: its card, and the room it takes.
    pub(in crate::shell) fn board_at(&self) -> Option<(p::CardId, Rect)> {
        self.card.zip(self.rect)
    }

    pub(in crate::shell) fn busy(&self) -> bool {
        self.playback.as_ref().is_some_and(|p| p.live)
            || self.action.is_some()
            || self.recorder.is_some()
            || self.draft.is_some()
            || self.pick.is_some()
    }
}

fn why(e: wf::Error) -> Why {
    use wf::{Error as E, Reason as R};
    match e {
        E::IncompleteReceipt => Why::Unknown,
        E::Conflict => Why::ChangedElsewhere,
        E::Step { why, .. } | E::Refused(why) => match why {
            R::SignIn => Why::SignIn,
            R::Challenge => Why::ProveHuman,
            R::DocumentChanged => Why::PageChanged,
            R::DocumentUnavailable | R::Invisible => Why::PageClosed,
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
        if let Some(flow) = &self.connected.workflow.playback {
            self.enqueue(m::Ask::Run(runs::RunAsk::Workflow(WorkflowAsk::Stop(
                flow.token,
            ))));
        }
    }
    pub(super) fn handle_flow(&mut self, i: I, w: &mut Window, cx: &mut Context<Self>) {
        match i {
            I::AllowOnce(serial) | I::Stop(serial) | I::DoItMyself(serial) => {
                if self.flow_serial() != serial
                    || self.flow.stop.is_none()
                    || self.connected.workflow.waiting
                {
                    return;
                }
                let sent = if let Some(id) = self.connected.agent.permission {
                    if let Some(key) = self.connected.agent.key {
                        use runs::RunAsk;
                        if matches!(i, I::AllowOnce(_))
                            && let Some(site) = self.always_enters()
                        {
                            self.enters_always(site, cx)
                        }
                        let ask = match i {
                            I::Stop(_) => RunAsk::Pause(key),
                            I::AllowOnce(_) => RunAsk::Allow(key, id),
                            _ => RunAsk::Refuse(key, id),
                        };
                        self.then(m::Ask::Run(ask), move |s, done, _, cx| {
                            if done.is_none() && s.flow_serial() == serial {
                                s.connected.workflow.waiting = false;
                                s.notice("This request is no longer active", cx)
                            }
                        });
                        true
                    } else {
                        false
                    }
                } else if let Some(flow) = &self.connected.workflow.playback
                    && let Some((id, _)) = &flow.question
                {
                    let choice = match i {
                        I::AllowOnce(_) => Choice::AllowOnce,
                        I::DoItMyself(_) => Choice::Handled,
                        _ => Choice::Cancel,
                    };
                    self.then(
                        m::Ask::Run(runs::RunAsk::Workflow(WorkflowAsk::Decide(
                            flow.token, *id, choice,
                        ))),
                        move |s, d, _, cx| {
                            if d.is_none() && s.flow_serial() == serial {
                                s.connected.workflow.waiting = false;
                                s.notice("This request is no longer active", cx)
                            }
                        },
                    );
                    true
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
                        let morning = s
                            .flow
                            .recorder
                            .as_ref()
                            .is_some_and(|r| r.command.as_ref() == "/morning");
                        s.recording(None, cx);
                        match result {
                            Ok(d) => s.review_recording(d, morning, w, cx),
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
                if self.connected.workflow.busy() || self.connected.agent.live {
                    return self.notice("Finish the current run first", cx);
                }
                let Some(workflow) = self.store.state.attention.workflows.get(&id).cloned() else {
                    return;
                };
                if self.place != Place::Canvas {
                    self.go_back(w, cx)
                }
                self.then(
                    m::Ask::Run(runs::RunAsk::Workflow(WorkflowAsk::Start(Arc::new(
                        workflow,
                    )))),
                    |s, d, _, cx| {
                        if d.is_none() {
                            s.notice("Could not start this workflow", cx)
                        }
                    },
                );
            }
        }
    }

    pub(in crate::shell) fn prepare_morning(&mut self, id: p::CardId, cx: &mut Context<Self>) {
        if !self.connected.workflow.busy() {
            self.connected.workflow.morning = Some(id);
            self.notice(
                "Press Record, take a piece from each site, then choose Finish to review /morning.",
                cx,
            );
        }
    }

    fn record_work(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.connected.workflow.busy() || self.connected.agent.live {
            return;
        }
        if self.open_page_id().is_none() {
            return self.notice("Open a page and choose Record", cx);
        }
        let Some(host) = self.workflows() else {
            return self.notice("Recording needs an ordinary page", cx);
        };
        let morning = self.connected.workflow.morning.take() == self.open_page_id();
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
                        command: if morning { "/morning" } else { "" }.into(),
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
    fn review_recording(
        &mut self,
        d: wf::Recorded,
        morning: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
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
        if morning {
            self.review(
                "Morning",
                &self.free_command("/morning".into()),
                steps,
                w,
                cx,
            );
        } else {
            self.review(name, &command, steps, w, cx);
        }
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
        if self.connected.agent.live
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
            workflow.collects.iter().any(|c| {
                c.id == *id
                    && self
                        .store
                        .state
                        .pages
                        .cards
                        .get(&card)
                        .is_some_and(|p| p.url == c.at.url)
            })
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

    pub(super) fn project_workflow(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self
            .store
            .state
            .runs
            .workflow
            .clone()
            .filter(|r| r.scope == self.store.state.canvas.scope)
        else {
            return;
        };
        let f = &mut self.connected.workflow;
        if f.playback.as_ref().is_some_and(|p| Arc::ptr_eq(p, &row)) {
            return;
        }
        let previous = f.playback.replace(row.clone());
        let attached = previous.is_some_and(|v| v.token == row.token);
        if !row.live && !attached && row.scheduled {
            return;
        }
        f.waiting = false;
        f.manual = false;
        if !attached {
            f.problems.clear()
        }
        if self.connected.agent.permission.is_none() {
            self.flow.stop = None
        }
        if let Some((_, question)) = &row.question {
            let (url, step, manual) = match question {
                p::Step::Action { at, .. } => {
                    (at.url.as_str(), format!("Press “{}”", at.quote), false)
                }
                p::Step::Ask { url, name } => (url.as_str(), name.clone(), true),
                p::Step::Instruction(name) => ("", name.clone(), true),
                _ => return,
            };
            f.manual = manual;
            if self.connected.agent.permission.is_none() {
                self.stop_before(
                    Some(flow::StopView {
                        cost: None,
                        always: None,
                        page: None,
                        why: None,
                        command: row.command.clone().into(),
                        site: media::site_name(url)
                            .unwrap_or_else(|| "this step".into())
                            .into(),
                        step: step.into(),
                        kind: flow::Consequence::Irreversible,
                        target: None,
                    }),
                    cx,
                );
            }
        } else if !row.live {
            if let Some(error) = row.failed {
                f.problems.push((row.command.clone().into(), why(error)));
            }
            if self.running.as_ref().is_some_and(|r| r.view.id == 0) {
                self.set_run(None, w, cx)
            }
            if !row.scheduled && self.place == Place::Canvas && row.failed.is_none() {
                self.show_board(row.workflow, w, cx)
            } else if row.failed.is_some() {
                self.notice("The workflow could not finish", cx)
            }
        } else if !self.connected.agent.live {
            let now = row.index.map_or(Now::Starting, |i| {
                Now::Working(format!("{} · Step {}", row.command, i + 1).into())
            });
            self.set_run(
                Some(RunView {
                    id: 0,
                    asked: row.command.clone().into(),
                    now,
                    pages: vec![],
                }),
                w,
                cx,
            );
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
                // Its own card may be out of view, where its reading isn't loaded.
                let kind = p::CardKind::Piece(piece.id);
                let Some(card) = self.cards().iter().find(|c| c.kind == kind) else {
                    continue;
                };
                let view = self.piece_view(card.id, piece, c);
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
            // It finds its place in its row.
            let at = self.connected.workflow.rect.unwrap_or_default().origin;
            board = Some((board_id, view, Rect::new(at.x, at.y, width, height)));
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
        self.connected.workflow.rect = board.as_ref().map(|(.., r)| *r);
        self.connected.workflow.card = board.as_ref().map(|(id, ..)| *id);
        let board = board.map(|(_, view, rect)| (view, rect));
        self.flow_layer.update(cx, |l, cx| {
            l.set_pieces(pieces, cx);
            l.set_board(board, cx)
        });
        self.settle_rows(cx);
        if self.connected.workflow.frame && self.connected.workflow.rect.is_some() {
            self.connected.workflow.frame = false;
            self.frame_board(cx)
        }
    }
    fn piece_view(&self, id: p::CardId, piece: &p::Piece, c: &p::Collection) -> PieceView {
        use wf::Value as V;
        // A watch may report only a line of prose. Require the exact saved
        // selection and the collection's original type before replacing a value.
        let watched = self
            .connected
            .watch
            .rows
            .iter()
            .filter_map(|(row, _)| {
                let options = &row.plan.as_ref()?.options;
                if options.card != id
                    || options.at != c.at
                    || c.at.quote.is_empty()
                    || row.scope != self.store.state.canvas.scope
                {
                    return None;
                }
                let mut history = row.history.iter().rev();
                let last = history.next()?;
                if last.captured_ms <= piece.captured_ms {
                    return None;
                }
                let candidate = p::Piece {
                    value: last.value.clone(),
                    previous: Some(
                        history
                            .next()
                            .filter(|v| v.captured_ms > piece.captured_ms)
                            .map_or_else(|| piece.value.clone(), |v| v.value.clone()),
                    ),
                    captured_ms: last.captured_ms,
                    stale: row.last_error.is_some(),
                    ..piece.clone()
                };
                match V::stored(c, &candidate)? {
                    V::Money { .. } | V::Number(_) | V::Count { .. } | V::Table(_) => {
                        Some(candidate)
                    }
                    _ => None,
                }
            })
            .max_by_key(|v| v.captured_ms);
        let piece = watched.as_ref().unwrap_or(piece);
        let reading = match V::stored(c, piece) {
            Some(V::Money { .. } | V::Number(_)) => Reading::Value {
                value: piece.value.clone().into(),
                change: V::change(c, piece).map(|p| (p, "since last run".into())),
                better: None,
            },
            Some(V::Count { .. }) if piece.previous.is_some() => Reading::Value {
                value: piece.value.clone().into(),
                change: V::change(c, piece).map(|p| (p, "since last run".into())),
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
        let since: SharedString = jiff::Timestamp::from_millisecond(piece.captured_ms)
            .ok()
            .and_then(|t| {
                let local = t.to_zoned(jiff::tz::TimeZone::system());
                let date =
                    p::Date::new(local.year() as u16, local.month() as u8, local.day() as u8)?;
                Some(
                    format!(
                        "{} {}",
                        places::words::say_day(date, self.today()),
                        local.strftime("%H:%M")
                    )
                    .into(),
                )
            })
            .unwrap_or_else(|| "earlier".into());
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

#[test]
fn a_delayed_click_cannot_allow_the_next_question() -> anyhow::Result<()> {
    bench::run(|b| {
        b.update(|s, w, cx| {
            let question = flow::StopView {
                command: "".into(),
                step: "Press “Send”?".into(),
                site: "Office".into(),
                page: None,
                why: None,
                target: None,
                cost: None,
                always: None,
                kind: flow::Consequence::Send,
            };
            s.connected.agent.key = Some(runs::Key {
                profile: 1.into(),
                space: 2.into(),
                workspace: 3.into(),
                run: p::ResourceId::generate(),
            });
            s.connected.agent.permission = Some(p::ResourceId::generate());
            s.stop_before(Some(question.clone()), cx);
            let old = I::AllowOnce(s.flow_serial());
            s.connected.agent.permission = Some(p::ResourceId::generate());
            s.stop_before(Some(question), cx);
            s.handle_flow(old, w, cx);
            assert!(!s.connected.workflow.waiting);
            s.handle_flow(I::AllowOnce(s.flow_serial()), w, cx);
            assert!(s.connected.workflow.waiting);
        })
    })
}
