use crate::{
    catalog::Name,
    files::ControlFiles,
    ports::{ClientKind, Event},
    transport::{self, BoxStream, Identity},
    wire::*,
};
use futures_util::future::{poll_fn, BoxFuture};
use serde_json::{json, Value};
use std::{collections::HashMap, fmt, io, path::PathBuf, sync::Arc, task::Poll, time::Duration};
use tokio::{
    io::BufReader,
    sync::{broadcast, mpsc, oneshot, watch},
    time::timeout,
};

#[derive(Debug)]
pub enum ConnectError {
    NotRunning,
    Untrusted,
    Control(Error),
}
impl fmt::Display for ConnectError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotRunning => f.write_str("Zephium isn't running. `zephium open` starts it."),
            Self::Untrusted => f.write_str("Something else is listening where Zephium should be."),
            Self::Control(e) => e.fmt(f),
        }
    }
}
impl std::error::Error for ConnectError {}
impl From<io::Error> for ConnectError {
    fn from(e: io::Error) -> Self {
        match e.kind() {
            io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused => Self::NotRunning,
            io::ErrorKind::WouldBlock => Self::Control(Error::Busy),
            _ => Self::Untrusted,
        }
    }
}
impl From<Error> for ConnectError {
    fn from(e: Error) -> Self {
        Self::Control(e)
    }
}
pub struct ConnectOptions {
    pub identity: Identity,
    pub profile: Option<String>,
    pub grant: Option<PathBuf>,
    pub client: ClientInfo,
}
type Answer = oneshot::Sender<Result<Value, Error>>;
struct Pending {
    method: &'static str,
    params: Value,
    reply: Answer,
}
#[derive(Clone)]
pub struct Client {
    requests: mpsc::Sender<Pending>,
    access: watch::Receiver<Option<HelloResult>>,
    events: broadcast::WeakSender<Event>,
    reconnect: Option<Arc<Reconnect>>,
}
pub(crate) type OpenStream =
    Arc<dyn Fn() -> BoxFuture<'static, Result<BoxStream, ConnectError>> + Send + Sync>;
struct Reconnect {
    open: OpenStream,
    token: crate::auth::Token,
    info: ClientInfo,
    profile: String,
    client: String,
}
impl Client {
    pub async fn connect(opts: ConnectOptions) -> Result<Self, ConnectError> {
        Self::connect_with_pairing(opts, || {}).await
    }
    pub async fn connect_with_pairing(
        opts: ConnectOptions,
        on_pairing: impl FnOnce(),
    ) -> Result<Self, ConnectError> {
        let files = ControlFiles::open(opts.identity.control_dir()?, false)?;
        let discovery = files.discovery()?;
        if discovery.protocol != PROTOCOL {
            return Err(Error::Upgrade.into());
        }
        let identity = opts.identity;
        let open: OpenStream = Arc::new({
            let files = files.clone();
            let identity = identity.clone();
            move || {
                let identity = identity.clone();
                let d = files.discovery();
                Box::pin(async move { Ok(transport::connect(identity, &d?).await?) })
            }
        });
        let stream = transport::connect(identity, &discovery).await?;
        let grant = opts
            .grant
            .or_else(|| std::env::var_os("ZEPHIUM_GRANT").map(Into::into));
        let mut expected_profile = None;
        let paired_file = grant.is_none();
        let token = if let Some(path) = grant {
            Some(files.read_grant(&path)?.token)
        } else {
            let profile = if let Some(key) = opts.profile.as_deref() {
                let mut matches = discovery
                    .profiles
                    .iter()
                    .filter(|p| p.id == key || p.name == key);
                let first = matches.next().ok_or(Error::NotFound)?;
                if matches.next().is_some() {
                    return Err(Error::Ambiguous {
                        candidates: discovery
                            .profiles
                            .iter()
                            .filter(|p| p.id == key || p.name == key)
                            .map(|p| p.id.clone())
                            .collect(),
                    }
                    .into());
                }
                first
            } else {
                discovery
                    .profiles
                    .iter()
                    .find(|p| p.default)
                    .ok_or(Error::ProfileClosed)?
            };
            expected_profile = Some(profile.id.clone());
            files.paired_token(&ControlFiles::key(
                (opts.client.kind == ClientKind::Mcp).then_some(opts.client.name.as_str()),
                &profile.id,
            ))?
        };
        let mut notify = Some(on_pairing);
        let mut pair = || {
            if let Some(notify) = notify.take() {
                notify();
            }
            Ok::<_, Error>(Pair {
                kind: match opts.client.kind {
                    ClientKind::Cli => PairKind::Cli,
                    ClientKind::Mcp => PairKind::Mcp,
                    ClientKind::Session => return Err(Error::Unauthorized),
                },
                name: opts.client.name.clone(),
            })
        };
        let hello = |token, pair| Hello {
            protocol: PROTOCOL,
            client: opts.client.clone(),
            profile: expected_profile.clone(),
            token,
            pair,
        };
        let first = hello(
            token.clone(),
            if token.is_none() { Some(pair()?) } else { None },
        );
        let (mut client, credential) = match Self::handshake(stream, first).await {
            Err(Error::Unauthorized) if paired_file && token.is_some() => (
                Self::handshake(open().await?, hello(None, Some(pair()?))).await?,
                None,
            ),
            result => (result?, token),
        };
        let access = client.access.borrow().clone().ok_or(Error::Unavailable)?;
        if expected_profile.is_some_and(|p| p != access.profile.id) {
            return Err(Error::Bound.into());
        }
        let token = match credential {
            Some(token) => token,
            None => files
                .token_by_id(&access.client)?
                .ok_or(Error::Unauthorized)?,
        };
        client.set_reconnect(open, token, opts.client, &access);
        Ok(client)
    }
    pub(crate) fn set_reconnect(
        &mut self,
        open: OpenStream,
        token: crate::auth::Token,
        info: ClientInfo,
        access: &HelloResult,
    ) {
        self.reconnect = Some(Arc::new(Reconnect {
            open,
            token,
            info,
            profile: access.profile.id.clone(),
            client: access.client.clone(),
        }));
    }
    pub(crate) async fn reconnect(&self) -> Result<Client, Error> {
        let r = self.reconnect.as_ref().ok_or(Error::Unavailable)?;
        let stream = (r.open)().await.map_err(|e| match e {
            ConnectError::Control(reason) => reason,
            _ => Error::Unavailable,
        })?;
        let mut client = Self::handshake(
            stream,
            Hello {
                protocol: PROTOCOL,
                client: r.info.clone(),
                profile: Some(r.profile.clone()),
                token: Some(r.token.clone()),
                pair: None,
            },
        )
        .await?;
        if !client
            .access
            .borrow()
            .as_ref()
            .is_some_and(|h| h.client == r.client && h.profile.id == r.profile)
        {
            return Err(Error::Unauthorized);
        }
        client.reconnect = self.reconnect.clone();
        Ok(client)
    }
    pub(crate) async fn handshake(stream: BoxStream, hello: Hello) -> Result<Self, Error> {
        let (r, mut w) = tokio::io::split(stream);
        let mut lines = Lines::new(BufReader::new(r), RESPONSE_BYTES);
        let wait = if hello.pair.is_some() { 125 } else { 5 };
        let first = timeout(Duration::from_secs(wait), async {
            send(
                &mut w,
                &json!({"jsonrpc":"2.0","id":1,"method":"hello","params":hello}),
                REQUEST_BYTES,
            )
            .await?;
            let msg = lines.next::<Value>().await?.ok_or(Error::Unavailable)?;
            if msg["id"] != 1 || msg["jsonrpc"] != "2.0" {
                return Err(Error::Invalid);
            }
            decode::<HelloResult>(response(msg)?)
        })
        .await
        .map_err(|_| Error::Unavailable)??;
        let (send_requests, mut requests) = mpsc::channel::<Pending>(8);
        let (access_tx, access) = watch::channel(Some(first));
        let (output, _) = broadcast::channel(32);
        let events = output.downgrade();
        tokio::spawn(async move {
            struct LiveAccess(watch::Sender<Option<HelloResult>>);
            impl Drop for LiveAccess {
                fn drop(&mut self) {
                    self.0.send_replace(None);
                }
            }
            let live = LiveAccess(access_tx);
            let mut pending = HashMap::<u64, (Answer, bool)>::new();
            let mut id = 1u64;
            loop {
                tokio::select! {
                    cancelled = poll_fn(|cx| {
                        for (id,(reply,sent)) in &mut pending {
                            if !*sent && reply.poll_closed(cx).is_ready() {
                                *sent = true;
                                return Poll::Ready(*id);
                            }
                        }
                        Poll::Pending
                    }) => {
                        let packet = json!({"jsonrpc":"2.0","method":"cancel","params":{"id":cancelled}});
                        if !matches!(timeout(Duration::from_secs(5), send(&mut w,&packet,REQUEST_BYTES)).await, Ok(Ok(()))) { break; }
                    }
                    cmd = requests.recv() => {
                        let Some(cmd) = cmd else { break; };
                        if cmd.reply.is_closed() { continue; }
                        if pending.len() >= 8 {
                            let _ = cmd.reply.send(Err(Error::Busy));
                            continue;
                        }
                        let Some(next) = id.checked_add(1) else { break; };
                        id = next;
                        let packet = json!({"jsonrpc":"2.0","id":id,"method":cmd.method,"params":cmd.params});
                        match timeout(Duration::from_secs(5), send(&mut w, &packet, REQUEST_BYTES)).await {
                            Ok(Ok(())) => { pending.insert(id, (cmd.reply,false)); }
                            Ok(Err(Error::TooLarge)) => { let _ = cmd.reply.send(Err(Error::TooLarge)); }
                            _ => break,
                        }
                    }
                    message = lines.next::<Value>() => {
                        let Ok(Some(mut v)) = message else { break; };
                        if v["jsonrpc"] != "2.0" { break; }
                        match v.get("method").and_then(Value::as_str) {
                            Some("event") => {
                                let Ok(event) = decode(v["params"].take()) else { break; };
                                let _ = output.send(event);
                            }
                            Some("access") => {
                                let Ok(next) = decode(v["params"].take()) else { break; };
                                live.0.send_replace(next);
                            }
                            None => {
                                let Some((ch,_)) = v["id"].as_u64().and_then(|id| pending.remove(&id)) else { break; };
                                let result = response(v);
                                let revoked = matches!(result, Err(Error::Unauthorized));
                                let _ = ch.send(result);
                                if revoked { break; }
                            }
                            _ => break,
                        }
                    }
                }
            }
        });
        Ok(Self {
            requests: send_requests,
            access,
            events,
            reconnect: None,
        })
    }
    pub fn access(&self) -> watch::Receiver<Option<HelloResult>> {
        self.access.clone()
    }
    pub async fn call(&self, action: Name, params: Value) -> Result<Value, Error> {
        self.request("call", json!({"action":action,"params":params}))
            .await
    }
    pub async fn subscribe(&self, topics: &[Topic]) -> Result<broadcast::Receiver<Event>, Error> {
        let events = self.events.upgrade().ok_or(Error::Unavailable)?.subscribe();
        self.request("subscribe", json!({"topics":topics})).await?;
        Ok(events)
    }
    pub(crate) async fn permission(&self, params: Value) -> Result<Value, Error> {
        self.request("permission", params).await
    }
    async fn request(&self, method: &'static str, params: Value) -> Result<Value, Error> {
        let (reply, rx) = oneshot::channel();
        self.requests
            .try_send(Pending {
                method,
                params,
                reply,
            })
            .map_err(|e| match e {
                mpsc::error::TrySendError::Full(_) => Error::Busy,
                _ => Error::Unavailable,
            })?;
        rx.await.unwrap_or(Err(Error::Unavailable))
    }
}
fn response(mut v: Value) -> Result<Value, Error> {
    match (v.get("result").is_some(), v.get("error").is_some()) {
        (true, false) => Ok(v["result"].take()),
        (false, true) => {
            let reason: Error = decode(v["error"]["data"].take())?;
            if reason == Error::Bound && v["error"]["message"] == Error::TaskDone.message() {
                Err(Error::TaskDone)
            } else {
                Err(reason)
            }
        }
        _ => Err(Error::Invalid),
    }
}
