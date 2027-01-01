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

#[cfg(all(windows, feature = "pages-check"))]
pub mod hidden;

#[derive(Clone, Copy, PartialEq)]
enum Replay {
    Complete,
    Talk,
    /// Answers in lumps, and never comes to the end of what `ENDLESS` asks.
    Lumps,
    Pause,
    LeaveAtPermission,
}

/// Where the paused run uses the second page.
const USE_SECOND: usize = 9;
const RESOLUTION: &str = "The body has a resolution of 33 MP [1].";
const PAGE: &str =
    "# Take the A7C II\n\nIts 33 MP leave more to crop than the 24 MP of the A7 III.";

pub const ENDLESS: &str = "And with rain?";
const LUMPS: &str = "# Take Park Güell first\n\nIt lies in the open and the children can run between the terraces, while the two houses are seen in a queue and on stairs [1]. A morning is enough for it.\n\nGo to the Sagrada Família afterwards only if they are not tired yet: from outside it costs nothing and takes a quarter of an hour [3].\n";

const TABLE: &str = "| Orchard; Vineyard; Hedge | Work in a year | When |\n|---|---|---|\n| Orchard [1] | Pruning and picking | Winter and autumn |\n| Vineyard [2] | Pruning, tying and picking | All year |\n| Hedge [3] | Trimming | Early summer |\n\nHow much it takes depends on how large each of them is.\n";

const FENCE: &str =
    "A hedge is a living barrier of shrubs or trees; a fence is built, of wood, metal or wire.\n";
const PLANTS: &str =
    "Three to five for each metre. Small ones stand closer, large ones further apart.\n";

pub const LEFT: [&str; 2] = ["$201", "$901"];
/// With a budget of 1600.
pub const LEFT_LESS: [&str; 2] = ["−$599", "$101"];
/// What the page comes to when it is asked for again with that budget.
pub const ANEW: &str = "Take the A7 III";

struct Script(AtomicUsize, Replay);
impl WorkModelClient for Script {
    fn call<'a>(
        &'a self,
        request: WorkModelRequest,
        events: &'a (dyn Fn(WorkModelEvent) + Send + Sync),
    ) -> WorkModelFuture<'a> {
        Box::pin(async move {
            // The first look at what was found is beside the conversation, and
            // so is the one who reads it before them.
            let rules = request.system.first().map_or("", |block| &block.text);
            let reads = rules.starts_with("You are the person who asked");
            let looks = request.tools.is_empty() && (reads || request.max_output_tokens <= 640);
            let i = match looks {
                true => 0,
                false => self.0.fetch_add(1, Ordering::SeqCst),
            };
            let end = |assistant| {
                Ok(WorkModelOutcome {
                    stop: WorkModelStop::EndTurn,
                    usage: WorkModelUsage::default(),
                    assistant,
                })
            };
            if looks {
                return end(vec![WorkModelPart::Text("{}".into())]);
            }
            let say = |words: &str| {
                events(WorkModelEvent::Text(words.into()));
                end(vec![WorkModelPart::Text(words.into())])
            };
            if self.1 == Replay::Lumps {
                let mut said = String::new();
                let asks = |words: &str| {
                    request.messages.iter().any(|m| match m {
                        WorkModelMessage::User(parts) => (parts.iter())
                            .any(|p| matches!(p, WorkModelPart::Text(t) if t.contains(words))),
                        _ => false,
                    })
                };
                let mut rest = if asks("make a small table") {
                    TABLE
                } else if asks("one metre of hedge") {
                    PLANTS
                } else if asks("a hedge and a fence") {
                    FENCE
                } else {
                    LUMPS
                };
                let most = match asks(ENDLESS) {
                    true => 5,
                    false => usize::MAX,
                };
                for lump in 0..most {
                    if rest.is_empty() {
                        return end(vec![WorkModelPart::Text(said)]);
                    }
                    let to = rest.floor_char_boundary(24 + lump % 3 * 30);
                    said.push_str(&rest[..to]);
                    events(WorkModelEvent::Text(rest[..to].into()));
                    rest = &rest[to..];
                    tokio::time::sleep(Duration::from_millis(120 + lump as u64 % 4 * 90)).await;
                }
                return std::future::pending().await;
            }
            let turn = match (self.1, i) {
                (Replay::Pause, 4) => USE_SECOND,
                (Replay::Pause, 5) => return std::future::pending().await,
                (Replay::Pause, n) if n >= 6 => n - 2,
                _ => i,
            };
            let (name, arguments) = match (self.1, turn) {
                (Replay::Talk, 1) => return say(RESOLUTION),
                (Replay::Talk, 2) => {
                    events(WorkModelEvent::Text("The body has".into()));
                    tokio::time::sleep(Duration::from_millis(600)).await;
                    events(WorkModelEvent::Text(
                        RESOLUTION["The body has".len()..].into(),
                    ));
                    return end(vec![WorkModelPart::Text(RESOLUTION.into())]);
                }
                (Replay::Talk, 3) => {
                    let Some(WorkModelMessage::User(parts)) = request.messages.first() else {
                        return Err(WorkModelError::Protocol);
                    };
                    if !parts.iter().any(|p| matches!(p, WorkModelPart::Text(t) if t.contains("earlier_answer") && t.contains("33 MP"))) {
                        return Err(WorkModelError::BadRequest);
                    }
                    return say("The body costs 2199 USD [2].");
                }
                (Replay::Talk, 4) => {
                    events(WorkModelEvent::Text("The body has".into()));
                    return std::future::pending().await;
                }
                (_, 0) => (
                    "web_fetch",
                    json!({"url":"https://cameras.example.org/a7c-ii"}),
                ),
                (_, 1) => ("use", json!({"source":1,"index":0})),
                (_, 2) => (
                    "control",
                    json!({"id":"budget","title":"Body budget","says":"Body budget","unit":"USD",
                        "min":1000,"max":3000,"step":100,"value":2400}),
                ),
                (_, 3) => (
                    "web_fetch",
                    json!({"url":"https://cameras.example.org/a7-iii"}),
                ),
                (_, 4) => (
                    "compare",
                    json!({"id":"bodies","title":"What the budget leaves",
                        "items":[
                            {"name":"A7C II","price":"2199 USD","page":1,"facts":{"Resolution":"33 MP"}},
                            {"name":"A7 III","price":"1499 USD","page":2,"facts":{"Resolution":"24 MP"}}],
                        "by":[{"name":"For a lens","value":"= budget - item.price","better":"more"},
                            {"name":"Resolution","better":"more"}]}),
                ),
                (_, 5) => return say(PAGE),
                (_, 6) => {
                    // Asked anew, with the budget it is set to and the first
                    // answer beside it.
                    let parts = request.messages.iter().filter_map(|m| match m {
                        WorkModelMessage::User(parts) => Some(parts),
                        _ => None,
                    });
                    let told: Vec<&str> = parts
                        .flatten()
                        .filter_map(|p| match p {
                            WorkModelPart::Text(t) => Some(t.as_str()),
                            _ => None,
                        })
                        .collect();
                    let digits =
                        |t: &str| -> String { t.chars().filter(char::is_ascii_digit).collect() };
                    let asked = told
                        .last()
                        .is_some_and(|t| t.contains("same for") && digits(t) == "1600");
                    let earlier = told
                        .iter()
                        .any(|t| t.contains("earlier_answer") && t.contains("A7C II"));
                    if !asked || !earlier {
                        return Err(WorkModelError::BadRequest);
                    }
                    return say(&format!(
                        "# {ANEW}\n\nThe A7C II costs more than the budget."
                    ));
                }
                (_, USE_SECOND) => ("use", json!({"source":2,"index":0})),
                _ => return Err(WorkModelError::Protocol),
            };
            let name = name.to_owned();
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

/// What was said in an earlier run, said again turn by turn. Searches, pages
/// and pictures are real, and no model is asked. `ZEPHIUM_CHECK_SAID` names a
/// file with the turns: words, or the calls of one as `[name, arguments]`. A
/// page is named there by words that stand on it.
struct Said(AtomicUsize, Vec<serde_json::Value>);

impl WorkModelClient for Said {
    fn call<'a>(
        &'a self,
        request: WorkModelRequest,
        events: &'a (dyn Fn(WorkModelEvent) + Send + Sync),
    ) -> WorkModelFuture<'a> {
        Box::pin(async move {
            let (mut stop, mut assistant) = (WorkModelStop::EndTurn, vec![]);
            let turn = match request.tools.is_empty() {
                true => json!("{}"),
                false => {
                    let n = self.0.fetch_add(1, Ordering::SeqCst);
                    let turn = self.1.get(n).or(self.1.last());
                    turn.cloned().ok_or(WorkModelError::Protocol)?
                }
            };
            if let Some(words) = turn.as_str() {
                events(WorkModelEvent::Text(words.into()));
                assistant.push(WorkModelPart::Text(words.into()));
            }
            let pages = pages_told(&request);
            for (n, call) in turn.as_array().into_iter().flatten().enumerate() {
                let mut arguments = call[1].clone();
                number_pages(&mut arguments, &pages);
                let call = WorkModelToolCall {
                    id: format!("said{}_{n}", self.0.load(Ordering::SeqCst)),
                    name: call[0].as_str().unwrap_or_default().into(),
                    arguments,
                };
                events(WorkModelEvent::ToolCall(call.clone()));
                assistant.push(WorkModelPart::ToolCall(call));
                stop = WorkModelStop::ToolUse;
            }
            Ok(WorkModelOutcome {
                stop,
                usage: WorkModelUsage::default(),
                assistant,
            })
        })
    }
}

/// Every page this request tells of, with its number.
fn pages_told(request: &WorkModelRequest) -> Vec<(u64, String)> {
    let mut out = vec![];
    for message in &request.messages {
        let WorkModelMessage::ToolResults(results) = message else {
            continue;
        };
        for line in results.iter().flat_map(|result| result.content.lines()) {
            let told: serde_json::Value = serde_json::from_str(line).unwrap_or_default();
            let pages = told["pages"].as_array().into_iter().flatten();
            out.extend(pages.filter_map(|page| Some((page["source"].as_u64()?, page.to_string()))));
        }
    }
    out
}

fn number_pages(value: &mut serde_json::Value, pages: &[(u64, String)]) {
    use serde_json::Value;
    match value {
        Value::Object(all) => {
            let says = all.get("page").and_then(Value::as_str);
            let at = says.map(|says| pages.iter().find(|(_, page)| page.contains(says)));
            match at {
                Some(Some((n, _))) => drop(all.insert("page".into(), json!(n))),
                Some(None) => drop(all.remove("page")),
                None => {}
            }
            all.values_mut()
                .for_each(|value| number_pages(value, pages));
        }
        Value::Array(all) => all.iter_mut().for_each(|value| number_pages(value, pages)),
        _ => {}
    }
}

/// The model of a check that plays what was said before.
pub(super) fn said() -> Option<LeadModel> {
    let file = std::env::var_os("ZEPHIUM_CHECK_SAID")?;
    let turns = serde_json::from_slice(&std::fs::read(file).ok()?).ok()?;
    Some(model(Arc::new(Said(AtomicUsize::new(0), turns))))
}

/// A model for tests in which none is asked.
#[cfg(test)]
pub(super) fn any() -> LeadModel {
    model(Arc::new(Script(AtomicUsize::new(0), Replay::Complete)))
}

fn model(client: Arc<dyn WorkModelClient>) -> LeadModel {
    LeadModel {
        page: None,
        same_house: false,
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

/// What the budget leaves for a lens, with the first body and the second.
pub fn left(answer: &w::Answer) -> Option<[String; 2]> {
    let board = blocks::Board {
        made: answer.made(),
        got: answer.got(),
        language: "en",
        works: false,
    };
    let rows = board.rows(board.block("bodies")?);
    let mut cells = rows.first()?.cells.iter();
    let mut next = || Some(cells.next()?.value.text()?.to_owned());
    Some([next()?, next()?])
}

pub fn is(doc: &Document, left: [&str; 2]) -> bool {
    self::left(&doc.answer).is_some_and(|is| is == left)
}

/// The budget, set by hand.
pub fn budget(to: i64) -> w::Hand {
    w::Hand::Turn {
        block: "budget".into(),
        turn: blocks::Turn::Set(to * 1_000_000),
    }
}

async fn compare(runs: Runs) -> Result<()> {
    let script = Arc::new(Script(AtomicUsize::new(0), Replay::Complete));
    let request = Request {
        spoken: false,
        does: false,
        picked: None,
        words: "Compare the A7C II and A7 III for cropping at a body budget of 2400 USD.".into(),
        typed: false,
        selected: vec![],
        beside: false,
        workspace: false,
        workflows: vec![],
        before: vec![],
        aside: false,
        after: None,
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
    if !allowed || !used || !is(&before, LEFT) {
        return Err(Error::Invalid);
    }
    runs.by_hand(session.key, &budget(1600)).await?;
    let after = runs.document(id).await?;
    if !is(&after, LEFT_LESS) || script.0.load(Ordering::SeqCst) != 7 {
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
    pub fn lumps(port: u16) -> Result<Self> {
        Self::on_port(port, Replay::Lumps)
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
        // One process plays from one place, however often it plays.
        if *page_reader::CAMERA_REPLAY.get_or_init(|| port) != port {
            return Err(Error::Invalid);
        }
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
                input.map(|request| (request, 0)).map_err(|key| (key, None)),
                model(self.0.clone()),
                selected,
            )
            .await?)
    }
}

#[cfg(test)]
mod tests;
