use super::*;
use crate::model::Title;
use crate::pages::{runs, workflows as wf, DownloadProgress};
use answer::{AnswerIntent, Now, RunIntent, RunView};
use flow::{FlowIntent, RunState};
use gpui::SharedString;
use zephium_core::downloads::{DownloadCall, DownloadCompletion, DownloadResponse};
use zephium_host::cards::outside;
use zephium_host::product as p;

mod agent;
mod maps;
mod place;
pub(super) mod projection;
mod workflows;

#[derive(Default)]
pub(super) struct Connected {
    pub(super) message: Option<&'static str>,
    pub(super) agent: agent::Agent,
    pub(super) workflow: workflows::Workflow,
    map: maps::Map,
    timer: Option<Task<()>>,
    outside: Option<outside::Outside>,
    grants: Vec<outside::Granted>,
    listener: Option<Task<()>>,
    pub(super) permission_reply: Option<Task<()>>,
    cut: Option<Task<()>>,
    transfers: HashMap<String, u64>,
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
            cx.subscribe_in(&shell, window, |s, _, i: &SearchAsked, w, cx| {
                s.search_map(i, w, cx)
            }),
            cx.subscribe(&shell, |s, _, i: &DownloadProgress, cx| {
                s.receive_downloads(&i.0, cx)
            }),
            cx.subscribe(&shell, |s, _, i: &downloads::DownloadIntent, cx| {
                s.handle_download(i, cx)
            }),
        ]);
        self.draw_searches(
            std::env::var("ZEPHIUM_SEARCH_ORIGIN")
                .is_ok_and(|s| zephium_search::ConfiguredServer::new(&s).is_ok()),
        );
        self.download_call(
            String::new(),
            DownloadCall::List {
                before: None,
                limit: 100,
            },
            cx,
        );
        self.project_work(window, cx);
        self.read_clock(cx);
        self.connected.timer = Some(cx.spawn_in(window, async move |this, cx| {
            let mut clock = wf::Clock::default();
            loop {
                cx.background_executor()
                    .timer(Duration::from_secs(30))
                    .await;
                let Ok(Ok((date, minute))) =
                    tokio::task::spawn_blocking(wf::Clock::local_minute).await
                else {
                    continue;
                };
                if this
                    .update_in(cx, |s, w, cx| {
                        s.set_today(date, cx);
                        if !w.is_visible()
                            || !w.is_window_active()
                            || s.running.is_some()
                            || s.place != Place::Canvas
                            || s.connected.workflow.busy()
                            || s.places.open.is_some()
                            || s.workflows().is_none()
                        {
                            return;
                        }
                        let product = &s.store;
                        if let Some((&id, _)) = product
                            .state
                            .attention
                            .workflows
                            .iter()
                            .find(|(_, flow)| clock.due(flow, date, minute))
                        {
                            s.flow_intent(FlowIntent::Run(id), cx)
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        }));
    }
    pub(super) fn disconnect_workspace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.connected.message = None;
        self.connected.agent = Default::default();
        self.connected.workflow = Default::default();
        self.connected.map = Default::default();
        self.flow = Default::default();
        self.board.borrow_mut().runs.clear();
        self.show_answer(None, cx);
        self.set_run(None, window, cx);
        self.pulled.clear();
        self.search.update(cx, |l, cx| l.clear(cx));
        self.show_panel(None, cx);
        self.connected.permission_reply = None;
        self.expire_outside(cx);
    }
    pub fn work_ready(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.connected.agent.document.is_none() {
            self.restore_agent(window, cx)
        }
        cx.notify()
    }
    pub(super) fn project_work(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.project_places(cx);
        self.project_pieces(cx);
        self.restore_agent(window, cx);
        self.restore_map(cx);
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
    pub fn connect_outside(&mut self, outside: outside::Outside, cx: &mut Context<Self>) {
        let mut changed = outside.control.grant_changes();
        self.connected.outside = Some(outside.clone());
        self.connected.listener = Some(cx.spawn(async move |this, cx| loop {
            if let Ok(rows) = outside.grants().await
                && this
                    .update(cx, |s, cx| {
                        s.connected.grants = rows;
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
    fn receive_downloads(&mut self, response: &DownloadResponse, cx: &mut Context<Self>) {
        use downloads::*;
        use zephium_core::downloads::DownloadState as D;
        let entries = match response {
            DownloadResponse::Page { entries, .. } => entries,
            DownloadResponse::Updates {
                entries, removed, ..
            } => {
                self.downloads
                    .retain(|d| !removed.iter().any(|id| id == d.id.as_ref()));
                for id in removed {
                    // Only the initial list can still contain a removed row.
                    if self.connected.replies.contains_key("") {
                        self.connected.transfers.insert(id.clone(), u64::MAX);
                    } else {
                        self.connected.transfers.remove(id);
                    }
                }
                entries
            }
            _ => return,
        };
        let before = self.downloads.clone();
        for d in entries.iter().rev() {
            let Ok(rev) = d.revision.parse::<u64>() else {
                continue;
            };
            if self
                .connected
                .transfers
                .get(&d.id)
                .is_some_and(|old| *old >= rev)
            {
                continue;
            }
            self.connected.transfers.insert(d.id.clone(), rev);
            let got = match d.state {
                D::Pending => Got::Starting,
                D::Receiving | D::Cancelling | D::Finalizing => Got::Coming,
                D::Paused => Got::Paused,
                D::Held => Got::Held,
                D::Completed => Got::Done,
                D::Cancelled => Got::Stopped,
                D::Failed | D::Interrupted => Got::Failed("Download interrupted".into()),
            };
            let row = Downloading {
                id: d.id.clone().into(),
                name: d.filename.clone().into(),
                site: media::site(&d.source)
                    .unwrap_or_else(|| "this site".into())
                    .into(),
                received: d.received.parse().unwrap_or_default(),
                total: d.total.as_ref().and_then(|v| v.parse().ok()),
                got,
                insecure: d.insecure,
            };
            if let Some(old) = self.downloads.iter_mut().find(|old| old.id == row.id) {
                *old = row
            } else {
                self.downloads.insert(0, row)
            }
        }
        self.downloads_moved(&before, cx);
    }
    fn handle_download(&mut self, i: &downloads::DownloadIntent, cx: &mut Context<Self>) {
        use downloads::DownloadIntent::*;
        let (id, call) = match i {
            Show(id) => (id, DownloadCall::Reveal { id: id.to_string() }),
            Keep(id) => (id, DownloadCall::Keep { id: id.to_string() }),
            Delete(id) => (id, DownloadCall::Discard { id: id.to_string() }),
            Resume(id) => (id, DownloadCall::Resume { id: id.to_string() }),
            Cancel(id) => (id, DownloadCall::Cancel { id: id.to_string() }),
            Dismiss(_) => return,
        };
        self.download_call(id.to_string(), call, cx)
    }
    fn download_call(&mut self, id: String, call: DownloadCall, cx: &mut Context<Self>) {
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
                        Ok(DownloadResponse::Error { .. }) | Err(_) if !id.is_empty() => {
                            s.notice("The download could not be changed", cx)
                        }
                        Ok(value) => s.receive_downloads(&value, cx),
                        _ => {}
                    }
                    if id.is_empty() {
                        s.connected.transfers.retain(|_, rev| *rev != u64::MAX);
                    }
                });
            }),
        );
    }
    pub(super) fn notice(&mut self, message: &'static str, cx: &mut Context<Self>) {
        self.connected.message = Some(message);
        cx.notify();
    }
}
