use crate::*;
use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::sync::mpsc;

const LIVE_LIMIT: usize = 5;
const ITEM_LIMIT: usize = 2_000;
const TEXT_LIMIT: usize = 256 * 1024;
const HISTORY_BYTES: usize = 16 * 1024 * 1024;

#[derive(Default)]
struct Session {
    items: VecDeque<(Item, usize)>,
    bytes: usize,
    seq: u64,
}

impl Session {
    fn push(&mut self, turn: &TurnId, body: ItemBody, text_len: usize) -> Item {
        self.seq += 1;
        let rev = if matches!(body, ItemBody::Agent { .. }) {
            2
        } else {
            1
        };
        let item = Item {
            id: ItemId(self.seq.to_string()),
            turn: turn.clone(),
            seq: self.seq,
            rev,
            status: ItemStatus::Done,
            body,
        };
        let bytes = item.id.0.len() + turn.0.len() + text_len;
        self.items.push_back((item.clone(), bytes));
        self.bytes += bytes;
        while self.items.len() > ITEM_LIMIT || self.retained_bytes() > HISTORY_BYTES {
            self.bytes -= self.items.pop_front().expect("nonempty history").1;
        }
        item
    }

    fn retained_bytes(&self) -> usize {
        self.bytes + self.items.capacity() * size_of::<(Item, usize)>()
    }

    fn turn(&mut self, input: TurnInput, focused: bool, out: &mut Vec<SessionEvent>) {
        let turn = TurnId((self.seq + 1).to_string());
        let len = input.text.len();
        let user = self.push(
            &turn,
            ItemBody::User {
                text: input.text,
                attachments: input.attachments,
                handoff: input.handoff,
            },
            len,
        );
        let reply = "Fake reply";
        let agent = self.push(
            &turn,
            ItemBody::Agent {
                markdown: reply.into(),
            },
            reply.len(),
        );
        out.extend([
            SessionEvent::TurnStarted { turn: turn.clone() },
            SessionEvent::State(State::Working { turn: turn.clone() }),
            SessionEvent::Item(user),
            SessionEvent::Item(Item {
                status: ItemStatus::Running,
                rev: 1,
                body: ItemBody::Agent {
                    markdown: String::new(),
                },
                ..agent.clone()
            }),
        ]);
        if focused {
            out.push(SessionEvent::Delta {
                item: agent.id.clone(),
                append: reply.into(),
            });
        }
        out.extend([
            SessionEvent::Item(agent),
            SessionEvent::TurnEnded {
                turn,
                outcome: TurnOutcome::Completed,
            },
            SessionEvent::State(State::Ready { awake: true }),
        ]);
    }
}

#[derive(Default)]
struct Sessions {
    live: HashMap<SessionId, Session>,
    focus: Option<SessionId>,
    closed: bool,
}

enum Batch {
    Events(SessionId, Vec<SessionEvent>),
    Finish(tokio::sync::oneshot::Sender<()>),
}

struct Output {
    tx: mpsc::Sender<Batch>,
    worker: tokio::task::AbortHandle,
}

impl Drop for Output {
    fn drop(&mut self) {
        self.worker.abort();
    }
}

#[derive(Clone)]
pub struct AgentHost {
    sessions: Arc<Mutex<Sessions>>,
    output: Option<Arc<Output>>,
}

impl AgentHost {
    pub fn new(config: HostConfig, events: mpsc::Sender<HostEvent>) -> Self {
        let sessions: Arc<Mutex<Sessions>> = Arc::default();
        let output = (config == HostConfig::Fake).then(|| {
            let (tx, mut rx) = mpsc::channel::<Batch>(LIVE_LIMIT);
            let state = Arc::clone(&sessions);
            let worker = tokio::spawn(async move {
                while let Some(message) = rx.recv().await {
                    let (id, batch) = match message {
                        Batch::Events(id, batch) => (id, batch),
                        Batch::Finish(done) => {
                            let _ = done.send(());
                            return;
                        }
                    };
                    for event in batch {
                        let cosmetic = matches!(event, SessionEvent::Delta { .. });
                        let event = HostEvent::Session {
                            id: id.clone(),
                            event,
                        };
                        if cosmetic {
                            if state.lock().expect("session lock").focus.as_ref() == Some(&id) {
                                let _ = events.try_send(event);
                            }
                        } else if events.send(event).await.is_err() {
                            return;
                        }
                    }
                }
            });
            Arc::new(Output {
                tx,
                worker: worker.abort_handle(),
            })
        });
        Self { sessions, output }
    }

    pub async fn providers(&self, _refresh: bool) -> Vec<ProviderStatus> {
        if self.output.is_none() {
            return Vec::new();
        }
        let directory = if cfg!(windows) {
            r"C:\fixture"
        } else {
            "/fixture"
        };
        [
            (ProviderSel::Codex, "codex"),
            (ProviderSel::Claude, "claude"),
        ]
        .into_iter()
        .map(|(provider, name)| ProviderStatus {
            provider,
            path: Some(PathBuf::from(directory).join(name)),
            version: Some("fixture".into()),
            signed_in: SignedIn::Yes(None),
            below_floor: false,
        })
        .collect()
    }

    pub async fn start(&self, spec: StartSpec) -> Result<(), StartRefusal> {
        let output = self.output.as_ref().ok_or(StartRefusal::Unavailable)?;
        let Launch::New { prompt } = spec.launch else {
            return Err(StartRefusal::Unavailable);
        };
        if let Some(input) = &prompt {
            validate_fake_input(input).map_err(|reason| match reason {
                SessionRefusal::Invalid => StartRefusal::Invalid,
                _ => StartRefusal::Unavailable,
            })?;
        }
        let permit = output
            .tx
            .reserve()
            .await
            .map_err(|_| StartRefusal::Unavailable)?;
        let mut state = self.sessions.lock().expect("session lock");
        if state.closed {
            return Err(StartRefusal::Unavailable);
        }
        if state.live.contains_key(&spec.id) {
            return Err(StartRefusal::AlreadyStarted);
        }
        if state.live.len() == LIVE_LIMIT {
            return Err(StartRefusal::Full);
        }
        let mut session = Session::default();
        let mut batch = vec![
            SessionEvent::Started {
                native: NativeId(spec.id.0.to_string()),
                model: spec.model,
                capabilities: Capabilities::default(),
            },
            SessionEvent::State(State::Ready { awake: true }),
        ];
        if let Some(input) = prompt {
            session.turn(input, state.focus.as_ref() == Some(&spec.id), &mut batch);
        }
        state.live.insert(spec.id.clone(), session);
        permit.send(Batch::Events(spec.id, batch));
        Ok(())
    }

    pub fn send(
        &self,
        id: &SessionId,
        input: TurnInput,
    ) -> Result<SendDisposition, SessionRefusal> {
        let mut state = self.sessions.lock().expect("session lock");
        let focused = state.focus.as_ref() == Some(id);
        let session = state.live.get_mut(id).ok_or(SessionRefusal::NotFound)?;
        validate_fake_input(&input)?;
        let permit = self
            .output
            .as_ref()
            .ok_or(SessionRefusal::Unavailable)?
            .tx
            .try_reserve()
            .map_err(|e| match e {
                mpsc::error::TrySendError::Full(()) => SessionRefusal::Busy,
                mpsc::error::TrySendError::Closed(()) => SessionRefusal::Unavailable,
            })?;
        let mut batch = Vec::new();
        session.turn(input, focused, &mut batch);
        permit.send(Batch::Events(id.clone(), batch));
        Ok(SendDisposition::Started)
    }

    fn unsupported(&self, id: &SessionId) -> Result<(), SessionRefusal> {
        if self
            .sessions
            .lock()
            .expect("session lock")
            .live
            .contains_key(id)
        {
            Err(SessionRefusal::Unavailable)
        } else {
            Err(SessionRefusal::NotFound)
        }
    }

    pub fn interrupt(&self, id: &SessionId) -> Result<(), SessionRefusal> {
        self.unsupported(id)
    }

    pub fn answer(
        &self,
        id: &SessionId,
        _request: &RequestId,
        _answer: Answer,
    ) -> Result<(), SessionRefusal> {
        self.unsupported(id)
    }

    pub fn configure(&self, id: &SessionId, _change: ConfigChange) -> Result<(), SessionRefusal> {
        self.unsupported(id)
    }

    pub async fn stop(&self, id: &SessionId) {
        let Some(output) = &self.output else { return };
        let permit = output.tx.reserve().await.ok();
        let mut state = self.sessions.lock().expect("session lock");
        if state.live.remove(id).is_some() {
            if state.focus.as_ref() == Some(id) {
                state.focus = None;
            }
            if let Some(permit) = permit {
                permit.send(Batch::Events(
                    id.clone(),
                    vec![SessionEvent::State(State::Stopped(StopReason::Person))],
                ));
            }
        }
    }

    pub async fn shutdown(&self, deadline: Duration) {
        let ids = {
            let mut state = self.sessions.lock().expect("session lock");
            if state.closed {
                return;
            }
            state.closed = true;
            state.focus = None;
            state.live.drain().map(|(id, _)| id).collect::<Vec<_>>()
        };
        if let Some(output) = &self.output {
            let flushed = tokio::time::timeout(deadline, async {
                for id in ids {
                    if output
                        .tx
                        .send(Batch::Events(
                            id,
                            vec![SessionEvent::State(State::Stopped(StopReason::AppClosed))],
                        ))
                        .await
                        .is_err()
                    {
                        break;
                    }
                }
                let (done, flushed) = tokio::sync::oneshot::channel();
                if output.tx.send(Batch::Finish(done)).await.is_ok() {
                    let _ = flushed.await;
                }
            })
            .await;
            if flushed.is_err() {
                output.worker.abort();
            }
        }
    }

    pub async fn discover(&self, _query: DiscoverQuery) -> DiscoverPage {
        DiscoverPage::default()
    }

    pub async fn preview(&self, _provider: Provider, _native: &NativeId) -> Preview {
        Vec::new()
    }

    pub fn items(&self, id: &SessionId, before: Option<u64>, limit: usize) -> Vec<Item> {
        let state = self.sessions.lock().expect("session lock");
        let Some(session) = state.live.get(id) else {
            return Vec::new();
        };
        let mut items: Vec<_> = session
            .items
            .iter()
            .rev()
            .filter(|(i, _)| before.is_none_or(|end| i.seq < end))
            .take(limit.min(100))
            .map(|(i, _)| i.clone())
            .collect();
        items.reverse();
        items
    }

    pub fn focus(&self, id: Option<&SessionId>) {
        self.sessions.lock().expect("session lock").focus = id.cloned();
    }
}

fn validate_fake_input(input: &TurnInput) -> Result<(), SessionRefusal> {
    if !input.attachments.is_empty() || input.handoff.is_some() {
        return Err(SessionRefusal::Unavailable);
    }
    if input.text.len() > TEXT_LIMIT {
        return Err(SessionRefusal::Invalid);
    }
    Ok(())
}

#[cfg(test)]
mod tests;
