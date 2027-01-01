//! What they asked the agent. Each run goes the way a real one goes: only the
//! model and the web are scripted, so what it saves is what a run saves.

use crate::{cards::runs::RunView, door::Product};
use anyhow::{anyhow, Result};
use serde_json::{json, Value};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
use zephium_core::work::model::*;
use zephium_product::{
    workspace::{self as w, LeadModel},
    CardId, Scope,
};

/// How a run was left.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Left {
    Answered,
    Waiting,
    Failed,
    Running,
}

#[derive(Clone)]
pub struct Question {
    pub words: &'static str,
    pub left: Left,
    /// The answer, or what it asks them.
    pub says: &'static str,
    /// Where it looked: address and title.
    pub pages: Vec<(String, String)>,
}

struct Web {
    product: Product,
    pages: Vec<(String, String)>,
}

impl w::Checkpoints for Web {
    async fn load(&self, key: w::Key) -> w::Result<Vec<u8>> {
        self.product.load(key).await
    }
    async fn replace(&self, key: w::Key, previous: u64, bytes: Vec<u8>) -> w::Result<()> {
        self.product.replace(key, previous, bytes).await
    }
}

impl w::Host for Web {
    async fn read(&self, _: w::Key, _: w::ReadMode, _: w::Selection) -> w::Result<w::Reading> {
        let found = self.pages.iter().map(|(url, title)| {
            let title = title.replace('|', "-");
            format!("{title} {url} | {title}\n")
        });
        Ok(w::Reading {
            detail: None,
            text: found.collect(),
            actions: vec![],
        })
    }
    async fn perform(
        &self,
        _: w::Key,
        _: w::Job,
        _: tokio::sync::watch::Receiver<bool>,
    ) -> w::Result<String> {
        Err(w::Error::Invalid)
    }
    fn reads_results(&self) -> bool {
        true
    }
    async fn read_result(&self, _: w::Key, _: Option<CardId>, url: String) -> w::Result<w::Found> {
        let page = self.pages.iter().find(|(u, _)| *u == url);
        let title = page.map_or_else(|| url.clone(), |(_, t)| t.clone());
        let text = format!("{title}. ").repeat(8);
        Ok(w::Found {
            title,
            dated: None,
            picture: None,
            shown: vec![],
            passages: vec![w::Passage {
                heading: false,
                text,
            }],
        })
    }
}

#[derive(Clone)]
enum Turn {
    Call(&'static str, Value),
    Say(&'static str),
    Break,
}

struct Script(Mutex<Vec<Turn>>);

impl WorkModelClient for Script {
    fn call<'a>(
        &'a self,
        request: WorkModelRequest,
        events: &'a (dyn Fn(WorkModelEvent) + Send + Sync),
    ) -> WorkModelFuture<'a> {
        Box::pin(async move {
            // A quick look beside the conversation is not a turn of it.
            let turn = if request.tools.is_empty() {
                Some(Turn::Say("{}"))
            } else {
                let mut left = self.0.lock().map_err(|_| WorkModelError::Protocol)?;
                // What it ends on, it says again however often it is asked.
                match left.as_slice() {
                    [last @ (Turn::Say(_) | Turn::Break)] => Some(last.clone()),
                    [] => None,
                    _ => Some(left.remove(0)),
                }
            };
            let (stop, part) = match turn {
                Some(Turn::Call(name, arguments)) => {
                    let call = WorkModelToolCall {
                        id: "1".into(),
                        name: name.into(),
                        arguments,
                    };
                    events(WorkModelEvent::ToolCall(call.clone()));
                    (WorkModelStop::ToolUse, WorkModelPart::ToolCall(call))
                }
                Some(Turn::Say(text)) => {
                    events(WorkModelEvent::Text(text.into()));
                    (WorkModelStop::EndTurn, WorkModelPart::Text(text.into()))
                }
                Some(Turn::Break) => return Err(WorkModelError::Protocol),
                // Still at it.
                None => return std::future::pending().await,
            };
            Ok(WorkModelOutcome {
                stop,
                usage: WorkModelUsage::default(),
                assistant: vec![part],
            })
        })
    }
}

fn model(turns: Vec<Turn>) -> LeadModel {
    LeadModel {
        page: None,
        same_house: false,
        client: Arc::new(Script(Mutex::new(turns))),
        entry: WorkModelEntry {
            id: "stand-in".into(),
            display_name: "Stand-in".into(),
            model: WorkModelRef {
                provider: WorkModelProvider::Cloud,
                wire: WorkModelWire::ChatCompletions,
                model: "stand-in".into(),
            },
            roles: vec![WorkModelRole::Lead],
            recommended: false,
            context_window: 128_000,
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

/// Asks it, in the workspace of `scope`, and leaves it as it was left.
pub(super) async fn ask(product: &Product, scope: Scope, question: Question) -> Result<()> {
    let web = Arc::new(Web {
        product: product.clone(),
        pages: question.pages.clone(),
    });
    let request = w::Request {
        words: question.words.into(),
        typed: true,
        selected: vec![],
        beside: false,
        workspace: false,
        workflows: vec![],
        before: vec![],
        after: None,
        aside: false,
        does: false,
        picked: None,
        spoken: false,
    };
    let service = product.runs(web);
    let mut run = service
        .start(scope, request)
        .await
        .map_err(|e| anyhow!("{}: {e:?}", question.words))?;
    let search = Turn::Call(
        "web_search",
        json!({"query": question.words, "pages": 2, "step": "Looking"}),
    );
    let turns = match question.left {
        Left::Answered => vec![search, Turn::Say(question.says)],
        Left::Waiting => {
            let (asked, answers) = question.says.split_once('|').unwrap_or((question.says, ""));
            let answers: Vec<&str> = answers.split('/').collect();
            vec![Turn::Call(
                "ask_person",
                json!({"question": asked, "answers": answers}),
            )]
        }
        // Before it has read anything, so that nothing is made of it.
        Left::Failed => vec![Turn::Break],
        Left::Running => vec![search],
    };
    let lead = model(turns);
    for _ in 0..24 {
        // It ends itself by refusing to go on; one still at work never returns.
        match tokio::time::timeout(Duration::from_millis(1500), run.advance(&lead)).await {
            Ok(Ok(_)) => {}
            Ok(Err(_)) | Err(_) => break,
        }
    }
    Ok(())
}

/// What this run saved, as it is read after a restart.
pub(crate) async fn read_back(product: &Product, key: w::Key) -> w::Result<RunView> {
    let web = Arc::new(Web {
        product: product.clone(),
        pages: vec![],
    });
    RunView::read_back(product, &product.runs(web), false, key).await
}
