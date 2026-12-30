use super::*;
use crate::pages::{runs, workflows as wf, DownloadProgress};
use answer::{AnswerIntent, Now, RunIntent, RunView};
use flow::{FlowIntent, RunState};
use gpui::SharedString;
use zephium_core::downloads::{DownloadCall, DownloadCompletion, DownloadResponse};
use zephium_host::cards::outside;
use zephium_host::product as p;

pub(super) mod agent;
mod kept;
pub(super) mod maps;
mod place;
pub(super) use place::written_task;
pub(super) mod steps;
mod workflows;

#[derive(Default)]
pub(super) struct Connected {
    pub(super) watch: super::watch::Watches,
    pub(super) agent: agent::Agent,
    /// What the canvas had at hand while the chat has the agent.
    behind: Option<agent::Behind>,
    /// The canvas is followed now while the chat has the agent. What it asks
    /// waits until it has the agent itself.
    aback: bool,
    /// Asked before the one before it had begun. They come right after it.
    later: std::collections::VecDeque<agent::Later>,
    /// What was at work for the chat when it was last heard of.
    talks: std::collections::HashSet<p::ResourceId>,
    pub(super) workflow: workflows::Workflow,
    map: maps::Map,
    together: kept::Together,
    /// The search that was open in each workspace when the person left it.
    pub(super) left_open: HashMap<WorkspaceId, search::LeftOpen>,
    pub(super) tied: maps::Tied,
    lit: steps::Lit,

    pub(super) outside: Option<outside::Outside>,
    /// The question of a program from outside that shows all it means.
    pub(super) spelled: Option<u64>,
    pub(super) setting: Option<Task<()>>,
    grants: Vec<outside::Granted>,
    listener: Option<Task<()>>,
    pub(super) permission_reply: Option<Task<()>>,
    cut: Option<Task<()>>,
    replies: HashMap<String, Task<()>>,
    place: place::Waiting,
    pub(super) open_task: Option<p::ResourceId>,
}

impl Shell {
    pub(super) fn connect(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let shell = cx.entity();
        self._subs.extend([
            cx.subscribe_in(&shell, window, |s, _, i: &RunIntent, w, cx| {
                s.handle_run(i, w, cx)
            }),
            cx.subscribe_in(&shell, window, |s, _, i: &AnswerIntent, w, cx| {
                s.handle_answer(i, w, cx)
            }),
            cx.subscribe_in(&shell, window, |s, _, i: &FlowIntent, w, cx| {
                s.handle_flow(i.clone(), w, cx)
            }),
            cx.subscribe_in(&shell, window, |s, _, i: &places::PlaceIntent, w, cx| {
                s.handle_place(i, w, cx)
            }),
            cx.subscribe_in(&shell, window, |s, _, i: &SearchAsked, _, cx| {
                s.search_map(i, cx)
            }),
            cx.subscribe(&shell, |s, _, i: &DownloadProgress, cx| {
                s.receive_downloads(&i.0, cx)
            }),
            cx.subscribe_in(
                &shell,
                window,
                |s, _, i: &downloads::DownloadIntent, w, cx| s.handle_download(i, w, cx),
            ),
        ]);
        let source = self.pages.borrow().search();
        self.draw_searches(source.is_some());
        let private = self.store.link.private;
        self.search.update(cx, |layer, _| {
            layer.offers_agent = !private;
            layer.offers_deeper = source.is_some_and(|s| s.offers_deeper());
        });
        let owner = &self.store.state.downloads.value;
        let loaded = owner.loaded;
        // A background transfer can update the feed before its first page.
        // That page only emits rows whose revision changed since the update.
        if loaded || (cfg!(windows) && !owner.rows.is_empty()) {
            self.set_downloads(
                owner.rows.iter().map(|d| Self::download_row(d)).collect(),
                cx,
            )
        }
        if !loaded {
            self.download_call(
                String::new(),
                DownloadCall::List {
                    before: None,
                    limit: 100,
                },
                cx,
            );
        }
        self.project_work(window, cx);
        self.follow_watches(cx);
        self.read_clock(cx);
    }
    pub(super) fn disconnect_workspace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.cancel_voice(cx);
        self.quiet(cx);
        self.connected.agent = Default::default();
        self.connected.behind = None;
        self.connected.later.clear();
        self.connected.talks.clear();
        self.connected.workflow = Default::default();
        self.connected.map = Default::default();
        self.connected.watch = Default::default();
        self.board.borrow_mut().watches.clear();
        self.follow_watches(cx);
        self.flow = Default::default();
        self.board.borrow_mut().runs.clear();
        self.show_answer(None, cx);
        self.answer_layer
            .update(cx, |l, cx| l.set_question(None, cx));
        self.set_run(None, window, cx);
        self.search.update(cx, |l, cx| l.leave(cx));
        self.show_panel(None, cx);
        self.connected.permission_reply = None;
        self.expire_outside(cx);
        self.leave_sessions(cx);
    }
    pub fn work_ready(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.connected.agent.document.is_none() {
            self.restore_agent(window, cx)
        }
        cx.notify()
    }
    pub(super) fn project_runs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.restore_agent(window, cx);
        self.tell_visits(cx);
        self.follow_road(cx);
        self.project_workflow(window, cx);
        self.find_sight(cx);
        if self.aside_out() {
            self.tell_dialogue(cx);
        }
    }
    pub(super) fn project_work(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.read_sessions(cx);
        self.load_watches(cx);
        self.project_places(cx);
        self.project_pieces(cx);
        self.restore_agent(window, cx);
        self.follow_road(cx);
        self.restore_map(cx);
        self.project_workflow(window, cx);
        self.find_sight(cx);
        if let Some(id) = self.connected.open_task
            && {
                let p = &self.store;
                p.state
                    .attention
                    .tasks
                    .get(&id)
                    .is_some_and(|(t, _)| t.context.workspace == p.state.canvas.scope.workspace)
            }
        {
            self.connected.open_task = None;
            self.open_task(id, window, cx)
        }
    }
    /// The programs that were let in here and may work, by the name they gave.
    pub(super) fn programs(
        &self,
    ) -> impl Iterator<Item = (crate::model::ResourceId, SharedString)> + '_ {
        let space = self.store.state.canvas.scope.space;
        let grants = self.connected.grants.iter();
        let may = grants.filter(move |g| g.change && g.space == space);
        may.filter_map(|g| Some((g.id, g.label.clone()?.into())))
    }
    pub fn connect_outside(&mut self, outside: outside::Outside, cx: &mut Context<Self>) {
        let mut changed = outside.changes();
        self.connected.outside = Some(outside.clone());
        self.find_agents(cx);
        self.read_sessions(cx);
        self.connected.listener = Some(cx.spawn(async move |this, cx| loop {
            if let Ok(rows) = outside.grants().await
                && this
                    .update(cx, |s, cx| {
                        s.connected.grants = rows;
                        cx.notify();
                        s.project_places(cx);
                    })
                    .is_err()
            {
                break;
            }
            if changed.changed().await.is_err() {
                break;
            }
        }));
    }
    fn download_row(d: &zephium_core::downloads::DownloadView) -> downloads::Downloading {
        use downloads::*;
        use zephium_core::downloads::DownloadState as D;
        let got = match d.state {
            D::Pending => Got::Starting,
            D::Receiving => Got::Coming,
            D::Cancelling => Got::Stopping,
            D::Finalizing => Got::Finishing,
            D::Paused => Got::Paused,
            D::PausedRestart if d.can_restart => Got::PausedRestart,
            D::PausedRestart => Got::NeedsLink,
            D::Held => Got::Held,
            D::Completed => Got::Done,
            D::Cancelled => Got::Stopped,
            D::Interrupted if cfg!(windows) => Got::Stopped,
            D::Failed | D::Interrupted => Got::Failed(
                d.error
                    .map(zephium_host::downloads::message)
                    .unwrap_or("Download interrupted")
                    .into(),
            ),
        };
        Downloading {
            id: d.id.clone().into(),
            name: d.filename.clone().into(),
            site: media::site(&d.source)
                .unwrap_or_else(|| "this site".into())
                .into(),
            received: d.received.parse().unwrap_or_default(),
            total: d.total.as_ref().and_then(|v| v.parse().ok()),
            got,
            insecure: d.insecure,
            at: d.created_at.parse().unwrap_or_default(),
        }
    }
    fn receive_downloads(&mut self, response: &DownloadResponse, cx: &mut Context<Self>) {
        let entries = match response {
            DownloadResponse::Page { entries, .. } => entries,
            DownloadResponse::Updates {
                entries, removed, ..
            } => {
                self.downloads
                    .retain(|d| !removed.iter().any(|id| id == d.id.as_ref()));
                entries
            }
            _ => return,
        };
        let mut ended = None;
        let mut came = Vec::new();
        for d in entries.iter().rev() {
            let row = Self::download_row(d);
            let at = self.downloads.partition_point(|old| old.id > row.id);
            if let Some(old) = self.downloads.get_mut(at).filter(|old| old.id == row.id) {
                if row.just_ended(old) {
                    self.heard.download(&row);
                    came.push(row.id.clone());
                    ended = Some(row.id.clone());
                }
                *old = row;
            } else {
                self.downloads.insert(at, row);
            }
        }
        for id in came {
            self.came_in(id, cx);
        }
        self.downloads_moved(ended, cx);
    }
    fn handle_download(
        &mut self,
        i: &downloads::DownloadIntent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use downloads::DownloadIntent::*;
        let (id, call) = match i {
            Restart(id) => {
                if self.connected.replies.contains_key(id.as_ref()) {
                    return;
                }
                let taking_pause = self
                    .downloads
                    .iter()
                    .any(|row| row.id == *id && row.got == downloads::Got::PausedRestart);
                let (tx, rx) = tokio::sync::oneshot::channel();
                self.downloads(
                    DownloadCall::Restart { id: id.to_string() },
                    DownloadCompletion::new(move |r| {
                        let _ = tx.send(r);
                    }),
                );
                let key = id.to_string();
                let scope = self.store.scope().0;
                self.connected.replies.insert(
                    key.clone(),
                    cx.spawn_in(w, async move |weak, cx| {
                        let reply = rx.await;
                        let _ = weak.update_in(cx, |s, w, cx| {
                            s.connected.replies.remove(&key);
                            // Taking the address removes the old pause. Its removal
                            // may reach the list before this reply.
                            if s.store.scope().0 != scope
                                || (!taking_pause
                                    && !s.downloads.iter().any(|r| r.id.as_ref() == key))
                            {
                                return;
                            }
                            match reply {
                                Ok(DownloadResponse::Restart(url)) => {
                                    s.open_from_place(url.into_string(), String::new(), w, cx)
                                }
                                Ok(DownloadResponse::Error {
                                    error: zephium_core::downloads::DownloadError::Source,
                                }) => {
                                    let words = "This link can’t be used again. Paste a new one.";
                                    s.notice(words, cx);
                                    s.ask_new_link(w, cx)
                                }
                                Ok(DownloadResponse::Error { error }) => {
                                    s.notice(zephium_host::downloads::message(error), cx)
                                }
                                _ => s.notice("Couldn’t start the download again.", cx),
                            }
                        });
                    }),
                );
                return;
            }
            Pause(id) => (id, DownloadCall::Pause { id: id.to_string() }),
            Open(id) => (id, DownloadCall::Open { id: id.to_string() }),
            Show(id) => (id, DownloadCall::Reveal { id: id.to_string() }),
            Keep(id) => (id, DownloadCall::Keep { id: id.to_string() }),
            Delete(id) => (id, DownloadCall::Discard { id: id.to_string() }),
            Resume(id) => (id, DownloadCall::Resume { id: id.to_string() }),
            Cancel(id) => (id, DownloadCall::Cancel { id: id.to_string() }),
            Dismiss(id) => (id, DownloadCall::Forget { id: id.to_string() }),
        };
        self.download_call(id.to_string(), call, cx)
    }
    fn download_call(&mut self, id: String, call: DownloadCall, cx: &mut Context<Self>) {
        let scope = self.store.scope().0;
        let open = matches!(call, DownloadCall::Open { .. });
        if self.connected.replies.contains_key(&id) {
            return;
        }
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.downloads(
            call,
            DownloadCompletion::new(move |r| {
                let _ = tx.send(r);
            }),
        );
        self.connected.replies.insert(
            id.clone(),
            cx.spawn(async move |this, cx| {
                let result = rx.await;
                let _ = this.update(cx, |s, cx| {
                    s.connected.replies.remove(&id);
                    match result {
                        // The list is read by itself, and nobody waits for it.
                        Ok(DownloadResponse::Error { .. }) if id.is_empty() => {}
                        Ok(DownloadResponse::Error { error }) => {
                            s.notice(zephium_host::downloads::message(error), cx)
                        }
                        Err(_) if !id.is_empty() => {
                            s.notice("The download could not be changed", cx)
                        }
                        Ok(DownloadResponse::Located(path))
                            if open
                                && s.store.scope().0 == scope
                                && zephium_host::documents::pdf(&path) =>
                        {
                            s.open_document(path, (0, 0))
                        }
                        Ok(value) => s.receive_downloads(&value, cx),
                        _ => {}
                    }
                });
            }),
        );
    }
}
