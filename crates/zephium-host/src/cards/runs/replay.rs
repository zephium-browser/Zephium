//! Debug-only camera replay for the shell self-check.
//! Only the model is scripted. Both pages must load, be presented and read.
use super::*;
use serde_json::json;
use std::sync::atomic::{AtomicUsize, Ordering};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};
use zephium_core::work::model::*;

#[derive(Clone, Copy, PartialEq)]
enum Replay {
    Complete,
    Talk,
    Pause,
    LeaveAtPermission,
}

struct Script(AtomicUsize, Replay);
impl WorkModelClient for Script {
    fn call<'a>(
        &'a self,
        request: WorkModelRequest,
        events: &'a (dyn Fn(WorkModelEvent) + Send + Sync),
    ) -> WorkModelFuture<'a> {
        Box::pin(async move {
            let i = self.0.fetch_add(1, Ordering::SeqCst);
            let publish = |id: u16, part| ("publish", json!({"block":{"id":id,"part":part}}));
            let option = |source: u16, text: &str| {
                json!({
                    "name":{"text":text,"source":source},
                    "eligible":[{"field":"price"},{"control":2},"le"],
                    "score":[{"field":"resolution"}]
                })
            };
            let point = |source: u16, text: &str, number: i64| {
                json!({
                    "label":{"text":text,"source":source},
                    "value":[{"control":2},{"value":{"source":source,"number":number}},"sub"]
                })
            };
            let turn = match (self.1 == Replay::Pause, i) {
                (true, 4) => 9,
                (true, 5) => return std::future::pending().await,
                (true, n) if n >= 6 => n - 2,
                _ => i,
            };
            if self.1 == Replay::Talk && matches!(turn, 3 | 7) {
                events(WorkModelEvent::Text("The body has".into()));
                if turn == 7 {
                    return std::future::pending().await;
                }
                tokio::time::sleep(Duration::from_millis(600)).await;
            }
            let (name, arguments) = match turn {
                5 if self.1 == Replay::Talk => {
                    let Some(WorkModelMessage::User(parts)) = request.messages.first() else {
                        return Err(WorkModelError::Protocol);
                    };
                    if !parts.iter().any(|p| matches!(p, WorkModelPart::Text(t) if t.contains("earlier_answer") && t.contains("33 MP"))) {
                        return Err(WorkModelError::BadRequest);
                    }
                    publish(
                        1,
                        json!({"kind":"text","sources":[2],"text":"The body costs 2199 USD."}),
                    )
                }
                1 | 3 if self.1 == Replay::Talk => publish(
                    1,
                    json!({"kind":"text","sources":[1],"text":"The body has a resolution of 33 MP."}),
                ),
                2 | 4 | 6 if self.1 == Replay::Talk => ("finish", json!({})),
                9 if self.1 == Replay::Pause && i == 11 => {
                    let Some(WorkModelMessage::User(parts)) = request.messages.first() else {
                        return Err(WorkModelError::Protocol);
                    };
                    if !parts.iter().any(|part| matches!(part, WorkModelPart::Text(t) if t.contains("earlier_answer"))) {
                        return Err(WorkModelError::BadRequest);
                    }
                    publish(
                        1,
                        json!({"kind":"text","sources":[3],"text":"The A7 III body costs 1499 USD."}),
                    )
                }
                10 if self.1 == Replay::Pause => ("finish", json!({})),
                9 => ("use", json!({"source":2,"index":0})),
                0 => (
                    "web_fetch",
                    json!({"url":"https://cameras.example.org/a7c-ii"}),
                ),
                1 => ("use", json!({"source":1,"index":0})),
                2 => publish(
                    1,
                    json!({"kind":"text","sources":[1],"text":"A7C II gives 33 MP for cropping. Checking a lower-cost body."}),
                ),
                3 => (
                    "web_fetch",
                    json!({"url":"https://cameras.example.org/a7-iii"}),
                ),
                4 => publish(
                    2,
                    json!({"kind":"control","label":"Body budget (USD)","input":{"range":{"min":1000,"max":3000,"step":100}},"value":2400}),
                ),
                5 => publish(
                    3,
                    json!({"kind":"comparison","fields":["price","resolution"],"options":[option(1,"A7C II"),option(2,"A7 III")]}),
                ),
                6 => publish(
                    4,
                    json!({"kind":"chart","unit":"USD left","points":[point(1,"A7C II",2199),point(2,"A7 III",1499)]}),
                ),
                7 => publish(
                    1,
                    json!({"kind":"text","sources":[1,2],
                        "text":"For cropping, the A7C II adds {1} for {2} more. The A7 III leaves that money for a lens.",
                        "values":[{"value":"s1('33 MP') - s2('24 MP')","unit":"MP"},
                                  {"value":"s1('2199 USD') - s2('1499 USD')","unit":"USD"}]}),
                ),
                8 => ("finish", json!({})),
                _ => return Err(WorkModelError::Protocol),
            };
            if name == "finish" {
                return Ok(WorkModelOutcome {
                    stop: WorkModelStop::EndTurn,
                    usage: WorkModelUsage::default(),
                    assistant: vec![],
                });
            }
            let (name, arguments) = if name == "publish" {
                let mut part = arguments["block"]["part"].clone();
                let name = format!(
                    "show_{}",
                    part["kind"].as_str().ok_or(WorkModelError::Protocol)?
                );
                part["id"] = arguments["block"]["id"].clone();
                part.as_object_mut()
                    .ok_or(WorkModelError::Protocol)?
                    .remove("kind");
                (name, part)
            } else {
                (name.to_owned(), arguments)
            };
            if !request.tools.iter().any(|t| t.name == name) {
                return Err(WorkModelError::BadRequest);
            }
            let tool = WorkModelToolCall {
                id: i.to_string(),
                name,
                arguments,
            };
            let mut assistant = vec![];
            if self.1 != Replay::Talk
                && turn == 0
                && request.tools.iter().any(|t| t.name == "name_workspace")
            {
                let name = if self.1 == Replay::LeaveAtPermission {
                    "A7C II and A7 III"
                } else {
                    "Compare the A7C II and A7 III"
                };
                let naming = WorkModelToolCall {
                    id: "name".into(),
                    name: "name_workspace".into(),
                    arguments: json!({"name":name}),
                };
                events(WorkModelEvent::ToolCall(naming.clone()));
                assistant.push(WorkModelPart::ToolCall(naming));
            }
            events(WorkModelEvent::ToolCall(tool.clone()));
            assistant.push(WorkModelPart::ToolCall(tool));
            Ok(WorkModelOutcome {
                stop: WorkModelStop::ToolUse,
                usage: WorkModelUsage::default(),
                assistant,
            })
        })
    }
}

fn model(client: Arc<Script>) -> LeadModel {
    LeadModel {
        page: None,
        client,
        entry: WorkModelEntry {
            id: "replay".into(),
            display_name: "Replay".into(),
            model: WorkModelRef {
                provider: WorkModelProvider::Cloud,
                wire: WorkModelWire::ChatCompletions,
                model: "script".into(),
            },
            roles: vec![WorkModelRole::Lead],
            recommended: false,
            context_window: 128000,
            max_output: 4096,
            price: None,
            supports: WorkModelSupports {
                tools: true,
                vision: false,
                prompt_cache: false,
                reasoning: false,
                native_search: false,
            },
        },
    }
}

async fn serve(socket: TcpListener) -> Result<()> {
    loop {
        let (mut client, _) = socket.accept().await.map_err(|_| Error::Unavailable)?;
        let mut bytes = [0; 8192];
        let mut len = 0;
        loop {
            let Ok(Ok(n)) =
                tokio::time::timeout(Duration::from_secs(2), client.read(&mut bytes[len..])).await
            else {
                break;
            };
            if n == 0 {
                break;
            }
            len += n;
            if bytes[..len].windows(4).any(|x| x == b"\r\n\r\n") {
                break;
            }
        }
        let request = String::from_utf8_lossy(&bytes[..len]);
        if request
            .lines()
            .any(|line| line.to_ascii_lowercase().starts_with("cookie:"))
        {
            return Err(Error::Invalid);
        }
        let body=match request.split_whitespace().nth(1){
            Some("/a7c-ii")=>r#"<main><p>product: A7C II | price: 2199 USD | resolution: 33 MP | body only</p><label><input type="checkbox" aria-label="Compare body">Compare body</label></main>"#,
            Some("/a7-iii")=>"<main><p>product: A7 III | price: 1499 USD | resolution: 24 MP | body only</p></main>",
            _=>""
        };
        let response=format!("HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{body}",body.len());
        let _ = client.write_all(response.as_bytes()).await;
    }
}

pub async fn run(runs: Runs) -> Result<()> {
    if !matches!(runs.partition, Partition::Ephemeral(_)) {
        return Err(Error::Invalid);
    }
    let socket = TcpListener::bind(("127.0.0.1", 0))
        .await
        .map_err(|_| Error::Unavailable)?;
    let port = socket.local_addr().map_err(|_| Error::Unavailable)?.port();
    page_reader::CAMERA_REPLAY
        .set(port)
        .map_err(|_| Error::Invalid)?;
    tokio::select! {
        result=serve(socket)=>result,
        result=tokio::time::timeout(Duration::from_secs(90),compare(runs))=>result.map_err(|_|Error::Unavailable)?
    }
}

async fn compare(runs: Runs) -> Result<()> {
    let script = Arc::new(Script(AtomicUsize::new(0), Replay::Complete));
    let request = Request {
        words: "Compare the A7C II and A7 III for cropping at a body budget of 2400 USD.".into(),
        selected: vec![],
        beside: false,
        workspace: false,
        workflows: vec![],
    };
    let mut session = runs
        .launch(Ok((request, 0)), model(script.clone()), HashMap::new())
        .await?;
    let mut answer = None;
    let mut allowed = false;
    let mut used = false;
    loop {
        match session.events.recv().await.ok_or(Error::Unavailable)? {
            Update::Agent(Event::Permission(q))
                if !allowed && q.preview.contains("Compare body") =>
            {
                allowed = true;
                session.control.decide(q.id, true)?;
            }
            Update::Agent(Event::Card(id, p::CardKind::Answer(_))) => answer = Some(id),
            Update::Agent(Event::Step(Activity::Used(..))) => used = true,
            Update::Agent(Event::Step(Activity::Refused | Activity::Uncertain))
            | Update::Agent(Event::Permission(_)) => return Err(Error::Invalid),
            Update::End(status) => {
                if status? != p::TaskState::Done {
                    return Err(Error::Invalid);
                }
                break;
            }
            _ => {}
        }
    }
    let id = answer.ok_or(Error::Missing)?;
    let before = runs.document(id).await?;
    if !allowed
        || !used
        || !matches!(
            before.outputs.get(&3),
            Some(w::Output::Comparison {
                recommended: Some(1),
                ..
            })
        )
    {
        return Err(Error::Invalid);
    }
    runs.adjust(session.key, 2, 1600).await?;
    let after = runs.document(id).await?;
    if !matches!(
        after.outputs.get(&3),
        Some(w::Output::Comparison {
            recommended: Some(2),
            ..
        })
    ) || !matches!(after.outputs.get(&4),Some(w::Output::Chart(v)) if v==&[-599,101])
        || script.0.load(Ordering::SeqCst) != 9
    {
        return Err(Error::Invalid);
    }
    Ok(())
}

#[derive(Clone)]
pub struct Scripted(Arc<Script>);
impl Scripted {
    pub fn talk(port: u16) -> Result<Self> {
        Self::on_port(port, Replay::Talk)
    }
    pub fn local(port: u16) -> Result<Self> {
        Self::on_port(port, Replay::Pause)
    }
    pub fn leaving(port: u16) -> Result<Self> {
        Self::on_port(port, Replay::LeaveAtPermission)
    }
    fn on_port(port: u16, replay: Replay) -> Result<Self> {
        if port == 0 {
            return Err(Error::Invalid);
        }
        page_reader::CAMERA_REPLAY
            .set(port)
            .map_err(|_| Error::Invalid)?;
        Ok(Self(Arc::new(Script(AtomicUsize::new(0), replay))))
    }
    pub fn calls(&self) -> usize {
        self.0 .0.load(Ordering::SeqCst)
    }
    pub async fn start(
        &self,
        runs: Runs,
        request: Request,
        resume: Option<Key>,
    ) -> std::result::Result<Session, StartError> {
        if !matches!(runs.partition, Partition::Ephemeral(_)) {
            return Err(Error::Invalid.into());
        }
        runs.current()?;
        if let Some(key) = resume {
            runs.check(key)?
        }
        let selected = runs.pin(&request)?;
        let input = resume.map_or(Ok(request), Err);
        Ok(runs
            .launch(
                input.map(|request| (request, 0)),
                model(self.0.clone()),
                selected,
            )
            .await?)
    }
}

#[cfg(test)]
mod tests;
