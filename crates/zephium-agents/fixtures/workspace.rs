//! Enable the fixture feature. Hold Workspace::start().await for the lifetime
//! of the photograph. Replay events up to the desired state. The loopback
//! address is live, while the event text and all identifiers are fixed.
use crate::*;
use std::{io, net::SocketAddr, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};

pub struct Workspace {
    pub events: Vec<SessionEvent>,
    pub preview: SocketAddr,
    server: tokio::task::JoinHandle<()>,
}
impl Drop for Workspace {
    fn drop(&mut self) {
        self.server.abort()
    }
}
impl Workspace {
    pub async fn start() -> io::Result<Self> {
        let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).await?;
        let preview = listener.local_addr()?;
        let server = tokio::spawn(async move {
            const PAGE: &str = r#"<!doctype html><meta charset="utf-8"><title>Reading list</title>
<style>:root{color-scheme:light dark;font:17px system-ui}main{max-width:36em;margin:10vh auto;padding:0 2em}li{padding:1em 0;border-bottom:1px solid GrayText}ul{list-style:none;padding:0}small{float:right}</style>
<main><h1>Reading list</h1><p>3 saved articles</p><ul>
<li><small>Today</small>How maps remember a city</li>
<li><small>Monday</small>The library at the end of the pier</li>
<li><small>Friday</small>Notes from the night train</li></ul></main>"#;
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\n\
                 Content-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{PAGE}",
                PAGE.len()
            );
            while let Ok((mut stream, _)) = listener.accept().await {
                let _ = tokio::time::timeout(Duration::from_secs(2), async {
                    let mut buf = [0; 4096];
                    if stream.read(&mut buf).await? == 0 {
                        return Ok(());
                    }
                    stream.write_all(response.as_bytes()).await
                })
                .await;
            }
        });
        Ok(Self {
            events: events(),
            preview,
            server,
        })
    }
}
/// Use events() alone for screenshots that do not open the preview.
pub fn events() -> Vec<SessionEvent> {
    use SessionEvent as E;
    let first = TurnId("order".into());
    let last = TurnId("implement".into());
    let request = RequestId("default-order".into());
    let mut seq = 0;
    let mut item = |turn: &TurnId, body, status| {
        seq += 1;
        E::Item(Item {
            id: ItemId(format!("entry-{seq}")),
            turn: turn.clone(),
            seq,
            rev: 1,
            body,
            status,
            parent: None,
        })
    };
    let done = ItemStatus::Done;
    let prompt = |s: &str| ItemBody::User {
        text: s.into(),
        attachments: vec![],
        handoff: None,
    };
    let request_text =
        "Sort my reading list by the date I saved each article. Keep older entries without dates.";
    let reasoning = |summary: &str| ItemBody::Reasoning {
        summary: summary.into(),
    };
    let plan =
        reasoning("I’ll check how dates are stored and what happens when an entry has no date.");
    let mut rows = vec![
        E::State(State::Starting(Phase::Launching)),
        E::Started {
            native: NativeId("reading-list".into()),
            parent: None,
            model: None,
            mode: None,
            capabilities: Capabilities {
                steer: true,
                resume_after_restart: true,
                ..Default::default()
            },
        },
        E::TurnStarted {
            turn: first.clone(),
        },
        E::State(State::Working {
            turn: first.clone(),
        }),
        item(&first, prompt(request_text), done.clone()),
        item(&first, plan, done.clone()),
    ];
    for path in [
        "src/list.rs",
        "src/article.rs",
        "src/storage.rs",
        "src/view.rs",
        "tests/list.rs",
        "tests/fixtures.rs",
    ] {
        rows.push(item(
            &first,
            ItemBody::Tool {
                server: None,
                name: "read_file".into(),
                input: serde_json::json!({"path":path}).to_string(),
                result: format!("Read {path}"),
                error: false,
            },
            done.clone(),
        ));
    }
    rows.extend([
        E::RequestOpened(Request {
            id: request.clone(),
            item: None,
            kind: RequestKind::Question {
                questions: vec![Question {
                    id: "sort".into(),
                    text: "Which articles should appear first?".into(),
                    options: ["Newest first", "Oldest first", "Undated first"]
                        .map(|label| QuestionChoice {
                            label: label.into(),
                            description: None,
                        })
                        .into(),
                    multiple: false,
                }],
            },
            options: vec![],
        }),
        E::State(State::NeedsYou {
            turn: Some(first.clone()),
        }),
        E::RequestSettled {
            id: request,
            outcome: RequestOutcome::Answered,
        },
        E::State(State::Working {
            turn: first.clone(),
        }),
        item(
            &first,
            ItemBody::Agent {
                markdown: "Newest first, with undated articles at the end.".into(),
            },
            done.clone(),
        ),
        E::Usage {
            input_tokens: 6240,
            output_tokens: 388,
            context_used: Some(6628),
            context_window: Some(64000),
            cost_usd: None,
        },
        E::TurnEnded {
            turn: first,
            outcome: TurnOutcome::Failed(Failure::UsageLimit { resets_at: None }),
        },
        E::State(State::Ready { awake: false }),
        E::State(State::Starting(Phase::Resuming)),
        E::TurnStarted { turn: last.clone() },
        E::State(State::Working { turn: last.clone() }),
        item(&last, prompt("Continue with newest first."), done.clone()),
    ]);
    let change = |path: &str, before: &str, after: &str| {
        protocol::file(
            path,
            FileChangeKind::Update,
            protocol::replacement(before, after),
        )
    };
    let before = "articles.sort_by_key(|a| a.title.clone());";
    let ordering = "articles.sort_by_key(|a| a.saved_at);";
    let fixed = "articles.sort_by_key(|a| std::cmp::Reverse(a.saved_at));";
    let label = change(
        "src/view.rs",
        "let label = \"By title\";",
        "let label = \"Newest first\";",
    );
    let test = |code, tail: &str| ItemBody::Command {
        command: "cargo test --test list".into(),
        cwd: ".".into(),
        output_tail: tail.into(),
        exit_code: Some(code),
        duration_ms: Some(480),
    };
    let edit = |files| ItemBody::FileChange { files };
    let initial = edit(vec![change("src/list.rs", before, ordering), label.clone()]);
    let failure = test(101, "test missing_dates_come_last ... FAILED\ntest result: FAILED. 11 passed; 1 failed; 0 ignored");
    let why = reasoning(
        "Ascending order puts missing dates first. Reversing the key keeps equal dates stable.",
    );
    let fix = edit(vec![change("src/list.rs", ordering, fixed)]);
    let diff = format!(
        "--- a/src/list.rs\n+++ b/src/list.rs\n{}--- a/src/view.rs\n+++ b/src/view.rs\n{}",
        change("src/list.rs", before, fixed).diff,
        label.diff
    );
    let ready = ItemBody::Notice {
        level: Level::Info,
        text: "Reading list preview is ready".into(),
    };
    let summary = ItemBody::Agent {
        markdown: "Your newest articles now appear first. Undated articles stay at the end. All 12 tests passed.".into(),
    };
    rows.extend([
        item(&last, initial, done.clone()),
        item(&last, failure, ItemStatus::Failed),
        item(&last, why, done.clone()),
        item(&last, fix, done.clone()),
        item(
            &last,
            test(0, "test result: ok. 12 passed; 0 failed; 0 ignored"),
            done.clone(),
        ),
        item(&last, ready, done.clone()),
        E::TurnDiff {
            turn: last.clone(),
            diff,
        },
        item(&last, summary, done),
        E::TurnEnded {
            turn: last,
            outcome: TurnOutcome::Completed,
        },
        E::State(State::Ready { awake: true }),
    ]);
    rows
}
#[cfg(test)]
#[tokio::test]
async fn workspace_picture() {
    let host = Workspace::start().await.unwrap();
    let items = host
        .events
        .iter()
        .filter_map(|e| {
            if let SessionEvent::Item(item) = e {
                Some(item.clone())
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    assert_eq!(grouped(&items, &TurnId("order".into()))[0].entries.len(), 6);
    let mut socket = tokio::net::TcpStream::connect(host.preview).await.unwrap();
    socket.write_all(b"GET / HTTP/1.0\r\n\r\n").await.unwrap();
    let mut page = String::new();
    socket.read_to_string(&mut page).await.unwrap();
    assert!(page.contains("Reading list"));
}
