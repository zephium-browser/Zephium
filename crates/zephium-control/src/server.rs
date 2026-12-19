use crate::{
    auth::Token,
    catalog::{Action, Class, Name},
    files::ControlFiles,
    limits::Capacity,
    ports::*,
    transport::{BoxStream, Discovery, Identity, Listener, RegularProfile},
    wire::{self, *},
    Scope,
};
use futures_util::{stream::FuturesUnordered, StreamExt};
use serde_json::{json, Value};
use std::future::Future;
use std::{collections::HashMap, io, sync::Arc, time::Duration};
use tokio::{
    io::{AsyncWrite, BufReader},
    sync::{mpsc, oneshot, watch, Semaphore},
    time::{timeout, Instant},
};
const HELLO: Duration = Duration::from_secs(5);
const DECISION: Duration = Duration::from_secs(120);
const IDLE: Duration = Duration::from_secs(600);

pub struct Server {
    registry: Arc<dyn ClientRegistry>,
    host: Arc<dyn ActionHost>,
    pairing: Arc<dyn Pairing>,
    files: ControlFiles,
    capacity: Capacity,
    connections: Semaphore,
    pair_gate: Semaphore,
}
impl Server {
    fn hello(&self, caller: &Caller) -> HelloResult {
        HelloResult {
            workspace: self.host.workspace_catalog(),
            ..caller.hello()
        }
    }
    pub fn new(
        registry: Arc<dyn ClientRegistry>,
        host: Arc<dyn ActionHost>,
        pairing: Arc<dyn Pairing>,
        files: ControlFiles,
    ) -> Self {
        Self {
            registry,
            host,
            pairing,
            files,
            capacity: Default::default(),
            connections: Semaphore::new(32),
            pair_gate: Semaphore::new(1),
        }
    }
    pub async fn run(
        &self,
        id: Identity,
        app_version: String,
        profiles: watch::Receiver<Vec<RegularProfile>>,
        shutdown: impl Future<Output = ()>,
    ) -> io::Result<()> {
        self.run_with(id, app_version, profiles, shutdown, |_| Ok(()))
            .await
    }
    /// Only the owner of the endpoint may initialize session credentials.
    pub async fn run_with(
        &self,
        id: Identity,
        app_version: String,
        mut profiles: watch::Receiver<Vec<RegularProfile>>,
        shutdown: impl Future<Output = ()>,
        ready: impl FnOnce(&ControlFiles) -> io::Result<()>,
    ) -> io::Result<()> {
        let mut listener = Listener::bind(id).await?;
        ready(&self.files)?;
        let mut d = Discovery {
            protocol: PROTOCOL,
            endpoint: listener.endpoint().into(),
            pid: std::process::id(),
            exe: std::env::current_exe()?.canonicalize()?,
            app_version,
            profiles: profiles.borrow_and_update().clone(),
        };
        self.files.publish(&d)?;
        struct Published<'a>(&'a ControlFiles);
        impl Drop for Published<'_> {
            fn drop(&mut self) {
                self.0.unpublish()
            }
        }
        let _published = Published(&self.files);
        let mut clients = FuturesUnordered::new();
        let mut track_profiles = true;
        tokio::pin!(shutdown);
        loop {
            tokio::select! {
                _=&mut shutdown=>return Ok(()),
                update = profiles.changed(), if track_profiles => {
                    track_profiles = update.is_ok();
                    if track_profiles {
                        d.profiles = profiles.borrow_and_update().clone();
                        self.files.publish(&d)?;
                    }
                }
                Some(_) = clients.next(), if !clients.is_empty() => {},
                result = listener.accept() => match result {
                    Ok((stream, pid)) => if let Some(client) = self.admit(stream, pid) { clients.push(client); },
                    Err(e) if matches!(e.kind(),io::ErrorKind::PermissionDenied|io::ErrorKind::ConnectionReset|io::ErrorKind::ConnectionAborted)=>{},
                    Err(e)=>return Err(e)
                }
            }
        }
    }
    pub(crate) fn admit(
        &self,
        stream: BoxStream,
        pid: u32,
    ) -> Option<impl Future<Output = ()> + '_> {
        let permit = self.connections.try_acquire().ok()?;
        Some(async move {
            let _permit = permit;
            self.connection(stream, pid).await;
        })
    }
    pub fn revoke(&self, id: &str, kind: ClientKind) -> Result<(), Error> {
        self.registry.revoke(id)?;
        self.remove_credential(id, kind)
    }
    fn remove_credential(&self, id: &str, kind: ClientKind) -> Result<(), Error> {
        if kind == ClientKind::Session {
            self.files.delete_grant(id)
        } else {
            self.files.delete_token(id)
        }
    }
    async fn authenticate(&self, h: Hello, pid: u32) -> Result<Access, Error> {
        if h.protocol != PROTOCOL {
            return Err(Error::Upgrade);
        }
        if h.client.name.is_empty()
            || h.client.name.chars().count() > 80
            || h.client.version.len() > 64
        {
            return Err(Error::Invalid);
        }
        if h.profile
            .as_ref()
            .is_some_and(|id| id.is_empty() || id.len() > 128)
        {
            return Err(Error::Invalid);
        }
        match (h.token, h.pair) {
            (Some(token), None) => {
                let digest = token.digest();
                let row = self.registry.authenticate(&digest)?;
                if !row.digest.matches(&digest) {
                    return Err(Error::Unauthorized);
                }
                if h.profile.is_some_and(|id| {
                    row.access
                        .borrow()
                        .as_ref()
                        .is_none_or(|c| c.profile.id != id)
                }) {
                    return Err(Error::Bound);
                }
                Ok(row.access)
            }
            (None, Some(pair)) => {
                let kind = match pair.kind {
                    PairKind::Cli => ClientKind::Cli,
                    PairKind::Mcp => ClientKind::Mcp,
                };
                if pair.name.trim().is_empty()
                    || pair.name.chars().count() > 40
                    || pair.name.chars().any(char::is_control)
                    || kind != h.client.kind
                {
                    return Err(Error::Invalid);
                }
                let _pair = self.pair_gate.try_acquire().map_err(|_| Error::Busy)?;
                let key = match kind {
                    ClientKind::Cli => "cli".into(),
                    _ => format!("mcp:{}", pair.name),
                };
                self.capacity.pair(&key)?;
                let profile = h
                    .profile
                    .as_deref()
                    .map(|id| self.registry.regular_profile(id))
                    .transpose()?;
                let id = ulid::Ulid::new().to_string();
                let approval = match timeout(
                    DECISION,
                    self.pairing.decide(pid, &id, &pair, profile.as_ref()),
                )
                .await
                {
                    Err(_) => return Err(Error::ConfirmTimeout),
                    Ok(Err(Error::ConfirmDeclined)) => {
                        self.capacity.denied(key);
                        return Err(Error::ConfirmDeclined);
                    }
                    Ok(r) => r?,
                };
                let register = || {
                    if profile.is_some_and(|p| p.id != approval.profile.id) {
                        return Err(Error::Bound);
                    }
                    let approved_profile = self.registry.regular_profile(&approval.profile.id)?;
                    let token = Token::generate()?;
                    let key = ControlFiles::key(
                        (kind == ClientKind::Mcp).then_some(pair.name.as_str()),
                        &approval.profile.id,
                    );
                    let caller = Caller {
                        client: id.clone(),
                        profile: approved_profile,
                        kind,
                        label: pair.name,
                        scopes: approval.scopes,
                        permission_tool: false,
                        task: None,
                        session: None,
                        space: None,
                    };
                    let access = self.registry.register(caller, token.digest())?;
                    if let Err(e) = self
                        .files
                        .write_token(self.registry.as_ref(), key, &id, &token)
                    {
                        self.registry.revoke(&id)?;
                        return Err(e);
                    }
                    Ok(access)
                };
                let result = register();
                self.pairing.finished(&id, result.is_ok());
                result
            }
            _ => Err(Error::Unauthorized),
        }
    }
    pub(crate) async fn connection(&self, stream: BoxStream, pid: u32) {
        let (r, mut writer) = tokio::io::split(stream);
        let mut lines = Lines::new(BufReader::new(r), REQUEST_BYTES);
        let first = match timeout(HELLO, lines.next::<Request>()).await {
            Ok(Ok(Some(req))) => req,
            Ok(Ok(None)) => return,
            other => {
                let error = match other {
                    Ok(Err(e)) => e,
                    _ => Error::Unauthorized,
                };
                refuse(&mut writer, lines, None, error).await;
                return;
            }
        };
        let id = first.id;
        let admission = async {
            if first.method != "hello" {
                return Err(Error::Unauthorized);
            }
            let h: Hello = decode(first.params)?;
            let access = self.authenticate(h, pid).await?;
            let caller = current(&access)?;
            let permit = self.capacity.connect(&caller.client)?;
            Ok((access, caller, permit))
        };
        let result = tokio::select! {biased; r=admission=>r,_=lines.next::<Value>()=>return};
        let (mut access, caller, _permit) = match result {
            Ok(x) => x,
            Err(e) => {
                refuse(&mut writer, lines, Some(id), e).await;
                return;
            }
        };
        if write(&mut writer, &reply(id, Ok(json!(self.hello(&caller)))))
            .await
            .is_err()
        {
            return;
        }
        let (tx, mut requests) = mpsc::channel(16);
        let (terminal_error, mut failure) = oneshot::channel();
        let read = async {
            let error = loop {
                match lines.next::<Incoming>().await {
                    Ok(Some(req)) => {
                        if tx.try_send(req).is_err() {
                            break Error::Busy;
                        }
                    }
                    Ok(None) => return,
                    Err(e) => break e,
                }
            };
            // Finish any partial response before sending the terminal refusal.
            let _ = terminal_error.send(error);
            std::future::pending().await
        };
        let serve = async {
            let mut jobs = FuturesUnordered::new();
            let mut ids = HashMap::<u64, Option<oneshot::Sender<()>>>::new();
            let mut events: Option<tokio::sync::broadcast::Receiver<ProfileEvent>> = None;
            let mut topics = Vec::new();
            let mut deadline = Instant::now() + IDLE;
            let mut revoked = false;
            loop {
                let message = tokio::select! {
                    biased;
                    Ok(error) = &mut failure => return Some((None,error)),
                    _ = tokio::time::sleep_until(deadline) => return None,
                    change = access.changed(), if !revoked => {
                        let live = access.borrow_and_update().clone();
                        revoked = change.is_err() || live.is_none();
                        events = None;
                        let hello = live.filter(|_| !revoked).map(|c| {
                            if !topics.is_empty() { events = Some(self.host.events(&c)); }
                            self.hello(&c)
                        });
                        json!({"jsonrpc":"2.0","method":"access","params":hello})
                    }
                    Some(packet) = requests.recv() => {
                        let req = match packet {
                            Incoming::Request(req) => req,
                            Incoming::Cancel(cancel) => {
                                if let Some(signal) = ids.get_mut(&cancel.params.id).and_then(Option::take) {
                                    let _ = signal.send(());
                                }
                                continue;
                            }
                        };
                        deadline = Instant::now() + IDLE;
                        let id = req.id;
                        let caller = current(&access);
                        if revoked || caller.is_err() {
                            return Some((Some(id), Error::Unauthorized));
                        }
                        if ids.contains_key(&id) {
                            return Some((Some(id), Error::Invalid));
                        }
                        if req.method == "subscribe" {
                            let c = caller.unwrap();
                            let result = self.subscription(&c, req.params).map(|selected| {
                                topics = selected;
                                events = (!topics.is_empty()).then(|| self.host.events(&c));
                                json!({"ok":true})
                            });
                            reply(id, result)
                        } else if jobs.len() >= 8 {
                            Error::Busy.reply(Some(id))
                        } else {
                            let (cancel, cancelled) = oneshot::channel();
                            ids.insert(id, Some(cancel));
                            let access = access.clone();
                            jobs.push(async move {
                                let result = tokio::select! {
                                    biased;
                                    _ = cancelled => Err(Error::Unavailable),
                                    result = self.dispatch(access, req) => result,
                                };
                                (id, result)
                            });
                            continue;
                        }
                    }
                    Some((id, result)) = jobs.next(), if !jobs.is_empty() => {
                        ids.remove(&id);
                        reply(id, result)
                    }
                    event = async { events.as_mut().unwrap().recv().await }, if events.is_some() => {
                        let Ok(event) = event else { return None; };
                        if !topics.contains(&event.event.topic) || !event_allowed(&access, &event) { continue; }
                        json!({"jsonrpc":"2.0","method":"event","params":event.event})
                    }
                };
                if write(&mut writer, &message).await.is_err() {
                    return None;
                }
            }
        };
        let terminal = tokio::select! { biased; _ = read => None, reason = serve => reason };
        if let Some((id, reason)) = terminal {
            refuse(&mut writer, lines, id, reason).await;
        }
    }
    fn subscription(&self, caller: &Caller, params: Value) -> Result<Vec<Topic>, Error> {
        self.capacity.rate(&caller.client, None)?;
        if self.host.workspace_catalog() {
            return Err(Error::Scope);
        }
        let sub: Subscribe = decode(params)?;
        if sub.topics.len() > 3 {
            return Err(Error::Invalid);
        }
        if !sub.topics.iter().all(|t| topic_visible(caller, *t)) {
            return Err(Error::Scope);
        }
        Ok(sub.topics)
    }
    async fn dispatch(&self, access: Access, req: Request) -> Result<Value, Error> {
        let c = current(&access)?;
        if req.method == "permission" {
            self.capacity.rate(&c.client, None)?;
            if !c.permission_tool || c.kind != ClientKind::Session {
                return Err(Error::Scope);
            }
            let mut changes = access.clone();
            let result = tokio::select! {
                biased;
                _ = changes.wait_for(|v| v.as_ref().is_none_or(|c| c.kind != ClientKind::Session || !c.permission_tool)) => return Err(current(&access).err().unwrap_or(Error::Scope)),
                r = self.host.permission(&c.client, decode(req.params)?) => r?,
            };
            return Ok(match result {
                PermissionAnswer::Allow { updated_input } => {
                    json!({"behavior":"allow","updatedInput":updated_input})
                }
                PermissionAnswer::Deny => {
                    json!({"behavior":"deny","message":"Declined in Zephium"})
                }
            });
        }
        if req.method != "call" {
            self.capacity.rate(&c.client, None)?;
            return Err(Error::Invalid);
        }
        let call: Call = match decode(req.params) {
            Ok(c) => c,
            Err(e) => {
                self.capacity.rate(&c.client, None)?;
                return Err(e);
            }
        };
        let name = call.action;
        let mut audit = PendingAudit {
            registry: self.registry.as_ref(),
            client: &c.client,
            name,
            start: Instant::now(),
            outcome: Err("Cancelled."),
        };
        let result = async {
            self.capacity.rate(&c.client, Some(name))?;
            if name != Name::Whoami && name.is_workspace() != self.host.workspace_catalog() {
                return Err(Error::Scope);
            }
            name.admit(c.kind, &c.scopes)?;
            let action = name.parse(call.params)?;
            match &action {
                Action::ClientsList(_) => {
                    let rows = self.registry.list(&c.profile.id)?;
                    current(&access)?;
                    return Ok(json!(rows));
                }
                Action::ClientsRevoke(p) => {
                    let row = self.registry.revoke_from_cli(&c.client, &p.client)?;
                    self.remove_credential(&row.id, row.kind)?;
                    return Ok(json!({"ok":true}));
                }
                _ => {}
            }
            let mut changes = access.clone();
            let original_task = Resolution::for_action(&c, name).task;
            let lost_access = changes.wait_for(|v| {
                v.as_ref().is_none_or(|v| {
                    name.admit(v.kind, &v.scopes).is_err()
                        || Resolution::for_action(v, name).task != original_task
                })
            });
            let target = tokio::select! {
                biased;
                _ = lost_access => return Err(current(&access).err().unwrap_or(Error::Scope)),
                target = self.prepare(&access, &c, &action) => target?,
            };
            let limit = action.result_limit();
            audit.outcome = Err(Error::Unavailable.message());
            let value = self.execute(access, action, target).await?;
            if let Some(limit) = limit {
                limit.check(&value)?;
            }
            name.validate_result(&value)?;
            Ok(value)
        }
        .await;
        audit.outcome = result.as_ref().map_err(Error::message).and_then(|value| {
            if name.is_browser() {
                browser_audit(value)
            } else {
                Ok(())
            }
        });
        result
    }
    async fn prepare(
        &self,
        access: &Access,
        caller: &Caller,
        action: &Action,
    ) -> Result<Target, Error> {
        let target = self.resolve(caller, action).await?;
        if action.requires_confirmation() {
            let _permit = self.capacity.confirm(&caller.client)?;
            timeout(DECISION, self.host.confirm(caller, action, &target))
                .await
                .map_err(|_| Error::ConfirmTimeout)??;
            if self.resolve(&current(access)?, action).await? != target {
                return Err(Error::Conflict);
            }
        }
        action.authorize(
            &current(access)?,
            target.task.as_deref(),
            target.session.as_deref(),
        )?;
        Ok(target)
    }
    async fn execute(
        &self,
        mut access: Access,
        action: Action,
        target: Target,
    ) -> Result<Value, Error> {
        struct Withdraw(Execution);
        impl Drop for Withdraw {
            fn drop(&mut self) {
                self.0.withdraw();
            }
        }
        let execution = Withdraw(Execution::new(access.clone()));
        let name = action.name();
        let task = target.task.clone();
        let loses_scope = |live: &Option<Caller>| {
            live.as_ref().is_none_or(|c| {
                !name
                    .scopes()
                    .iter()
                    .all(|s| c.scopes.allows(*s, task.as_deref()))
            })
        };
        let run = self.host.execute(execution.0.clone(), action, target);
        let settle = async {
            if name == Name::SearchWeb {
                timeout(Duration::from_secs(15), run)
                    .await
                    .map_err(|_| Error::Unavailable)?
            } else {
                run.await
            }
        };
        let result = tokio::select! {
            biased;
            _ = access.wait_for(loses_scope) => None,
            result = settle => Some(result),
        };
        if let Some(result) = result {
            let value = result?;
            if !loses_scope(&access.borrow()) {
                return Ok(value);
            }
        }
        if execution.0.withdraw() && name.class() != Class::Read {
            Err(Error::Unavailable)
        } else {
            Err(current(&access).err().unwrap_or(Error::Scope))
        }
    }
    async fn resolve(&self, c: &Caller, a: &Action) -> Result<Target, Error> {
        let target = self
            .host
            .resolve(Resolution::for_action(c, a.name()), a)
            .await?;
        a.authorize(c, target.task.as_deref(), target.session.as_deref())?;
        Ok(target)
    }
}
fn browser_audit(value: &Value) -> Result<(), &'static str> {
    let verdicts = value["action"].as_object().into_iter().chain(
        value["actions"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_object),
    );
    for action in verdicts {
        match action.get("verdict").and_then(Value::as_str) {
            Some("verified") => {}
            Some("blocked") => return Err("Blocked"),
            Some("not_dispatched") => return Err("Not dispatched"),
            _ => return Err("Effect unconfirmed"),
        }
    }
    Ok(())
}
fn current(access: &Access) -> Result<Caller, Error> {
    access.borrow().clone().ok_or(Error::Unauthorized)
}
fn topic_scope(t: Topic) -> Scope {
    match t {
        Topic::Tasks => Scope::TasksRead,
        Topic::Agents => Scope::AgentsRead,
        Topic::Needs => Scope::NeedsRead,
    }
}
fn topic_visible(c: &Caller, t: Topic) -> bool {
    c.scopes.iter().any(|(s, _)| s == topic_scope(t))
}
fn event_allowed(access: &watch::Receiver<Option<Caller>>, e: &ProfileEvent) -> bool {
    access.borrow().as_ref().is_some_and(|c| {
        c.profile.id == e.profile
            && c.scopes
                .allows(topic_scope(e.event.topic), e.event.task.as_deref())
    })
}
async fn write(w: &mut (impl AsyncWrite + Unpin), v: &Value) -> Result<(), Error> {
    timeout(HELLO, async {
        match wire::send(w, v, RESPONSE_BYTES).await {
            Err(Error::TooLarge) => {
                wire::send(w, &Error::TooLarge.reply(v["id"].as_u64()), RESPONSE_BYTES).await
            }
            r => r,
        }
    })
    .await
    .map_err(|_| Error::Unavailable)?
}

struct PendingAudit<'a> {
    registry: &'a dyn ClientRegistry,
    client: &'a str,
    name: Name,
    start: Instant,
    outcome: Result<(), &'static str>,
}
impl Drop for PendingAudit<'_> {
    fn drop(&mut self) {
        self.registry.audit(Audit {
            client: self.client,
            action: self.name,
            outcome: self.outcome,
            ms: self.start.elapsed().as_millis().min(u128::from(u32::MAX)) as u32,
        });
    }
}

async fn refuse<R: tokio::io::AsyncBufRead + Unpin>(
    w: &mut (impl AsyncWrite + Unpin),
    _lines: Lines<R>,
    id: Option<u64>,
    reason: Error,
) {
    let _sent = write(w, &reason.reply(id)).await;
    #[cfg(windows)]
    if _sent.is_ok() {
        // DisconnectNamedPipe discards unread bytes. The client closes after the terminal reply.
        let _ = timeout(HELLO, _lines.peer_closed()).await;
    }
}
