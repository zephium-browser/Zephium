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
    connect_async_with_config,
    tungstenite::{client::IntoClientRequest, protocol::WebSocketConfig, Message},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    Network,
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
        (Action::Search, "Show a search on the canvas. Text is the query including weather, time, movie or product as applicable."),
        (Action::Open, "Go to a site. Text is the public hostname only."),
        (Action::Result, "Open a visible search result. Text is its one-based number as digits."),
        (Action::Read, "Ask about the front page or selection. Text is the question."),
        (Action::Note, "Make a note. Text is the note."),
        (Action::Task, "Add a task. Text is the title including any due date."),
        (Action::Arrange, "Place this card next to another. Text is the other card's title."),
        (Action::Agent, "Start the main agent for research, decisions or work. Text is the request."),
        (Action::Coding, "Start a specifically named coding agent. Text is its name, a newline and the task."),
        (Action::Status, "Check progress of the current run. Text is empty.")
    ];
    let tools = tools.map(|(name, description)| json!({"name":name, "description":description}));
    json!({"type":"open", "tools":tools})
}

pub enum Event {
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
pub struct Session {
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
    pub fn start_local(session: String, control: Arc<Control>) -> (Self, mpsc::Receiver<Event>) {
        let result = Self::with_audio(8787, session, control.clone(), Arc::new(SystemAudio));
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
        let (announce, answers) = mpsc::channel(1);
        let (events, rx) = mpsc::channel(16);
        let (muted, mute) = watch::channel(false);
        let current = Arc::new(AtomicU64::new(0));
        let mut driver = Driver {
            port,
            audio,
            answers,
            control: control.clone(),
            events,
            mute,
            current: current.clone(),
        };
        let worker = tokio::spawn(async move {
            let end = timeout(Duration::from_secs(180), driver.run(session))
                .await
                .unwrap_or(Failure::Limit);
            driver.current.fetch_add(1, Ordering::AcqRel);
            let _ = driver.events.send(Event::Ended(end)).await;
        });
        (
            Self {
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
    port: u16,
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
    async fn run(&mut self, session: String) -> Failure {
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
    async fn connect(&mut self, session: &str) -> Result<(), Failure> {
        let mut request = format!("ws://127.0.0.1:{}/v1/voice", self.port)
            .into_client_request()
            .map_err(|_| Failure::Protocol)?;
        request.headers_mut().insert(
            "authorization",
            format!("Bearer {session}")
                .parse()
                .map_err(|_| Failure::Account)?,
        );
        let config = WebSocketConfig::default()
            .max_message_size(Some(16384))
            .max_frame_size(Some(16384));
        let (mut ws, _) = timeout(
            Duration::from_secs(4),
            connect_async_with_config(request, Some(config), true),
        )
        .await
        .map_err(|_| Failure::Network)?
        .map_err(|e| match e {
            tokio_tungstenite::tungstenite::Error::Http(r)
                if matches!(r.status().as_u16(), 401 | 403) =>
            {
                Failure::Account
            }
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
            }
            let next = tokio::select! {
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
                            self.emit(Event::Listening(levels))?;
                        }
                    }
                }
                Next::Mute => {
                    muted = *self.mute.borrow_and_update();
                    self.current.fetch_add(1, Ordering::AcqRel);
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
                            Some("limit") => Failure::Limit,
                            Some("account") => Failure::Account,
                            Some("invalid") => Failure::Protocol,
                            Some("closed") => Failure::Stopped,
                            _ => Failure::Network,
                        })
                    }
                    Message::Binary(bytes) if ready => {
                        if !muted {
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
                            Incoming::Renewed => renewed = Instant::now(),
                            Incoming::Interrupt => {
                                self.current.fetch_add(1, Ordering::AcqRel);
                                let ms = device.interrupt();
                                speaking = false;
                                listening = true;
                                send(ws, wire(json!({"type":"played", "ms":ms}))).await?;
                                if !muted {
                                    self.emit(Event::Hearing)?
                                }
                            }
                            Incoming::Thinking => {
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
                                if !muted && !*self.mute.borrow() {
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
                                listening = true;
                                if !muted && !speaking {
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
