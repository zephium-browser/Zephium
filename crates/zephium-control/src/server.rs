//! The one door for other programs on this computer.
use crate::{
    auth::Token,
    catalog::Name,
    files::ControlFiles,
    limits::Capacity,
    ports::*,
    registry::Registry,
    transport::{BoxStream, Discovery, Listener, RegularProfile},
    wire::{self, *},
};
use futures_util::{stream::FuturesUnordered, StreamExt};
use serde_json::{json, Value};
use std::{collections::HashMap, future::Future, io, sync::Arc, time::Duration};
use tokio::{
    io::{AsyncWrite, BufReader},
    sync::{mpsc, oneshot, watch, Semaphore},
    time::{timeout, Instant},
};
const HELLO: Duration = Duration::from_secs(5);
const DECISION: Duration = Duration::from_secs(120);
const IDLE: Duration = Duration::from_secs(600);

pub struct Server {
    registry: Arc<Registry>,
    host: Arc<dyn ActionHost>,
    pairing: Arc<dyn Pairing>,
    files: ControlFiles,
    capacity: Capacity,
    connections: Semaphore,
    pair_gate: Semaphore,
}
fn welcome(c: &Caller) -> Welcome {
    Welcome {
        client: c.client.clone(),
        profile: c.profile.clone(),
        work: c.work,
    }
}
impl Server {
    pub fn new(
        registry: Arc<Registry>,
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
    /// Dropping this run ends all its clients. The owner can keep the bound
    /// listener while changing which clients are allowed on the next run.
    pub async fn run(
        &self,
        listener: &mut Listener,
        app_version: String,
        mut profiles: watch::Receiver<Vec<RegularProfile>>,
        shutdown: impl Future<Output = ()>,
        ready: impl FnOnce(&ControlFiles) -> io::Result<()>,
    ) -> io::Result<()> {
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
            (None, Some(pair)) => self.pair(h.client.kind, pair, h.profile, pid).await,
            _ => Err(Error::Unauthorized),
        }
    }
    async fn pair(
        &self,
        kind: ClientKind,
        pair: Pair,
        profile: Option<String>,
        pid: u32,
    ) -> Result<Access, Error> {
        if kind == ClientKind::Session
            || pair.name.trim() != pair.name
            || pair.name.is_empty()
            || pair.name.chars().count() > 40
            || crate::reply::line(&pair.name, 40) != pair.name
        {
            return Err(Error::say(
                "Zephium can't show that name to the person. Use a short plain one.",
            ));
        }
        let _pair = self.pair_gate.try_acquire().map_err(|_| Error::Busy)?;
        let key = |profile: &str| ControlFiles::peer_key(kind, &pair.name, profile, pid);
        self.capacity.pair(&key(""))?;
        let profile = profile
            .as_deref()
            .map(|id| self.registry.profile(id))
            .transpose()?;
        let id = ulid::Ulid::new().to_string();
        let approval = match timeout(
            DECISION,
            self.pairing.decide(pid, &id, &pair, profile.as_ref()),
        )
        .await
        {
            Err(_) => return Err(Error::Unanswered),
            Ok(Err(Error::Declined)) => {
                self.capacity.denied(key(""));
                return Err(Error::Declined);
            }
            Ok(r) => r?,
        };
        let register = || {
            if profile.is_some_and(|p| p.id != approval.profile.id) {
                return Err(Error::Bound);
            }
            let token = Token::generate()?;
            let caller = Caller {
                client: id.clone(),
                profile: self.registry.profile(&approval.profile.id)?,
                kind,
                label: pair.name.clone(),
                space: Some(approval.space),
                work: approval.work,
                session: None,
            };
            let access = self.registry.register(caller, token.digest())?;
            match self
                .files
                .write_token(key(&approval.profile.id), &id, &token)
            {
                Ok(old) => {
                    if let Some(old) = &old {
                        self.registry.revoke(old);
                    }
                    Ok((access, old))
                }
                Err(e) => {
                    self.registry.revoke(&id);
                    Err(e)
                }
            }
        };
        let result = register();
        let replaced = result.as_ref().ok().and_then(|(_, old)| old.as_deref());
        self.pairing.finished(&id, result.is_ok(), replaced);
        result.map(|(access, _)| access)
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
        if write(&mut writer, &reply(id, Ok(json!(welcome(&caller)))))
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
                        let hello = live.filter(|_| !revoked).map(|c| welcome(&c));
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
                        if jobs.len() >= 8 {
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
    async fn dispatch(&self, access: Access, req: Request) -> Result<Value, Error> {
        let c = current(&access)?;
        let call: Call = match (req.method.as_str(), decode(req.params)) {
            ("call", Ok(call)) => call,
            _ => {
                self.capacity.rate(&c.client, None)?;
                return Err(Error::Invalid);
            }
        };
        let name = call.action;
        let mut audit = PendingAudit {
            registry: &self.registry,
            client: &c.client,
            name,
            start: Instant::now(),
            outcome: Err("cancelled"),
        };
        let result = async {
            self.capacity.rate(&c.client, Some(name))?;
            name.admit(&c)?;
            self.execute(access, name.parse(call.params)?).await
        }
        .await;
        audit.outcome = result.as_ref().map(|_| ()).map_err(Error::code);
        result
    }
    async fn execute(
        &self,
        mut access: Access,
        action: crate::catalog::Action,
    ) -> Result<Value, Error> {
        struct Withdraw(Execution);
        impl Drop for Withdraw {
            fn drop(&mut self) {
                self.0.withdraw();
            }
        }
        let name = action.name();
        let execution = Withdraw(Execution::new(name, access.clone()));
        let lost = |live: &Option<Caller>| live.as_ref().is_none_or(|c| name.admit(c).is_err());
        let run = self.host.execute(execution.0.clone(), action);
        let reply = tokio::select! {
            biased;
            _ = access.wait_for(lost) => None,
            reply = run => Some(reply),
        };
        // Rights taken back while the answer was on its way: it stays here.
        match reply {
            Some(reply) if !lost(&access.borrow()) => Ok(json!(reply?)),
            _ => Err(current(&access).err().unwrap_or(Error::Scope)),
        }
    }
}
fn current(access: &Access) -> Result<Caller, Error> {
    access.borrow().clone().ok_or(Error::Unauthorized)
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
    registry: &'a Registry,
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
