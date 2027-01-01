//! Two pieces of work from beginning to end: a bug from what lies on the
//! canvas, and a small film that is made while one looks on.

use super::sessions::{frame, put, Teller};
use super::*;
use crate::model::{Open, Origin};
use crate::shell::sessions::{Copy, SessionIntent, SignsIn, Work};
use zephium_host::cards::outside::protocol::{
    self as agent, AttachmentKind as Kind, FileChangeKind as How, ItemStatus,
};

const ISSUE: &str = "Contractions and possessives followed by punctuation are not collapsed (\"Don't!\" becomes \"don-t\") #80";

const FIX: &str = "\
@@ -34,7 +34,7 @@ export default function slugify(string, options) {
 \tstring = decamelize(string);

-\tstring = string.replaceAll(/([a-zA-Z\\d]+)'([ts])(\\s|$)/g, '$1$2$3');
+\tstring = string.replaceAll(/([a-zA-Z\\d]+)'([ts])(?!\\w)/g, '$1$2');

 \treturn separate(string, options);
";

const TESTS: &str = "\
@@ -21,4 +21,12 @@ test('contractions', () => {
 \tassert.equal(slugify('Don\\'t stop'), 'dont-stop');
+\tassert.equal(slugify('Don\\'t!'), 'dont');
+\tassert.equal(slugify('Conway\\'s,'), 'conways');
+\tassert.equal(slugify('it\\'s:'), 'its');
+\tassert.equal(slugify('it\\'s, then'), 'its-then');
 });
";

const PAGE: &str = "\
@@ -0,0 +1,18 @@
+<!doctype html>
+<title>Low tide</title>
+<style>
+  body { background: #0d1b1e; color: #f3ead9 }
+  .sun { animation: sink 6s ease-in-out both }
+</style>
+<div class=\"sun\"></div>
+<h1>Low tide</h1>
";

fn page(url: &str, title: &str) -> Open {
    Open::Page {
        url: url.into(),
        title: title.into(),
    }
}

/// An empty workspace with a name of its own.
fn begin(shots: &mut Shots, name: &str) -> anyhow::Result<()> {
    shots
        .bench
        .update(|s, _, cx| s.set_travel(Duration::ZERO, cx))?;
    let old = shots.bench.read(Shell::workspace);
    let name = name.to_owned();
    shots.bench.update(|s, _, _| {
        s.then(
            crate::model::Ask::Edit(crate::model::Intent::CreateWorkspace(name)),
            Shell::switched,
        )
    })?;
    shots.bench.settle(
        |_| true,
        |s| s.workspace() != old && s.waiting_edits.borrow().is_empty(),
    )?;
    shots.bench.update(|s, _, _| {
        s.working.installed = vec![agent::Provider::Claude, agent::Provider::Codex];
    })
}

/// Pages have no engine here, so each shows a picture of itself.
fn picture(shots: &mut Shots, card: CardId, name: &str) -> anyhow::Result<()> {
    let dir = PathBuf::from(std::env::var("ZEPHIUM_PAGES").unwrap_or_default());
    let name = name.to_owned();
    shots.bench.update(|s, _, cx| {
        let bytes = std::fs::read(dir.join(format!("{name}.png"))).ok();
        if let Some(picture) = bytes.and_then(|b| media::decode(&b, 1280)) {
            let mut board = s.board.borrow_mut();
            board.media.set_picture(card, picture.into(), cx);
            board.loading.extend([card]);
            board.reveals.clear();
        }
    })
}

fn note(shots: &mut Shots, words: &str) -> anyhow::Result<CardId> {
    let before: Vec<CardId> = shots
        .bench
        .read(|s| s.cards().iter().map(|c| c.id).collect());
    let words = words.to_owned();
    shots.bench.update(|s, _, _| s.new_note(words))?;
    let new = |s: &Shell| s.cards().iter().map(|c| c.id).find(|c| !before.contains(c));
    shots.bench.settle(|_| true, |s| new(s).is_some())?;
    let id = shots.bench.read(new);
    let id = id.ok_or_else(|| anyhow::anyhow!("no note"))?;
    Ok(id)
}

/// Tells the piece of work as far as `told` goes, and draws it with `with`.
fn tell(
    shots: &mut Shots,
    told: Teller,
    page: Option<CardId>,
    with: &[CardId],
    step: &str,
) -> anyhow::Result<()> {
    let card = told.work.card;
    shots.bench.update(|s, w, cx| {
        s.session_layer.update(cx, |l, cx| {
            l.hold_still(0.7);
            l.remove(card, cx);
            let mut work = told.work;
            work.page = page;
            l.add(work, cx);
        });
        s.place_sessions(cx);
        s.tell_sessions(cx);
        s.quiet(cx);
        s.choose_session(Some(card), w, cx);
    })?;
    let mut seen = with.to_vec();
    seen.push(card);
    frame(shots, &seen, 1.)?;
    shots.take(step)
}

/// The bug as it is told by second `at`.
fn mend(card: CardId, at: u32) -> Teller {
    let provider = agent::Provider::Codex;
    let title = format!("Fix: {ISSUE}");
    let mut t = Teller::within(card, provider, &title, "GPT-6.3", "slugs");
    t.work.copy = Copy::Apart;
    t.work.reads = if at < 10 { 2 } else { 0 };
    t.asks(
        "Fix this.",
        &[
            (ISSUE, Kind::Page),
            ("slugify/index.js at main", Kind::Page),
            ("How to see it", Kind::Selection),
        ],
    );
    if at < 10 {
        return t;
    }
    t.reads(&["/x/index.js", "/x/test.js", "/x/package.json"])
        .says("The pattern wants a space or the end after the apostrophe. I’ll add the four cases from the report first, so that they fail.")
        .changes(&[("test.js", How::Update, TESTS)]);
    if at < 60 {
        t.runs(ItemStatus::Running, "npm test", "", 0);
        return t;
    }
    t.runs(ItemStatus::Done, "npm test", "", 1_400)
        .changes(&[("index.js", How::Update, FIX)]);
    if at < 100 {
        t.runs(ItemStatus::Running, "npm test", "", 0);
        return t;
    }
    t.runs(ItemStatus::Done, "npm test", "", 1_300)
        .says("The rule that joins “don’t” only looked for a space or the end after it, so “Don’t!” was cut in two. Now it only asks that no letter follows.")
        .ends();
    t
}

pub(super) fn bug(shots: &mut Shots) -> anyhow::Result<()> {
    begin(shots, "Slugs")?;
    let base = "https://github.com/sindresorhus/slugify";
    let issue = put(
        shots,
        page(&format!("{base}/issues/80"), ISSUE),
        Origin::Field,
    )?;
    let source = put(
        shots,
        page(
            &format!("{base}/blob/main/index.js"),
            "slugify/index.js at main",
        ),
        Origin::Card(issue),
    )?;
    let how = note(
        shots,
        "How to see it\n\nslugify(\"Don't!\") gives don-t\nIt should give dont\nThe same with it's: and Conway's,",
    )?;
    picture(shots, issue, "issue")?;
    picture(shots, source, "source")?;
    // Who gets it is one press on the coding agents in the bar.
    super::bar::press(shots, "agents")?;
    shots.rest()?;
    shots.take("menu")?;
    super::tools::press(shots, super::tools::keys("escape", 1))?;
    let given = [issue, source, how];
    let card = shots.bench.works("Fix this", &given, None)?;
    for (at, name) in [(1, "1"), (10, "10"), (60, "60"), (100, "end")] {
        tell(shots, mend(card, at), None, &given, &format!("{name}-all"))?;
        tell(shots, mend(card, at), None, &[], &format!("{name}-near"))?;
    }
    Ok(())
}

/// One line of long ones that changes.
const WARMER: &str = "@@ -36,5 +36,5 @@
   h1 { position: absolute; inset: 0; display: grid; place-items: center; margin: 0;
-    z-index: 4; font: 400 clamp(2.5rem, 9.5vw, 9rem)/1 Georgia, serif;
+    z-index: 4; color: #ffcd9d; font: 400 clamp(2.7rem, 10.3vw, 9.7rem)/1 Georgia, serif;
     letter-spacing: .24em; padding-left: .24em; white-space: nowrap;
     text-shadow: 0 0 40px #0008; animation: rise 2s 4s ease-out both; }
";

/// The film as it is told by second `at`.
fn sink(card: CardId, at: u32) -> Teller {
    let provider = agent::Provider::Codex;
    let words = "A six second opening for a film called Low tide. The sun sinks into the sea, then the title. One page, nothing to install.";
    let mut t = Teller::within(
        card,
        provider,
        "Opening for Low tide",
        "GPT-6.3",
        "low-tide",
    );
    t.asks(words, &[]);
    if at < 10 {
        return t;
    }
    t.says("The title comes first, so that there is something to see. Then the sun and the water.")
        .changes(&[("index.html", How::Add, PAGE)]);
    if at < 60 {
        t.writes("Now the sun, and the light it leaves on the water.");
        return t;
    }
    t.changes(&[("index.html", How::Update, FIX)]);
    if at < 100 {
        t.writes("The title still comes too early. It waits until the sun is half gone.");
        return t;
    }
    t.changes(&[("index.html", How::Update, TESTS)])
        .says("The sun sinks for four seconds and leaves its light on the water. The title rises out of it in the last two.")
        .ends();
    t
}

pub(super) fn film(shots: &mut Shots) -> anyhow::Result<()> {
    begin(shots, "Low tide")?;
    let card = shots.bench.works("Opening for Low tide", &[], None)?;
    tell(shots, sink(card, 1), None, &[], "1")?;
    let made = put(
        shots,
        page("http://127.0.0.1:4173/index.html", "Low tide"),
        Origin::Agent(card),
    )?;
    for (at, name, looks) in [
        (10, "10", "tide-1"),
        (60, "60", "tide-2"),
        (100, "end", "tide-3"),
    ] {
        picture(shots, made, looks)?;
        tell(shots, sink(card, at), Some(made), &[made], name)?;
    }
    // It asks before the next change, in the column beside its page.
    for (diff, name) in [
        (format!("{FIX}\n{PAGE}"), "asks"),
        (WARMER.to_owned(), "asks-small"),
    ] {
        let mut asks = sink(card, 100);
        asks.asks("“Sun”: Let it sink slower.", &[])
            .says("I’ll let the sun take longer, and keep the title after it.");
        let change = agent::RequestKind::Edit {
            files: vec!["/Users/ada/low-tide/index.html".into()],
            diff: Some(diff),
            reason: None,
        };
        let answers = [
            ("Allow once", agent::OptionKind::AllowOnce),
            ("Decline", agent::OptionKind::Deny),
        ];
        asks.wants(change, &answers);
        tell(shots, asks, Some(made), &[made], name)?;
    }
    // A whole new page, taller than there is room for.
    let mut asks = sink(card, 1);
    asks.asks("Add a page about the coast.", &[]);
    let lines = PAGE.repeat(4);
    let change = agent::RequestKind::Edit {
        files: vec!["/Users/ada/low-tide/coast.html".into()],
        diff: Some(lines),
        reason: Some("It is the second page.".into()),
    };
    let answers = [
        ("Allow once", agent::OptionKind::AllowOnce),
        ("Decline", agent::OptionKind::Deny),
    ];
    asks.wants(change, &answers);
    tell(shots, asks, None, &[], "asks-long")?;
    // The new file as a whole.
    tell(shots, sink(card, 10), Some(made), &[made], "made")?;
    shots
        .bench
        .update(|s, w, cx| s.session_intent(&SessionIntent::File(card, 0), w, cx))?;
    shots.take("file")?;
    // The next one, before it begins: once nothing is known, once its model.
    let told = sink(card, 1).work.can.clone();
    begin(shots, "Rain")?;
    shots
        .bench
        .update(|s, w, cx| s.begin_session(agent::Provider::Codex, w, cx))?;
    shots.take("begins-first")?;
    shots.bench.update(|s, _, cx| {
        s.working.has_told(agent::Provider::Codex, told, "GPT-6.3");
        cx.notify();
    })?;
    shots.take("begins")?;
    minds(shots)
}

/// Who could do it: before a program said its models, and after.
fn minds(shots: &mut Shots) -> anyhow::Result<()> {
    let (ours_is, theirs_is) = (agent::Provider::Claude, agent::Provider::Codex);
    let can = |all: &[(&str, &str, &str)]| agent::Able {
        can: agent::Capabilities {
            models: all
                .iter()
                .map(|(id, label, about)| agent::ModelChoice {
                    id: (*id).into(),
                    label: (*label).into(),
                    about: (*about).into(),
                    efforts: vec![],
                })
                .collect(),
            efforts: ["low", "medium", "high"].map(Into::into).into(),
            ..Default::default()
        },
        model: Some(all[0].0.into()),
    };
    let ours = can(&[
        (
            "default",
            "Default (recommended)",
            "Opus 4.6 · Most capable for complex work",
        ),
        ("sonnet", "Sonnet", "Sonnet 4.6 · Best for everyday tasks"),
        ("haiku", "Haiku", "Haiku 4.5 · Fastest for quick answers"),
        ("opus", "Opus 4.6", "Most capable for complex work"),
        ("sonnet-4", "Sonnet 4", "For everyday tasks"),
        ("haiku-3-5", "Haiku 3.5", "Fast"),
    ]);
    let theirs = can(&[
        (
            "gpt-6.3-astra",
            "GPT-6.3-Astra",
            "Latest frontier model for coding.",
        ),
        (
            "gpt-6.2-sol",
            "GPT-6.2-Sol",
            "Fast, and a good fit for everyday work.",
        ),
    ]);
    for (known, name) in [(None, "minds-first"), (Some((ours, theirs)), "minds")] {
        begin(shots, "Rain")?;
        shots.bench.update(|s, w, cx| {
            s.working.forgets(&[ours_is.clone(), theirs_is.clone()]);
            if let Some((ours, theirs)) = known {
                s.working.can_now(&ours_is, ours, None);
                s.working.can_now(&theirs_is, theirs, None);
            }
            s.begin_session(ours_is.clone(), w, cx);
        })?;
        shots.take("minds-shut")?;
        shots.bench.update(|s, w, cx| s.show_minds(w, cx))?;
        std::thread::sleep(zephium_ui::tokens::motion::open() * 2);
        shots.take(name)?;
        if name == "minds" {
            let of = ours_is.clone();
            shots.bench.update(|s, _, cx| s.show_older(of, cx))?;
            shots.take("minds-older")?;
        }
        shots.bench.update(|s, w, cx| {
            s.shut_minds(w, cx);
            s.end_begin(w, cx)
        })?;
    }
    signs(shots)
}

/// One that nobody is signed in to: found out at once, signed in to, and
/// where that came to no end.
fn signs(shots: &mut Shots) -> anyhow::Result<()> {
    let provider = agent::Provider::Claude;
    begin(shots, "Rain at night")?;
    let card = CardId::from(4096);
    let command = agent::sign_in_command(&provider);
    for (now, name) in [
        (SignsIn::No, "signs-out"),
        (SignsIn::Now, "signs-in"),
        (SignsIn::Failed(command), "signs-failed"),
    ] {
        let mut work = Work::new(card, &provider, "Make it rain on the page", "rain");
        let will_be = shots.bench.update(|s, _, _| {
            s.working.will_be(&mut work, &provider);
            work
        })?;
        let mut work = will_be;
        work.mode = "Ask first".into();
        work.signs = now;
        work.sending = None;
        work.take(&agent::SessionEvent::State(agent::State::Failed(
            agent::Failure::SignedOut,
        )));
        tell(shots, Teller::of(work), None, &[], name)?;
    }
    Ok(())
}

/// A program that runs in its own window comes in with a task.
pub(super) fn guest(shots: &mut Shots) -> anyhow::Result<()> {
    use zephium_core::product::TaskState;
    use zephium_host::cards::outside::{TaskQuestion, Visited};
    use zephium_host::cards::runs::{Activity, Line, RunView};
    begin(shots, "Slugs")?;
    let base = "https://github.com/sindresorhus/slugify";
    let card = shots
        .bench
        .works("Which contractions slugify still cuts in two", &[], None)?;
    let run = shots
        .bench
        .read(|s| match s.run_cards().get(&card).map(|c| &c.kind) {
            Some(zephium_core::product::CardKind::AgentSession(run)) => Some(*run),
            _ => None,
        });
    let run = run.ok_or_else(|| anyhow::anyhow!("no run"))?;
    let scope = shots.bench.read(|s| s.store.scope().0);
    let key = zephium_host::cards::outside::Session { scope, card, run };
    let title = "Which contractions slugify still cuts in two";
    let told = Visited {
        key,
        who: "Pi".into(),
        title: title.into(),
        told: vec![],
        archived: false,
    };
    let at = shots.bench.read(|s| s.run_key(run));
    let at = at.ok_or_else(|| anyhow::anyhow!("no workspace"))?;
    let row = |live: bool| {
        let mut row = RunView::new(at, title.into());
        (row.live, row.by) = (live, Some("Pi".into()));
        row
    };
    let line = |after: usize, words: &str| Line {
        after,
        yours: false,
        words: words.into(),
    };
    let show = |shots: &mut Shots, row: RunView, asked, with: &[CardId], name: &str| {
        let told = told.clone();
        shots.bench.update(|s, _, cx| {
            s.session_layer.update(cx, |l, _| l.hold_still(0.7));
            s.pretend_visit(told, row, asked, cx);
            s.quiet(cx);
        })?;
        let mut seen = with.to_vec();
        seen.push(card);
        frame(shots, &seen, 1.)?;
        shots.take(name)
    };
    let mut first = row(true);
    first.told = vec![line(0, "Looking at the task")];
    show(shots, first.clone(), None, &[], "1")?;
    let issue = put(
        shots,
        page(&format!("{base}/issues/80"), ISSUE),
        Origin::Agent(card),
    )?;
    let source = put(
        shots,
        page(
            &format!("{base}/blob/main/index.js"),
            "slugify/index.js at main",
        ),
        Origin::Agent(card),
    )?;
    picture(shots, issue, "issue")?;
    picture(shots, source, "source")?;
    first.activity = vec![Activity::Read(issue, 1)];
    first.told.push(line(
        0,
        "Reading the report first, then the rule it is about.",
    ));
    first.reading = Some(source);
    show(shots, first.clone(), None, &[], "10")?;
    first.reading = None;
    first.activity.push(Activity::Read(source, 2));
    let asked = TaskQuestion {
        id: run,
        run,
        client: run,
        workspace: at.workspace,
        words: "Should numbers such as 90’s be joined too?".into(),
        choices: vec!["Yes, join them".into(), "No, only words".into()],
        answered: false,
    };
    show(shots, first.clone(), Some(asked.clone()), &[], "60")?;
    show(
        shots,
        first.clone(),
        Some(asked),
        &[issue, source],
        "60-all",
    )?;
    first.live = false;
    first.state = TaskState::Done;
    first.told.push(line(2, "The rule asks for a space or the end after the apostrophe, so “Don’t!” is cut in two. It should only ask that no letter follows. The note beside the report has the line to change."));
    let left = note(
        shots,
        "Contractions before punctuation\n\nThe rule asks for a space or the end after the apostrophe, so Don't! is cut in two.\n\nIt should only ask that no letter follows.",
    )?;
    first.activity.push(Activity::Note(left));
    show(shots, first.clone(), None, &[], "end")?;
    show(shots, first, None, &[issue, source], "end-all")
}

/// What a coding agent waits for, in the bell and in its section.
pub(super) fn bell(shots: &mut Shots) -> anyhow::Result<()> {
    use crate::shell::places::{TaskRow, TaskState as At, TasksView};
    use zephium_core::product::{CardKind, Doer, Proof, WorkSpan, WorkState};
    use zephium_host::cards::outside::Visited;
    use zephium_host::cards::runs::RunView;
    begin(shots, "Low tide")?;
    let title = "Find what makes the sun jump";
    let card = shots.bench.works(title, &[], None)?;
    let kind = shots
        .bench
        .read(|s| s.run_cards().get(&card).map(|c| c.kind.clone()));
    let Some(CardKind::AgentSession(run)) = kind else {
        anyhow::bail!("no run");
    };
    let (scope, at) = shots.bench.read(|s| (s.store.scope().0, s.run_key(run)));
    let at = at.ok_or_else(|| anyhow::anyhow!("no workspace"))?;
    let told = Visited {
        key: zephium_host::cards::outside::Session { scope, card, run },
        who: "Codex".into(),
        title: title.into(),
        told: vec![],
        archived: false,
    };
    let option = |native: &str, kind| agent::RequestOption {
        native: native.into(),
        kind,
        label: native.into(),
    };
    let request = agent::Request {
        id: agent::RequestId("1".into()),
        item: None,
        kind: agent::RequestKind::Command {
            command: r#"/bin/zsh -lc "rg -n sunset src""#.into(),
            cwd: "/Users/ada/low-tide".into(),
            reason: None,
            alone: true,
        },
        options: vec![
            option("once", agent::OptionKind::AllowOnce),
            option("no", agent::OptionKind::Deny),
        ],
    };
    shots.bench.update(|s, _, cx| {
        s.set_travel(Duration::ZERO, cx);
        let mut row = RunView::new(at, title.into());
        (row.live, row.by) = (true, Some("Codex".into()));
        s.pretend_visit(told, row, None, cx);
        s.session_layer.update(cx, |l, cx| {
            l.hold_still(0.7);
            let asks = |w: &mut Work| {
                w.visitor = false;
                w.take(&agent::SessionEvent::State(agent::State::NeedsYou {
                    turn: None,
                }));
                w.asks(request, Some(std::path::Path::new("/Users/ada/low-tide")));
            };
            l.change(card, asks, cx);
        });
        s.place_sessions(cx);
        s.tell_sessions(cx);
        s.quiet(cx);
    })?;
    frame(shots, &[card], 1.)?;
    shots.bench.update(|s, _, cx| {
        let row = TaskRow {
            agent: true,
            run: true,
            workspace: Some((at.workspace, "Low tide".into())),
            ..TaskRow::new(run, title.to_owned(), At::Waiting)
        };
        s.work.spans = vec![WorkSpan {
            workspace: Some(at.workspace),
            source: Proof::Run(run),
            title: title.into(),
            line: String::new(),
            state: WorkState::NeedsYou,
            all_day: false,
            start_ms: 0,
            end_ms: None,
            doer: Doer::Coding {
                agent: r#""codex""#.into(),
                folder: "/Users/ada/low-tide".into(),
            },
        }];
        let tasks = vec![row];
        let outside = vec![];
        s.set_tasks(TasksView { tasks, outside }, cx);
        s.show_bell(cx);
        s.quiet(cx);
    })?;
    shots.take("1")
}

/// What a coding agent put up as parts, behind the piece of work they are of.
pub(super) fn parts(shots: &mut Shots) -> anyhow::Result<()> {
    use zephium_core::product::{CardKind, ResourceId, TaskState};
    use zephium_host::cards::outside::Visited;
    use zephium_host::cards::runs::{Activity, Document, Line, RunView};
    begin(shots, "Slugs")?;
    let title = "Why slugify cuts contractions in two";
    let card = shots.bench.works(title, &[], None)?;
    let kind = shots
        .bench
        .read(|s| s.run_cards().get(&card).map(|c| c.kind.clone()));
    let Some(CardKind::AgentSession(run)) = kind else {
        anyhow::bail!("no run");
    };
    let (scope, at) = shots.bench.read(|s| (s.store.scope().0, s.run_key(run)));
    let at = at.ok_or_else(|| anyhow::anyhow!("no workspace"))?;
    let told = Visited {
        key: zephium_host::cards::outside::Session { scope, card, run },
        who: "Codex".into(),
        title: title.into(),
        told: vec![],
        archived: false,
    };
    let answer = CardId::from(2048);
    shots.bench.update(|s, _, _| {
        let state = std::sync::Arc::make_mut(&mut s.store.state);
        let canvas = std::sync::Arc::make_mut(&mut state.canvas);
        if let Some(of) = canvas.run_cards.get(&card).cloned() {
            let made = zephium_core::product::Card {
                id: answer,
                kind: CardKind::Answer(ResourceId::generate()),
                origin: zephium_core::product::Origin::Agent(card),
                ..of
            };
            std::sync::Arc::make_mut(&mut canvas.run_cards).insert(answer, made);
        }
    })?;

    let rules = serde_json::json!({"calls": [["compare", {
        "id": "rules", "title": "What becomes of a title",
        "items": [
            {"id": "now", "name": "The rule today", "facts": {
                "Don't!": "don-t", "it's, then": "it-s-then", "90's": "90-s", "Rows it breaks": "7"}},
            {"id": "next", "name": "No letter may follow", "facts": {
                "Don't!": "dont", "it's, then": "its-then", "90's": "90-s", "Rows it breaks": "1"}}],
        "by": [{"name": "Don't!"}, {"name": "it's, then"}, {"name": "90's"},
            {"name": "Rows it breaks", "better": "less"}]}]]});
    let way = serde_json::json!({"calls": [["works", {
        "id": "way", "title": "The way of a title",
        "parts": [
            {"id": "title", "name": "The title", "what": "As it was written"},
            {"id": "split", "name": "Decamelize", "what": "Parts words that were joined"},
            {"id": "join", "name": "Contractions", "what": "Takes out the apostrophe"},
            {"id": "cut", "name": "Separate", "what": "Puts a dash for every other sign"},
            {"id": "slug", "name": "The slug", "what": "What stands in the address"}],
        "ways": [
            {"from": "title", "to": "split", "says": "it"},
            {"from": "split", "to": "join", "says": "words"},
            {"from": "join", "to": "cut", "says": "joined"},
            {"from": "cut", "to": "slug", "says": "small"}],
        "steps": [
            {"at": "title", "says": "A title comes in as somebody wrote it", "holds": "Don't!"},
            {"at": "join", "says": "The rule wants a space or the end after the t. Here a sign follows, so it does nothing", "holds": "Don't!"},
            {"at": "cut", "says": "So the apostrophe becomes a dash like any other sign", "holds": "don-t"}]}]]});
    let first = super::blocks::made_of("rules", &rules)?;
    let mut both = first.clone();
    both.extend(super::blocks::made_of("way", &way)?);
    let says = "# One sign after the t is enough to cut a word in two\n\nWith the new rule six of seven titles come out right.";
    let row = |live: bool, parts: Option<Vec<_>>| -> anyhow::Result<RunView> {
        let mut row = RunView::new(at, title.into());
        (row.live, row.by) = (live, Some("Codex".into()));
        let words = match live {
            true => "Trying both rules on the titles of the tests.",
            false => "Both rules are up there side by side. The new one leaves only numbers such as 90's.",
        };
        row.told = vec![Line {
            after: 0,
            yours: false,
            words: words.into(),
        }];
        if let Some(parts) = parts {
            let doc = Document::made_up(says, parts, &[]);
            let doc = doc.map_err(|e| anyhow::anyhow!("{e:?}"))?;
            row.document = Some(std::sync::Arc::new(doc));
            row.answer = Some(answer);
            row.activity.push(Activity::Answer(answer));
        }
        if !live {
            row.state = TaskState::Done;
        }
        Ok(row)
    };
    let show = |shots: &mut Shots, row: RunView, name: &str| {
        let told = told.clone();
        shots.bench.update(|s, _, cx| {
            s.session_layer.update(cx, |l, _| l.hold_still(0.7));
            s.pretend_visit(told, row, None, cx);
            s.tell_parts(cx);
            s.quiet(cx);
        })?;
        frame(shots, &[card], 1.)?;
        shots.bench.update(|s, _, cx| s.show_all(cx))?;
        shots.take(name)
    };
    show(shots, row(true, None)?, "01-works")?;
    show(shots, row(true, Some(first))?, "02-first-part")?;
    show(shots, row(false, Some(both))?, "03-both")
}
