//! A duplex session belongs to one foreground window. Only typed tool requests
//! cross to the owner. Reconnecting never replays input, results or commands.
mod audio;
use crate::{Control, Fault, Stop};
use audio::Device;
pub use audio::{Audio, Link, SystemAudio};
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc,
};
use std::time::{Duration, Instant};
use tokio::{
    sync::{mpsc, watch},
    time::{sleep, timeout},
};
use tokio_tungstenite::{
    client_async_tls_with_config, connect_async_with_config,
    tungstenite::{client::IntoClientRequest, protocol::WebSocketConfig, Message},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    Network,
    Service,
    Daily,
    Credit,
    Account,
    Limit,
    Device(Fault),
    Protocol,
    Stopped,
}

#[derive(Clone, Copy, Deserialize, Serialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Search,
    Open,
    Result,
    Read,
    Note,
    Task,
    Arrange,
    Agent,
    Coding,
    Status,
    Find,
    Close,
    Answer,
    Save,
    Assign,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Submitted,
    Unavailable,
    Running,
    Finished,
    NeedsPermission,
    Stopped,
    Waiting,
}

fn declaration() -> serde_json::Value {
    let tools = [
        (Action::Find, "Reveal a card. Text is @number from the current view, exact name, this, left or right."),
        (Action::Close, "Close one open page card. Text as for find."),
        (Action::Answer, "Answer the displayed question. Text is the exact words the person spoke. Never infer consent."),
        (Action::Save, "Only when explicitly asked to keep our talk. Text is note or tasks; for tasks add one title per newline."),
        (Action::Assign, "Schedule work. Text is three lines: me, Zephium or named coding agent; local YYYY-MM-DD HH:MM or now; task title."),
        (Action::Search, "Show a search on the canvas. Text is the query including weather, time, movie or product as applicable."),
        (Action::Open, "Go to a site. Text is the public hostname or a card reference as for find."),
        (Action::Result, "Open a visible search result. Text is its one-based number as digits."),
        (Action::Read, "Ask about the front page or selection. Text is the question, optionally prefixed with @number and newline."),
        (Action::Note, "Make a note. Text is the note."),
        (Action::Task, "Add a task. Text is the title including any due date."),
        (Action::Arrange, "Place this card next to another. Text is the other card reference as for find, or these two to arrange the selected pair."),
        (Action::Agent, "Start the main agent for research, decisions or work. Text is the request."),
        (Action::Coding, "Start a specifically named coding agent. Text is its name, a newline and the task."),
        (Action::Status, "Check progress. Text is empty for the current run or the name of its agent.")
    ];
    let tools = tools.map(|(name, description)| json!({"name":name, "description":description}));
    json!({"type":"open", "tools":tools})
}

/// Ordered facts for one foreground session. Captions replace the current
/// speaker's draft. Only the final snapshot belongs in the conversation.
pub enum Event {
    Limits {
        seconds: u32,
        micros: u64,
        low: bool,
    },
    Interrupted,
    Caption {
        own: bool,
        words: String,
        complete: bool,
    },
    Waiting,
    Connecting,
    Hearing,
    Listening([f32; 5]),
    Thinking,
    Speaking,
    Muted,
    Call(Call),
    Usage(u64),
    Ended(Failure),
}
pub struct Call {
    pub action: Action,
    pub text: String,
    generation: u64,
    current: Arc<AtomicU64>,
    id: String,
    reply: mpsc::Sender<(u64, String, Status)>,
}
impl Call {
    pub fn current(&self) -> bool {
        self.current.load(Ordering::Acquire) == self.generation
    }
    pub fn finish(self, status: Status) {
        if self.current() {
            let _ = self.reply.try_send((self.generation, self.id, status));
        }
    }
}
/// Opens the connection to the service the way the rest of the app reaches it.
pub type Dial = fn(
    String,
    u16,
) -> std::pin::Pin<
    Box<dyn std::future::Future<Output = std::io::Result<tokio::net::TcpStream>> + Send>,
>;
pub struct Service {
    dial: Option<(Dial, String, u16)>,
    id: Option<tokio_tungstenite::tungstenite::http::HeaderValue>,
    url: String,
    authorization: tokio_tungstenite::tungstenite::http::HeaderValue,
}
impl Service {
    pub fn hosted(origin: &str, bearer: &str, id: &str) -> Result<Self, Failure> {
        let host = origin
            .trim_end_matches('/')
            .strip_prefix("https://")
            .ok_or(Failure::Service)?;
        if host.is_empty() || host.contains(['/', '?', '#', '@']) {
            return Err(Failure::Service);
        }
        let mut service = Self::new(format!("wss://{host}/v1/voice"), bearer)?;
        service.id = Some(id.parse().map_err(|_| Failure::Protocol)?);
        Ok(service)
    }
    /// Connects with `dial`, for a network that has a proxy. TLS still ends
    /// at the service.
    pub fn through(mut self, dial: Dial) -> Self {
        let address = self
            .url
            .parse::<tokio_tungstenite::tungstenite::http::Uri>();
        self.dial = address.ok().and_then(|uri| {
            let secure = uri.scheme_str() == Some("wss");
            let port = uri.port_u16().unwrap_or(if secure { 443 } else { 80 });
            Some((dial, uri.host()?.to_owned(), port))
        });
        self
    }
    pub fn local(port: u16, id: &str) -> Result<Self, Failure> {
        Self::new(format!("ws://127.0.0.1:{port}/v1/voice"), id)
    }
    fn new(url: String, bearer: &str) -> Result<Self, Failure> {
        let mut authorization = tokio_tungstenite::tungstenite::http::HeaderValue::from_str(
            &format!("Bearer {bearer}"),
        )
        .map_err(|_| Failure::Account)?;
        authorization.set_sensitive(true);
        Ok(Self {
            url,
            authorization,
            id: None,
            dial: None,
        })
    }
}
pub struct Session {
    view: mpsc::Sender<(u64, String)>,
    control: Arc<Control>,
    muted: watch::Sender<bool>,
    current: Arc<AtomicU64>,
    announce: mpsc::Sender<(u64, String)>,
    _worker: tokio::task::JoinHandle<()>,
    #[cfg(target_os = "macos")]
    _observers: Option<audio::Observers>,
}
impl Drop for Session {
    fn drop(&mut self) {
        self.current.fetch_add(1, Ordering::AcqRel);
        self.control.signal(Stop::Interrupt);
        self.muted.send_replace(true);
    }
}
impl Session {
    /// Read a short answer without making it part of the command history.
    pub fn announce(&self, text: String) {
        if !self.control.stopped() && !*self.muted.borrow() && text.len() <= 2048 {
            let _ = self
                .announce
                .try_send((self.current.load(Ordering::Acquire), text));
        }
    }
    pub fn mute(&self, on: bool) {
        self.current.fetch_add(1, Ordering::AcqRel);
        self.muted.send_replace(on);
    }
    pub fn describe(&self, view: String) {
        if view.len() <= 4096 {
            let _ = self
                .view
                .try_send((self.current.load(Ordering::Acquire), view));
        }
    }
    pub fn start(
        service: impl Future<Output = Result<Service, Failure>> + Send + 'static,
        control: Arc<Control>,
    ) -> (Self, mpsc::Receiver<Event>) {
        let result = Self::begin(service, control.clone(), Arc::new(SystemAudio));
        #[cfg(target_os = "macos")]
        let result = {
            let (mut s, events) = result;
            s._observers = Some(audio::Observers::new(control));
            (s, events)
        };
        result
    }
    pub fn with_audio(
        port: u16,
        session: String,
        control: Arc<Control>,
        audio: Arc<dyn Audio>,
    ) -> (Self, mpsc::Receiver<Event>) {
        Self::begin(
            async move { Service::local(port, &session) },
            control,
            audio,
        )
    }
    fn begin(
        service: impl Future<Output = Result<Service, Failure>> + Send + 'static,
        control: Arc<Control>,
        audio: Arc<dyn Audio>,
    ) -> (Self, mpsc::Receiver<Event>) {
        let (view, views) = mpsc::channel(2);
        let (announce, answers) = mpsc::channel(1);
        let (events, rx) = mpsc::channel(48);
        let (muted, mute) = watch::channel(false);
        let current = Arc::new(AtomicU64::new(0));
        let mut driver = Driver {
            views,
            audio,
            answers,
            control: control.clone(),
            events,
            mute,
            current: current.clone(),
        };
        let worker = tokio::spawn(async move {
            let end = match timeout(Duration::from_secs(20), service).await {
                Ok(Ok(service)) => driver.run(service).await,
                Ok(Err(reason)) => reason,
                Err(_) => Failure::Network,
            };
            driver.current.fetch_add(1, Ordering::AcqRel);
            let _ = driver.events.send(Event::Ended(end)).await;
        });
        (
            Self {
                view,
                control,
                muted,
                current,
                _worker: worker,
                #[cfg(target_os = "macos")]
                _observers: None,
                announce,
            },
            rx,
        )
    }
}
struct Driver {
    views: mpsc::Receiver<(u64, String)>,
    audio: Arc<dyn Audio>,
    answers: mpsc::Receiver<(u64, String)>,
    control: Arc<Control>,
    events: mpsc::Sender<Event>,
    mute: watch::Receiver<bool>,
    current: Arc<AtomicU64>,
}
#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Incoming {
    Ready,
    Limits {
        seconds: u32,
        micros: u64,
        low: bool,
    },
    Caption {
        own: bool,
        words: String,
        complete: bool,
    },
    Renewed,
    Interrupt,
    Thinking,
    Done,
    Usage {
        micros: u64,
    },
    Call {
        id: String,
        name: Action,
        text: String,
    },
}
type Socket =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;
async fn send(ws: &mut Socket, message: Message) -> Result<(), Failure> {
    timeout(Duration::from_secs(1), ws.send(message))
        .await
        .map_err(|_| Failure::Network)?
        .map_err(|_| Failure::Network)
}
fn wire(value: serde_json::Value) -> Message {
    Message::text(value.to_string())
}
impl Driver {
    fn emit(&self, event: Event) -> Result<(), Failure> {
        self.events.try_send(event).map_err(|_| Failure::Stopped)
    }
    async fn run(&mut self, session: Service) -> Failure {
        for attempt in 0..=2 {
            if self.control.stopped() {
                return Failure::Stopped;
            }
            if self.emit(Event::Connecting).is_err() {
                return Failure::Stopped;
            }
            if attempt > 0 {
                sleep(Duration::from_millis(300 * attempt)).await;
                if self.control.stopped() {
                    return Failure::Stopped;
                }
            }
            let error = self
                .connect(&session)
                .await
                .err()
                .unwrap_or(Failure::Stopped);
            self.current.fetch_add(1, Ordering::AcqRel);
            if error != Failure::Network {
                return error;
            }
        }
        Failure::Network
    }
    async fn connect(&mut self, session: &Service) -> Result<(), Failure> {
        let mut request = session
            .url
            .as_str()
            .into_client_request()
            .map_err(|_| Failure::Service)?;
        request
            .headers_mut()
            .insert("authorization", session.authorization.clone());
        if let Some(id) = &session.id {
            request.headers_mut().insert("x-zephium-voice", id.clone());
        }
        let config = WebSocketConfig::default()
            .max_message_size(Some(16384))
            .max_frame_size(Some(16384));
        let (mut ws, _) = timeout(Duration::from_secs(4), async {
            match &session.dial {
                Some((dial, host, port)) => {
                    let stream = dial(host.clone(), *port).await?;
                    client_async_tls_with_config(request, stream, Some(config), None).await
                }
                None => connect_async_with_config(request, Some(config), true).await,
            }
        })
        .await
        .map_err(|_| Failure::Network)?
        .map_err(|e| match e {
            tokio_tungstenite::tungstenite::Error::Http(r)
                if matches!(r.status().as_u16(), 401 | 403) =>
            {
                Failure::Account
            }
            tokio_tungstenite::tungstenite::Error::Http(r) => match r.status().as_u16() {
                402 | 429
                    if r.headers()
                        .get("x-zephium-limit")
                        .is_some_and(|v| v == "daily") =>
                {
                    Failure::Daily
                }
                402 => Failure::Credit,
                429 => Failure::Limit,
                404 | 426 | 501 | 503 => Failure::Service,
                _ => Failure::Network,
            },
            _ => Failure::Network,
        })?;
        if self.control.stopped() {
            return Err(Failure::Stopped);
        }
        send(&mut ws, wire(declaration())).await?;
        let result = self.exchange(&mut ws).await;
        let _ = timeout(Duration::from_millis(250), ws.close(None)).await;
        result
    }
    async fn exchange(&mut self, ws: &mut Socket) -> Result<(), Failure> {
        let (reply, mut results) = mpsc::channel(4);
        let mut device = Device::new(self.control.clone());
        let mut speech = audio::Speech::default();
        let mut local = None;
        let mut remote = false;
        let mut ready = false;
        let mut muted = false;
        let mut levels = [0.; 5];
        let mut listening = false;
        let mut speaking = false;
        let mut seen = std::collections::HashSet::new();
        let mut last = Instant::now();
        let mut renewed = Instant::now();
        let mut tick = tokio::time::interval(Duration::from_millis(100));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            if self.control.stopped() {
                return Err(Failure::Stopped);
            }
            enum Next {
                Tick,
                Mute,
                Result(u64, String, Status),
                Frame(Result<audio::Frame, Fault>),
                Wire(Message),
                Answer(u64, String),
                View(u64, String),
            }
            let next = tokio::select! {
                Some((epoch,view)) = self.views.recv(), if ready && !muted => Next::View(epoch,view),
                _ = tick.tick() => Next::Tick,
                _ = self.mute.changed(), if ready => Next::Mute,
                Some((generation,id,status)) = results.recv() => Next::Result(generation,id,status),
                Some((generation,text)) = self.answers.recv(), if ready && !muted && listening && !speaking => Next::Answer(generation,text),
                Some(frame) = device.input.recv(), if ready && !muted => Next::Frame(frame),
                msg = ws.next() => Next::Wire(msg.ok_or(Failure::Network)?.map_err(|_|Failure::Network)?),
            };
            if self.control.stopped() {
                return Err(Failure::Stopped);
            }
            match next {
                Next::View(epoch, view) => {
                    if epoch == self.current.load(Ordering::Acquire) {
                        send(ws, wire(json!({"type":"view","text":view}))).await?;
                    }
                }
                Next::Answer(generation, text) => {
                    if generation == self.current.load(Ordering::Acquire) {
                        send(ws, wire(json!({"type":"announce", "text":text}))).await?;
                    }
                }
                Next::Tick => {
                    if renewed.elapsed() > Duration::from_secs(if ready { 20 } else { 12 }) {
                        return Err(Failure::Network);
                    }
                    if ready && last.elapsed() > Duration::from_secs(10) {
                        send(ws, wire(json!({"type":"renew"}))).await?;
                        last = Instant::now();
                    }
                    if ready && !muted {
                        device.check()?;
                        if speaking && listening && device.empty() {
                            speaking = false;
                            self.emit(Event::Waiting)?;
                            self.emit(Event::Listening(levels))?;
                        }
                    }
                }
                Next::Mute => {
                    muted = *self.mute.borrow_and_update();
                    self.current.fetch_add(1, Ordering::AcqRel);
                    speech = audio::Speech::default();
                    local = None;
                    remote = false;
                    device.stop();
                    send(ws, wire(json!({"type":"mute", "on":muted}))).await?;
                    if muted {
                        self.emit(Event::Muted)?
                    } else {
                        device.start(self.audio.clone())?;
                        listening = true;
                        speaking = false;
                    }
                }
                Next::Result(generation, id, status) => {
                    if generation == self.current.load(Ordering::Acquire) {
                        send(ws, wire(json!({"type":"result", "id":id, "status":status}))).await?;
                    }
                }
                Next::Frame(frame) => {
                    let samples = frame.map_err(Failure::Device)?;
                    if *self.mute.borrow() || self.control.stopped() {
                        continue;
                    }
                    match speech.observe(samples.peak) {
                        Some(true) if local.is_none() && !remote => {
                            self.current.fetch_add(1, Ordering::AcqRel);
                            local = Some((device.interrupt(), Instant::now()));
                            if speaking {
                                self.emit(Event::Interrupted)?;
                            }
                            speaking = false;
                            listening = true;
                            self.emit(Event::Hearing)?;
                        }
                        Some(false) => {
                            listening = false;
                            self.emit(Event::Thinking)?;
                        }
                        // A pause within an utterance must not retarget a question.
                        Some(true) => listening = true,
                        _ => {}
                    }
                    if local.is_some_and(|(_, at)| at.elapsed() > Duration::from_secs(2))
                        && !speech.talking()
                    {
                        local = None;
                        listening = true;
                        self.emit(Event::Waiting)?;
                    }
                    if device.meter_due() && listening && !speaking {
                        levels.rotate_left(1);
                        levels[4] = samples.peak;
                        let _ = self.events.try_send(Event::Listening(levels));
                    }
                    send(ws, Message::binary(samples.bytes)).await?;
                }
                Next::Wire(message) => match message {
                    Message::Close(frame) => {
                        return Err(match frame.as_ref().map(|f| f.reason.as_str()) {
                            Some("daily") => Failure::Daily,
                            Some("limit") => Failure::Limit,
                            Some("account") => Failure::Account,
                            Some("invalid") => Failure::Protocol,
                            Some("closed") => Failure::Stopped,
                            _ => Failure::Network,
                        })
                    }
                    Message::Binary(bytes) if ready => {
                        if !muted && local.is_none() {
                            device.enqueue(&bytes)?;
                            if !speaking {
                                speaking = true;
                                listening = false;
                                self.emit(Event::Speaking)?;
                            }
                        }
                    }
                    Message::Text(data) => {
                        let incoming = serde_json::from_str::<Incoming>(&data)
                            .map_err(|_| Failure::Protocol)?;
                        match incoming {
                            Incoming::Ready if !ready => {
                                ready = true;
                                renewed = Instant::now();
                                last = renewed;
                                muted = *self.mute.borrow_and_update();
                                if muted {
                                    send(ws, wire(json!({"type":"mute", "on":true}))).await?;
                                    self.emit(Event::Muted)?
                                } else {
                                    device.start(self.audio.clone())?;
                                    listening = true;
                                }
                            }
                            _ if !ready => return Err(Failure::Protocol),
                            Incoming::Limits {
                                seconds,
                                micros,
                                low,
                            } => self.emit(Event::Limits {
                                seconds,
                                micros,
                                low,
                            })?,
                            Incoming::Caption {
                                own,
                                words,
                                complete,
                            } => {
                                if !muted && words.len() <= 4096 && local.is_none() {
                                    let event = Event::Caption {
                                        own,
                                        words,
                                        complete,
                                    };
                                    if complete {
                                        self.emit(event)?
                                    } else {
                                        let _ = self.events.try_send(event);
                                    }
                                }
                            }
                            Incoming::Renewed => renewed = Instant::now(),
                            Incoming::Interrupt => {
                                remote = true;
                                let ms = if let Some((ms, _)) = local.take() {
                                    ms
                                } else {
                                    self.current.fetch_add(1, Ordering::AcqRel);
                                    if speaking {
                                        self.emit(Event::Interrupted)?;
                                    }
                                    if !muted {
                                        self.emit(Event::Hearing)?;
                                    }
                                    speaking = false;
                                    listening = true;
                                    device.interrupt()
                                };
                                send(ws, wire(json!({"type":"played", "ms":ms}))).await?;
                            }
                            Incoming::Thinking => {
                                remote = false;
                                listening = false;
                                if !muted {
                                    self.emit(Event::Thinking)?
                                }
                            }
                            Incoming::Call { id, name, text } => {
                                if id.is_empty()
                                    || id.len() > 128
                                    || seen.len() >= 64
                                    || !seen.insert(id.clone())
                                    || text.len() > 1024
                                {
                                    return Err(Failure::Protocol);
                                }
                                if local.is_none() && !muted && !*self.mute.borrow() {
                                    self.emit(Event::Call(Call {
                                        action: name,
                                        text,
                                        id,
                                        generation: self.current.load(Ordering::Acquire),
                                        current: self.current.clone(),
                                        reply: reply.clone(),
                                    }))?;
                                }
                            }
                            Incoming::Done => {
                                if local.is_some() || remote {
                                    continue;
                                }
                                listening = true;
                                if !muted && !speaking {
                                    self.emit(Event::Waiting)?;
                                    self.emit(Event::Listening(levels))?
                                }
                            }
                            Incoming::Usage { micros } => self.emit(Event::Usage(micros))?,
                            _ => return Err(Failure::Protocol),
                        }
                    }
                    Message::Ping(_) | Message::Pong(_) => {}
                    _ => return Err(Failure::Protocol),
                },
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    struct Route(mpsc::Sender<Arc<Link>>);
    impl Audio for Route {
        fn run(&self, port: &Arc<Link>) -> Result<(), Fault> {
            self.0
                .try_send(port.clone())
                .map_err(|_| Fault::DeviceLost)?;
            Ok(())
        }
    }

    #[tokio::test]
    async fn mute_and_sleep_revoke_the_old_capture_even_after_a_new_route_starts() {
        timeout(Duration::from_secs(5), async {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let (routes, mut opened) = mpsc::channel(2);
            let owner = Arc::new(Control::default());
            let (session, mut events) = Session::with_audio(
                listener.local_addr().unwrap().port(),
                "test".into(),
                owner.clone(),
                Arc::new(Route(routes)),
            );
            let (socket, _) = listener.accept().await.unwrap();
            let mut socket = tokio_tungstenite::accept_async(socket).await.unwrap();
            socket.next().await.unwrap().unwrap();
            socket.send(wire(json!({"type":"ready"}))).await.unwrap();
            let first = opened.recv().await.unwrap();
            assert!(first.capture(&[3000; 480]));
            while !matches!(events.recv().await.unwrap(), Event::Hearing) {}
            session.mute(true);
            while !matches!(events.recv().await.unwrap(), Event::Muted) {}
            session.mute(false);
            let second = opened.recv().await.unwrap();
            assert!(!first.capture(&[3000; 480]));
            assert!(second.capture(&[3000; 480]));
            owner.signal(Stop::Interrupt);
            assert!(!second.capture(&[3000; 480]));
            while let Some(event) = events.recv().await {
                if let Event::Ended(reason) = event {
                    assert_eq!(reason, Failure::Stopped);
                    return;
                }
            }
            panic!("missing end of session")
        })
        .await
        .unwrap()
    }
}
