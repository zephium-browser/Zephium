//! Work they gave to a coding agent. The sessions are the real ones; the
//! program behind them says what is written here and nothing else.

use crate::door::Product;
use anyhow::{anyhow, Context as _, Result};
use std::time::Duration;
use zephium_agents::{
    FileChangeKind, FileDiff, Item, ItemBody, ItemId, ItemStatus, SessionEvent, State, TurnId,
    TurnOutcome,
};
use zephium_core::ids::ResourceId;
use zephium_core::product::{Came, Changed, Intent, ResultBoard, TaskState};
use zephium_product::{
    outside::{Message, Sessions},
    Scope,
};

enum Did {
    Read(&'static str),
    Ran(&'static str, &'static str),
    Changed(&'static str, &'static str),
    Said(&'static str),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Ends {
    Done,
    Working,
}

pub(super) struct Work {
    pub(super) ago: u32,
    words: &'static str,
    other: bool,
    first: &'static str,
    did: &'static [Did],
    ends: Ends,
}

pub(super) const WORK: &[Work] = &[
    Work {
        ago: 9,
        words: "Export crashes on clips longer than 35 minutes. Find where the timestamps overflow.",
        other: false,
        first: "I will follow a timestamp from the decoder to the muxer.",
        did: &[
            Did::Read("src/export/mux.rs"),
            Did::Read("src/export/clock.rs"),
            Did::Ran("cargo test -p tidepool mux", "test result: ok. 41 passed; 0 failed"),
            Did::Said("The muxer keeps presentation times in a signed 32 bit number of microseconds, which runs out after 35 minutes and 47 seconds. Both writers go through `Clock::ticks`, so one change covers them."),
        ],
        ends: Ends::Done,
    },
    Work {
        ago: 6,
        words: "Keep timestamps in 64 bits and write the version 1 boxes",
        other: false,
        first: "Changing the clock first, then the two boxes that hold a duration.",
        did: &[
            Did::Changed("src/export/clock.rs", "-    pub fn ticks(&self) -> i32 {\n+    pub fn ticks(&self) -> i64 {"),
            Did::Changed("src/export/mux.rs", "-        write_u32(out, duration)?;\n+        write_u64(out, duration)?;\n+        header.version = 1;"),
            Did::Ran("cargo test -p tidepool", "test result: ok. 212 passed; 0 failed"),
            Did::Said("Done. A two hour export now plays to the end. The test that would have caught it is in `tests/long.rs`."),
        ],
        ends: Ends::Done,
    },
    Work {
        ago: 2,
        words: "Add a progress line that says how long the export still takes",
        other: true,
        first: "The encoder already counts frames, so the rest is how fast they have come lately.",
        did: &[
            Did::Read("src/ui/export.rs"),
            Did::Changed("src/ui/export.rs", "+    let left = frames_left as f32 / rate.recent();\n+    row.say(format!(\"About {} left\", spoken(left)));"),
            Did::Said("It says \"About 4 minutes left\" and settles after the first ten seconds."),
        ],
        ends: Ends::Done,
    },
    Work {
        ago: 0,
        words: "Release 0.9: write the notes from the merged changes",
        other: false,
        first: "Reading what was merged since 0.8.",
        did: &[
            Did::Ran("git log --oneline v0.8..main", "9f2c1ab Keep timestamps in 64 bits\n41d07e2 Say how long an export takes"),
            Did::Read("CHANGELOG.md"),
        ],
        ends: Ends::Working,
    },
];

/// Lets everything that was said be written down.
async fn heard(sessions: &mut Sessions) {
    while let Ok(Ok(_)) = tokio::time::timeout(Duration::from_millis(60), sessions.next()).await {}
}

pub(super) async fn run(product: &Product, scope: Scope, work: &Work) -> Result<()> {
    use zephium_agents as agent;
    let folder = tempfile::tempdir()?;
    let project = folder.path().join("tidepool");
    std::fs::create_dir(&project)?;
    let mut sessions = product.scripted_sessions();
    sessions.answers(work.first);
    let id = agent::SessionId(ulid::Ulid::new());
    let spec = agent::StartSpec {
        id: id.clone(),
        provider: match work.other {
            true => agent::Provider::Codex,
            false => agent::Provider::Claude,
        },
        folder: project,
        launch: agent::Launch::New { prompt: None },
        model: None,
        effort: None,
        mode: agent::ModeId("ask".into()),
        mcp: None,
        own_setup: false,
        place: agent::Place::Folder,
        copy_of: None,
        attachments_dir: Default::default(),
        #[cfg(target_os = "macos")]
        group_record: None,
    };
    let given = Message {
        words: work.words.into(),
        ..Default::default()
    };
    let session = sessions
        .converse(scope, spec, given, false, None)
        .await
        .map_err(|e| anyhow!("{}: {e:?}", work.words))?;
    heard(&mut sessions).await;
    let log = product
        .session_log(session)
        .await
        .map_err(|e| anyhow!("{e:?}"))?;
    let turn: TurnId = log.last().context("it said nothing")?.turn.clone();
    let mut seq = log.iter().map(|item| item.seq).max().unwrap_or(0);
    let mut events = vec![SessionEvent::TurnStarted { turn: turn.clone() }];
    for did in work.did {
        seq += 1;
        let body = match *did {
            Did::Read(file) => ItemBody::Tool {
                server: None,
                name: "Read".into(),
                input: format!(r#"{{"file_path":"{file}"}}"#),
                result: String::new(),
                error: false,
            },
            Did::Ran(command, out) => ItemBody::Command {
                command: command.into(),
                cwd: "tidepool".into(),
                output_tail: out.into(),
                exit_code: Some(0),
                duration_ms: Some(4200),
            },
            Did::Changed(path, diff) => {
                let count = |mark| diff.lines().filter(|l| l.starts_with(mark)).count() as u32;
                ItemBody::FileChange {
                    files: vec![FileDiff {
                        path: path.into(),
                        kind: FileChangeKind::Update,
                        diff: diff.into(),
                        added: count('+'),
                        removed: count('-'),
                    }],
                }
            }
            Did::Said(words) => ItemBody::Agent {
                markdown: words.into(),
            },
        };
        events.push(SessionEvent::Item(Item {
            id: ItemId(format!("life-{seq}")),
            turn: turn.clone(),
            seq,
            rev: 0,
            parent: None,
            status: ItemStatus::Done,
            body,
        }));
    }
    match work.ends {
        Ends::Done => {
            events.push(SessionEvent::TurnEnded {
                turn,
                outcome: TurnOutcome::Completed,
            });
            events.push(SessionEvent::State(State::Ready { awake: true }));
        }
        Ends::Working => events.push(SessionEvent::State(State::Working { turn })),
    }
    anyhow::ensure!(sessions.told(&id, events), "nothing listens");
    heard(&mut sessions).await;
    if work.ends == Ends::Done {
        ends(product, scope, session.run, work).await?;
    }
    Ok(())
}

/// It was given one thing and that is done, which a talk never is.
async fn ends(product: &Product, scope: Scope, run: ResourceId, work: &Work) -> Result<()> {
    let count = |diff: &str, mark| diff.lines().filter(|l| l.starts_with(mark)).count() as u32;
    let changed = work.did.iter().filter_map(|did| match did {
        Did::Changed(path, diff) => Some(Changed {
            name: path.rsplit('/').next()?.into(),
            added: count(diff, '+'),
            removed: count(diff, '-'),
        }),
        _ => None,
    });
    let said = work.did.iter().rev().find_map(|did| match did {
        Did::Said(words) => zephium_agents::first_words(words),
        _ => None,
    });
    let result = ResultBoard {
        shows: vec![],
        came: Came::files(changed),
        picture: None,
        summary: said.context("it said nothing in the end")?,
        pieces: vec![],
    };
    let refused = |e| anyhow!("{e:?}");
    let base = product.snapshot(scope).await.map_err(refused)?.revision;
    let done = Intent::SetRun {
        run,
        state: TaskState::Done,
        result: Some(result),
    };
    product.submit(scope, base, done).await.map_err(refused)?;
    Ok(())
}
