//! One event owner per profile that is not private. No command, launch path or grant
//! comes from a page. A dropped or expired sheet always means cancel.
use super::{emit, runs, workflows, Event, Profile};
use std::{sync::Arc, time::Duration};
use tokio::{
    sync::{mpsc, oneshot, watch},
    task::{JoinHandle, JoinSet},
};
use zephium_agents::{self as agent, SessionEvent};
use zephium_engine::WebviewEngine;
use zephium_product::{
    connected::WorkspaceControl,
    outside::{Connection, Selected, Session, Sessions},
    Error, ResourceId, Scope, Step,
};

pub struct Access {
    pub change: bool,
    pub pages: bool,
    pub workflows: Vec<ResourceId>,
}

pub struct Launch {
    pub scope: Scope,
    pub spec: agent::StartSpec,
    pub words: String,
    pub selected: Vec<Selected>,
    pub share_library: bool,
    pub access: Option<Access>,
}

#[derive(Clone)]
pub struct Granted {
    pub id: ResourceId,
    pub space: zephium_product::SpaceId,
    pub label: Option<String>,
    pub pages: bool,
    pub change: bool,
    pub workflows: Vec<ResourceId>,
    /// Sites it may read as the person.
    pub sites: Vec<String>,
    client: String,
}
enum Command {
    Assigned(
        Box<zephium_product::Dispatch>,
        oneshot::Sender<Result<Session, Error>>,
    ),
    Reclaim(ResourceId, oneshot::Sender<Result<(), Error>>),
    Grants(oneshot::Sender<Vec<Granted>>),
    Cut(
        String,
        zephium_product::SpaceId,
        oneshot::Sender<Result<(), Error>>,
    ),
    Launch(Box<Launch>, oneshot::Sender<Result<Session, Error>>),
    Stop(Session, oneshot::Sender<Result<(), Error>>),
}

#[derive(Clone)]
pub struct Outside {
    control: WorkspaceControl,
    listener: Arc<listener::Local>,
    commands: mpsc::Sender<Command>,
}

mod listener;
impl Outside {
    pub fn changes(&self) -> watch::Receiver<u64> {
        self.control.grant_changes()
    }
    pub fn enabled(&self) -> bool {
        self.listener.enabled()
    }
    pub fn failed(&self) -> bool {
        self.listener.failed()
    }
    /// Whether another program can reach it now.
    pub fn listening(&self) -> bool {
        self.listener.listening()
    }
    pub async fn enable(&self, on: bool) -> Result<(), Error> {
        self.listener.enable(on).await
    }
    pub async fn grants(&self) -> Result<Vec<Granted>, Error> {
        let (tx, rx) = oneshot::channel();
        self.commands
            .send(Command::Grants(tx))
            .await
            .map_err(|_| Error::Unavailable)?;
        rx.await.map_err(|_| Error::Unavailable)
    }
    /// Lets a connected program work, or only look, from now on.
    pub async fn let_work(&self, grant: &Granted, work: bool) -> Result<(), Error> {
        self.listener.let_work(grant, work).await
    }
    pub async fn cut(&self, grant: &Granted) -> Result<(), Error> {
        // Invalidate calls immediately, even when the session driver is busy.
        self.listener.cut(grant).await?;
        if grant.label.is_some() {
            return Ok(());
        }
        let (tx, rx) = oneshot::channel();
        self.commands
            .send(Command::Cut(grant.client.clone(), grant.space, tx))
            .await
            .map_err(|_| Error::Unavailable)?;
        rx.await.map_err(|_| Error::Unavailable)?
    }
    pub(super) async fn assigned(&self, job: zephium_product::Dispatch) -> Result<Session, Error> {
        let (send, recv) = oneshot::channel();
        self.commands
            .send(Command::Assigned(Box::new(job), send))
            .await
            .map_err(|_| Error::Unavailable)?;
        recv.await.map_err(|_| Error::Unavailable)?
    }
    pub(super) async fn reclaim(&self, run: ResourceId) -> Result<(), Error> {
        let (send, recv) = oneshot::channel();
        self.commands
            .send(Command::Reclaim(run, send))
            .await
            .map_err(|_| Error::Unavailable)?;
        recv.await.map_err(|_| Error::Unavailable)?
    }
    /// The person picks the folder. Speech can name an installed built-in
    /// agent but cannot specify an executable, switch modes or grant access.
    pub async fn start_named(
        &self,
        scope: Scope,
        name: String,
        words: String,
        folder: std::path::PathBuf,
    ) -> Result<ResourceId, Error> {
        let provider = tokio::task::spawn_blocking(move || {
            let name = name.to_ascii_lowercase();
            let kind = name.strip_suffix(" code").unwrap_or(&name);
            agent::installed(&Default::default()).into_iter().find(|p| {
                !matches!(p, agent::Provider::Acp { .. })
                    && serde_json::to_value(p)
                        .ok()
                        .and_then(|v| v.get("kind").map(|k| k == kind))
                        == Some(true)
            })
        })
        .await
        .map_err(|_| Error::Unavailable)?
        .ok_or(Error::Unavailable)?;
        let spec = agent::StartSpec {
            id: agent::SessionId(u128::from_be_bytes(ResourceId::generate().bytes()).into()),
            provider,
            folder,
            launch: agent::Launch::New { prompt: None },
            model: None,
            effort: None,
            mode: agent::ModeId("ask".into()),
            mcp: None,
            attachments_dir: Default::default(),
            #[cfg(target_os = "macos")]
            group_record: None,
        };
        self.launch(Launch {
            scope,
            spec,
            words,
            selected: vec![],
            share_library: false,
            access: None,
        })
        .await
        .map(|s| s.run)
    }
    pub async fn launch(&self, launch: Launch) -> Result<Session, Error> {
        let (send, recv) = oneshot::channel();
        self.commands
            .send(Command::Launch(Box::new(launch), send))
            .await
            .map_err(|_| Error::Unavailable)?;
        recv.await.map_err(|_| Error::Unavailable)?
    }
    pub async fn stop(&self, session: Session) -> Result<(), Error> {
        let (send, recv) = oneshot::channel();
        self.commands
            .send(Command::Stop(session, send))
            .await
            .map_err(|_| Error::Unavailable)?;
        recv.await.map_err(|_| Error::Unavailable)?
    }
}

struct Choice {
    allow: bool,
    change: bool,
    receipt: oneshot::Sender<bool>,
}
pub struct Permission {
    /// The name a connecting program gave itself.
    pub who: Option<String>,
    pub scope: Scope,
    pub run: ResourceId,
    pub detail: String,
    pub can_allow: bool,
    reply: Option<oneshot::Sender<Choice>>,
}
impl Permission {
    pub fn pending(&self) -> bool {
        self.reply.as_ref().is_none_or(|tx| !tx.is_closed())
    }
    pub fn answer(&mut self, allow: bool) -> Option<oneshot::Receiver<bool>> {
        self.choose(allow, false)
    }
    pub fn choose(&mut self, allow: bool, change: bool) -> Option<oneshot::Receiver<bool>> {
        let (receipt, rx) = oneshot::channel();
        let _ = self.reply.take()?.send(Choice {
            allow: allow && self.can_allow,
            change: change && self.who.is_some(),
            receipt,
        });
        Some(rx)
    }
}

fn reviewable(text: &str) -> bool {
    !text.trim().is_empty()
        && text.len() <= 1024
        && !text.chars().any(|c| {
            (c.is_control() && c != '\n')
                || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
        })
        && !text.contains("zph1_")
        && !agent::contains_recognized_secret(text)
}

fn describe(request: &agent::Request) -> (String, Option<String>) {
    use agent::RequestKind::*;
    let unsupported = || ("This request cannot be reviewed safely here.".into(), None);
    let detail = match &request.kind {
        Command { command, cwd, .. } if !command.is_empty() => format!("Run in {cwd}\n{command}"),
        Tool { name, title, input } if !name.is_empty() => format!("Use {name}\n{title}\n{input}"),
        Edit {
            files,
            diff: Some(diff),
            ..
        } if !files.is_empty() && !diff.is_empty() => format!("Edit {}\n{diff}", files.join(", ")),
        Permission { summary } => summary.clone(),
        _ => return unsupported(),
    };
    if !reviewable(&detail) {
        return unsupported();
    }
    let mut candidates = request
        .options
        .iter()
        .filter(|o| o.kind == agent::OptionKind::AllowOnce);
    let once = candidates
        .next()
        .filter(|_| candidates.next().is_none())
        .filter(|o| {
            !o.native.is_empty()
                && request
                    .options
                    .iter()
                    .filter(|v| v.native == o.native)
                    .count()
                    == 1
        })
        .map(|o| o.native.clone());
    (detail, once)
}

pub(super) struct Owner {
    pub outside: Outside,
    server: JoinHandle<()>,
    sessions: JoinHandle<bool>,
    workflows: JoinHandle<()>,
}
impl Owner {
    pub fn start(
        profile: &Profile,
        engine: Arc<WebviewEngine>,
        visible: runs::Presentation,
        events: async_channel::Sender<Event>,
    ) -> Self {
        let partition = profile.partition;
        let product = profile.product();
        let jobs = profile.jobs.clone();
        let guests = runs::Guests::new(profile.runs.clone(), visible.clone(), jobs.clone());
        let (control, mut requests) = product.control();
        let control = control.with_web(guests.clone());
        let (listener, server) =
            listener::Local::mount(profile, control.clone(), visible.clone(), events.clone());
        let _ = guests.on_site.set(Box::new({
            let listener = Arc::downgrade(&listener);
            move |client, site| {
                if let Some(listener) = listener.upgrade() {
                    listener.site_allowed(client, site)
                }
            }
        }));
        let (commands, rx) = mpsc::channel(16);
        let sessions = tokio::spawn(pump(
            product.sessions(),
            control.clone(),
            listener.clone(),
            visible.clone(),
            rx,
            events.clone(),
            jobs.stopping.subscribe(),
        ));
        let mut stop = jobs.stopping.subscribe();
        let workflows = tokio::spawn(async move {
            loop {
                let request = tokio::select! {
                    biased;
                    _ = stop.changed() => break,
                    Some(request) = requests.recv() => request,
                };
                let expected = request.workflow().clone();
                let (product, jobs, engine) = (product.clone(), jobs.clone(), engine.clone());
                let (events, visible) = (&events, &visible);
                let result = request
                    .drive(|scope, _, cancel| async move {
                        let flows = workflows::Workflows::new(
                            partition, product, jobs, engine, scope, None,
                        )?;
                        drive(
                            scope,
                            flows.run_reviewed(expected)?,
                            cancel,
                            events,
                            visible,
                        )
                        .await;
                        Ok::<_, workflows::Error>(())
                    })
                    .await;
                if matches!(result, Ok(Err(_))) {
                    eprintln!("Workspace workflow could not start");
                }
            }
        });
        Self {
            outside: Outside {
                control,
                commands,
                listener,
            },
            server,
            sessions,
            workflows,
        }
    }
    pub async fn join(self) -> bool {
        self.outside.control.close().await;
        let (sessions, flows, server) = tokio::join!(self.sessions, self.workflows, self.server);
        matches!(sessions, Ok(true)) && flows.is_ok() && server.is_ok()
    }
}

async fn drive(
    scope: Scope,
    mut run: workflows::Run,
    mut cancel: watch::Receiver<bool>,
    events: &async_channel::Sender<Event>,
    visible: &runs::Presentation,
) {
    use workflows::{Decision, Progress};
    loop {
        let progress = tokio::select! {
            biased;
            _ = cancel.changed() => break,
            progress = run.events.recv() => progress,
        };
        let Some(progress) = progress else { return };
        let Progress::Waiting(pause) = progress else {
            continue;
        };
        let Step::Action { at, description } = &pause.step else {
            let _ = pause.reply.send(Decision::Cancel);
            continue;
        };
        let detail = format!(
            "Workflow action on {}\n{}\n{}",
            at.url, at.quote, description
        );
        if !reviewable(&detail) || !visible.active_scope(scope) {
            let _ = pause.reply.send(Decision::Cancel);
            continue;
        }
        let (reply, recv) = oneshot::channel();
        emit(
            events,
            Event::Outside(Permission {
                scope,
                run: pause.run,
                detail,
                who: None,
                can_allow: true,
                reply: Some(reply),
            }),
        );
        let mut answer = pause.reply;
        let choice = tokio::select! {
            biased;
            _ = cancel.changed() => break,
            _ = answer.closed() => None,
            v = tokio::time::timeout(Duration::from_secs(90),recv) => v.ok().and_then(Result::ok),
        };
        let allow = choice.as_ref().is_some_and(|c| c.allow) && visible.active_scope(scope);
        let sent = answer
            .send(if allow {
                Decision::AllowOnce
            } else {
                Decision::Cancel
            })
            .is_ok();
        if let Some(c) = choice {
            let _ = c.receipt.send(sent && allow == c.allow);
        }
    }
    run.stop();
    while run.events.recv().await.is_some() {}
}

enum Input {
    Stopped(Session),
    Command(Command),
    Reply(tokio::task::Id, (Option<Choice>, Option<String>)),
    Close,
}

async fn pump(
    mut sessions: Sessions,
    control: WorkspaceControl,
    listener: Arc<listener::Local>,
    visible: runs::Presentation,
    mut commands: mpsc::Receiver<Command>,
    events: async_channel::Sender<Event>,
    mut stop: watch::Receiver<bool>,
) -> bool {
    let mut replies = JoinSet::new();
    let mut pending = Vec::<(Session, agent::RequestId, tokio::task::AbortHandle)>::new();
    let mut clean = true;
    let mut stops = control.stops();
    loop {
        let input = async {
            tokio::select! {
                _ = stop.changed() => Input::Close,
                Ok(session) = stops.recv() => Input::Stopped(session),
                cmd = commands.recv() => cmd.map_or(Input::Close,Input::Command),
                Some(Ok((id,answer))) = replies.join_next_with_id(), if !replies.is_empty() => Input::Reply(id,answer),
            }
        };
        match sessions.next_or(input).await {
            Err(_) => {
                clean = false;
                break;
            }
            Ok(Err(Input::Close)) => break,
            Ok(Err(Input::Stopped(key))) => {
                let _ = sessions.stop(key).await;
                pending.retain(|(s, _, task)| {
                    if *s == key {
                        task.abort();
                    }
                    *s != key
                });
            }
            Ok(Err(Input::Command(Command::Grants(tx)))) => {
                if let Ok(grants) = control.grants() {
                    let list = sessions
                        .connected()
                        .into_iter()
                        .filter_map(|(session, client, pages)| {
                            let grant = grants
                                .iter()
                                .find(|g| g.client == client && g.space == session.scope.space)?;
                            Some(Granted {
                                id: session.run,
                                space: session.scope.space,
                                label: None,
                                client,
                                pages,
                                change: grant.change,
                                workflows: grant.workflows.clone(),
                                sites: grant.sites.clone(),
                            })
                        })
                        .chain(listener.grants())
                        .collect();
                    let _ = tx.send(list);
                }
            }
            Ok(Err(Input::Command(Command::Cut(client, space, reply)))) => {
                let _ = reply.send(sessions.cut(&client, space));
            }
            Ok(Err(Input::Command(Command::Assigned(job, tx)))) => {
                if let Err(Ok(key)) = tx.send(sessions.assigned(*job).await) {
                    let _ = sessions.stop(key).await;
                }
            }
            Ok(Err(Input::Command(Command::Reclaim(run, tx)))) => {
                let _ = tx.send(sessions.stop_run(run).await);
                pending.retain(|(s, _, task)| {
                    if s.run == run {
                        task.abort();
                        false
                    } else {
                        true
                    }
                });
            }
            Ok(Err(Input::Command(Command::Launch(launch, tx)))) => {
                let Launch {
                    scope,
                    spec,
                    words,
                    selected,
                    share_library,
                    access,
                } = *launch;
                if !visible.active_scope(scope) || selected.iter().any(|s| s.quote.is_some()) {
                    let _ = tx.send(Err(Error::Invalid));
                    continue;
                }
                let access = if let Some(a) = access {
                    let Some(issuer) = listener.issuer() else {
                        let _ = tx.send(Err(Error::Unavailable));
                        continue;
                    };
                    Some(Connection {
                        control: control.clone(),
                        issuer,
                        change: a.change,
                        pages: a.pages,
                        workflows: a.workflows,
                    })
                } else {
                    None
                };
                let result = sessions
                    .launch(scope, spec, words, selected, share_library, access)
                    .await;
                if let Err(Ok(key)) = tx.send(result) {
                    let _ = sessions.stop(key).await;
                }
            }
            Ok(Err(Input::Command(Command::Stop(key, tx)))) => {
                let _ = tx.send(sessions.stop(key).await);
                pending.retain(|(s, _, task)| {
                    if *s == key {
                        task.abort();
                        false
                    } else {
                        true
                    }
                });
            }
            Ok(Err(Input::Reply(id, (choice, once)))) => {
                if let Some(index) = pending.iter().position(|(_, _, task)| task.id() == id) {
                    let (key, request, _) = pending.swap_remove(index);
                    let allow = !*stop.borrow()
                        && choice.as_ref().is_some_and(|c| c.allow)
                        && sessions.can_approve(key).await
                        && visible.active_scope(key.scope)
                        && once.is_some();
                    let answer = if allow {
                        once.map_or(agent::Answer::Cancel, agent::Answer::Option)
                    } else {
                        agent::Answer::Cancel
                    };
                    let sent = sessions.answer(key, &request, answer).is_ok();
                    if let Some(c) = choice {
                        let _ = c.receipt.send(sent && allow == c.allow);
                    }
                    if !sent {
                        let _ = sessions.stop(key).await;
                    }
                }
            }
            Ok(Ok((key, event))) => {
                pending.retain(|(s, r, task)| {
                    if !sessions.pending(*s, r) {
                        task.abort();
                        false
                    } else {
                        true
                    }
                });
                if let SessionEvent::RequestOpened(request) = event {
                    if pending.len() >= 16 || !visible.active_scope(key.scope) {
                        let _ = sessions.answer(key, &request.id, agent::Answer::Cancel);
                        continue;
                    }
                    let (detail, once) = describe(&request);
                    let (reply, recv) = oneshot::channel();
                    emit(
                        &events,
                        Event::Outside(Permission {
                            scope: key.scope,
                            run: key.run,
                            detail,
                            who: None,
                            can_allow: once.is_some(),
                            reply: Some(reply),
                        }),
                    );
                    let task = replies.spawn(async move {
                        (
                            tokio::time::timeout(Duration::from_secs(90), recv)
                                .await
                                .ok()
                                .and_then(Result::ok),
                            once,
                        )
                    });
                    pending.push((key, request.id, task));
                }
            }
        }
    }
    replies.shutdown().await;
    sessions.shutdown().await.is_ok() && clean
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn permission_requires_a_unique_once_option_and_reviewable_input() {
        let mut request = agent::Request {
            id: agent::RequestId("1".into()),
            item: None,
            kind: agent::RequestKind::Permission {
                summary: "Read the selected file".into(),
            },
            options: vec![agent::RequestOption {
                native: "yes".into(),
                label: "Allow".into(),
                kind: agent::OptionKind::AllowAlways,
            }],
        };
        assert_eq!(describe(&request).1, None);
        request.options[0].kind = agent::OptionKind::AllowOnce;
        assert_eq!(describe(&request).1.as_deref(), Some("yes"));
        request.options.push(request.options[0].clone());
        assert_eq!(describe(&request).1, None);
        request.options[1].native = "another".into();
        assert_eq!(describe(&request).1, None);
        request.options.pop();
        request.kind = agent::RequestKind::Permission {
            summary: "Allow\u{202e}hidden".into(),
        };
        assert_eq!(describe(&request).1, None);
    }
}
