//! The window itself: the line of tools, the card in each of its states and
//! on its way, the corners, the bar over a page and the agent beside it.

use super::*;
use crate::shell::downloads::{Downloading, Got};
use crate::shell::places::{Outcome, Panel, TaskRow, TaskState, TasksView};
use crate::shell::tools::Tool;
use zephium_core::product::AppAction;
use zephium_core::time::{BucketTime, Overview, SiteTime, TimeReport};

const LONG: &str = "A very long name for a workspace about moving house";

pub(super) fn works(workspace: Option<(WorkspaceId, gpui::SharedString)>) -> TasksView {
    let run = |id: u128, title: &str, state, detail: &str| TaskRow {
        run: true,
        agent: true,
        detail: detail.to_owned().into(),
        workspace: workspace.clone(),
        ..TaskRow::new(id.into(), title.to_owned(), state)
    };
    TasksView {
        tasks: vec![
            run(
                1,
                "Checking prices",
                TaskState::Running,
                "Reading rtings.com, 3 of 6",
            ),
            run(
                2,
                "Fix the split view",
                TaskState::Waiting,
                "Wants to run the tests",
            ),
            TaskRow {
                fresh: true,
                outcome: Some(Outcome {
                    came: None,
                    pictured: false,
                    line: "Three flats fit, two with a balcony".into(),
                    picture: None,
                    ended_ms: None,
                    when: Some("09:12".into()),
                }),
                ..run(3, "Flats near Alfama", TaskState::Done, "")
            },
        ],
        outside: vec![],
    }
}

/// A day of browsing.
fn hours() -> Overview {
    let minute = 60_000;
    let day = [
        0, 0, 0, 0, 0, 0, 0, 4, 18, 37, 48, 23, 6, 16, 41, 17, 0, 0, 0, 0, 0, 0, 0, 0,
    ];
    let sites = [
        ("wikipedia.org", 83),
        ("github.com", 71),
        ("mail.google.com", 56),
    ];
    Overview {
        report: TimeReport {
            buckets: day
                .map(|m| BucketTime {
                    browse_ms: m * minute,
                    work_ms: 0,
                })
                .to_vec(),
            sites: sites
                .map(|(site, m)| SiteTime {
                    site: site.into(),
                    spent_ms: m * minute,
                    opens: 2,
                    series: vec![],
                })
                .to_vec(),
            ..Default::default()
        },
        last_week: 184 * minute,
        workspaces: vec![
            ("Headphones".into(), 190 * minute),
            ("Tokyo in January".into(), 20 * minute),
        ],
        focused_today: 25 * minute,
        ..Default::default()
    }
}

fn workspace(shots: &mut Shots, name: &str) -> anyhow::Result<()> {
    let n = shots.bench.read(|s| s.workspace_names().count());
    let edit = crate::model::Ask::Edit(Intent::CreateWorkspace(name.into()));
    shots
        .bench
        .update(|s, _, _| s.then(edit, Shell::switched))?;
    shots.bench.settle(
        |_| true,
        |s| s.workspace_names().count() == n + 1 && s.waiting_edits.borrow().is_empty(),
    )
}

pub(super) fn fill(shots: &mut Shots) -> anyhow::Result<()> {
    workspace(shots, "Tokyo in January")?;
    workspace(shots, LONG)?;
    workspace(shots, "Headphones")?;
    field::pages(shots)?;
    shots
        .bench
        .update(|s, _, _| s.new_note("What matters".into()))?;
    shots
        .bench
        .settle(|_| true, |s| s.waiting_edits.borrow().is_empty())?;
    let pages: Vec<_> = shots
        .bench
        .read(|s| s.cards().iter().map(|c| c.id).take(2).collect());
    for id in pages {
        let n = shots.bench.read(|s| s.store.state.places.apps.len());
        shots
            .bench
            .update(|s, _, _| s.enqueue(crate::model::Ask::App(AppAction::Make(id))))?;
        shots
            .bench
            .settle(|_| true, |s| s.store.state.places.apps.len() > n)?;
    }
    shots.bench.update(|s, w, cx| {
        s.go_back(w, cx);
        let here = s.workspace().map(|w| (w, "Headphones".into()));
        s.set_tasks(works(here), cx);
        s.set_downloads(
            vec![Downloading {
                at: 0,
                id: "a".into(),
                name: "Flight to Tokyo.pdf".into(),
                site: "ana.co.jp".into(),
                received: 0,
                total: None,
                got: Got::Done,
                insecure: false,
            }],
            cx,
        );
        s.show_all(cx);
    })
}

pub(super) fn tell(
    shots: &mut Shots,
    step: impl FnOnce(&mut Shell, &mut Window, &mut Context<Shell>),
) -> anyhow::Result<()> {
    shots.bench.update(|s, w, cx| {
        step(s, w, cx);
        // What the store holds has come in between.
        let life = std::env::var("ZEPHIUM_LIFE").is_ok_and(|size| !size.is_empty());
        if !life && s.workspace_names().count() > 1 {
            let here = s.workspace().map(|w| (w, "Headphones".into()));
            s.set_tasks(works(here), cx);
        }
        s.quiet(cx);
        cx.notify();
    })
}

pub(super) fn scenes(shots: &mut Shots) -> anyhow::Result<()> {
    tell(shots, |_, _, _| ())?;
    shots.take("00-first-use")?;
    fill(shots)?;
    tell(shots, |_, _, _| ())?;
    shots.take("01-kept")?;
    let page = shots.bench.read(|s| {
        let page = |c: &&std::sync::Arc<crate::model::Card>| matches!(c.kind, CardKind::Page(_));
        s.cards().iter().find(page).map(|c| c.id)
    });
    let page = page.ok_or_else(|| anyhow::anyhow!("no page"))?;
    tell(shots, |s, w, cx| s.open_card(page, w, cx))?;
    shots.take("02-kept-page")?;
    // The page makes room for the card, and takes it again.
    tell(shots, |s, _, cx| s.keep_card(false, cx))?;
    shots.film("03-hiding", 7)?;
    shots.take("04-hidden")?;
    // The card slides over the page and away.
    tell(shots, |s, w, cx| s.show_tool(Tool::Home, w, cx))?;
    shots.film("05-coming", 8)?;
    shots.take("06-over-page")?;
    tell(shots, |s, _, cx| {
        s.go_in(cx);
    })?;
    shots.film("07-going", 6)?;
    // It turns round on its way.
    tell(shots, |s, w, cx| s.show_tool(Tool::Home, w, cx))?;
    shots.film("08-turning-a", 3)?;
    tell(shots, |s, _, cx| {
        s.go_in(cx);
    })?;
    shots.film("08-turning-b", 4)?;
    tell(shots, |s, _, cx| s.show_bell(cx))?;
    shots.take("09-bell-over-page")?;
    tell(shots, |s, _, cx| s.keep_card(true, cx))?;
    shots.film("10-keeping", 6)?;
    shots.take("11-bell-kept")?;
    tell(shots, |s, w, cx| {
        s.show_tool(Tool::Home, w, cx);
        s.pin_tool(Tool::History, cx);
        s.toggle_talk(w, cx);
    })?;
    shots.film("12-agent", 7)?;
    shots.take("13-agent")?;
    tell(shots, |s, _, cx| s.keep_card(false, cx))?;
    shots.take("14-agent-hidden")?;
    tell(shots, |s, w, cx| s.go_back(w, cx))?;
    shots.take("15-agent-canvas")?;
    tell(shots, |s, w, cx| {
        s.toggle_talk(w, cx);
        s.keep_card(true, cx);
    })?;
    shots.take("16-canvas")?;
    tell(shots, |s, _, _| s.chrome = Chrome::Windows)?;
    shots.take("17-windows-canvas")?;
    tell(shots, |s, w, cx| {
        s.open_card(page, w, cx);
        s.keep_card(false, cx);
    })?;
    shots.take("18-windows-hidden")?;
    tell(shots, |s, w, cx| s.toggle_talk(w, cx))?;
    shots.take("19-windows-agent")?;
    tell(shots, |s, w, cx| {
        s.toggle_talk(w, cx);
        s.chrome = Chrome::Mac;
        s.bring(Panel::Time, cx);
    })?;
    shots.rest()?;
    tell(shots, |s, _, cx| s.present_time(hours(), cx))?;
    shots.take("20-time-over-page")?;
    tell(shots, |s, _, cx| s.keep_card(true, cx))?;
    shots.take("21-time-kept")?;
    tell(shots, |s, _, cx| s.split_panel(Panel::Time, cx))?;
    shots.film("22-time-grows", 6)?;
    shots.rest()?;
    tell(shots, |s, _, cx| s.present_time(hours(), cx))?;
    shots.take("23-time-whole")?;
    tell(shots, |s, _, cx| s.bring(Panel::Notes, cx))?;
    shots.take("24-notes-beside-time")?;
    tell(shots, |s, w, cx| {
        s.show_panel(None, cx);
        s.show_tool(Tool::Home, w, cx);
        s.store.link.private = true;
    })?;
    shots.take("25-private")
}

/// All that has to share a small window: the agent at the right, the open
/// field, a page that waits for an answer, and something that comes in. In
/// both kinds of window.
pub(super) fn narrow(shots: &mut Shots) -> anyhow::Result<()> {
    fill(shots)?;
    let coming = |at: u64| Downloading {
        at: 0,
        id: "b".into(),
        name: "Floor plan of the whole house.pdf".into(),
        site: "example.com".into(),
        received: at,
        total: Some(48_000_000),
        got: Got::Coming,
        insecure: false,
    };
    let page = shots.bench.read(|s| {
        let page = |c: &&std::sync::Arc<crate::model::Card>| matches!(c.kind, CardKind::Page(_));
        s.cards().iter().find(page).map(|c| c.id)
    });
    let page = page.ok_or_else(|| anyhow::anyhow!("no page"))?;
    for (word, chrome) in [("mac", Chrome::Mac), ("windows", Chrome::Windows)] {
        tell(shots, |s, _, cx| {
            s.chrome = chrome;
            s.keep_card(false, cx);
            s.set_downloads(vec![coming(12_000_000)], cx);
        })?;
        shots.take(&format!("{word}-1-canvas"))?;
        tell(shots, |s, w, cx| s.toggle_talk(w, cx))?;
        shots.take(&format!("{word}-2-agent"))?;
        tell(shots, |s, w, cx| s.open_card(page, w, cx))?;
        let it_is_there = |s: &mut Shell, _: &mut Window, cx: &mut Context<Shell>| {
            let state = zephium_host::contract::PageState {
                url: "https://en.wikipedia.org/wiki/Whiplash_(2014_film)".into(),
                ..Default::default()
            };
            let frame = std::sync::Arc::make_mut(&mut s.store.state);
            let pages = std::sync::Arc::make_mut(&mut frame.pages);
            pages.cards.insert(page, state.into());
            cx.notify();
        };
        tell(shots, it_is_there)?;
        shots.take(&format!("{word}-3-page"))?;
        tell(shots, |s, w, cx| {
            it_is_there(s, w, cx);
            s.wait_on(page, w, cx)
        })?;
        shots.take(&format!("{word}-4-waits"))?;
        tell(shots, |s, w, cx| {
            s.go_back(w, cx);
            s.new_field(w, cx);
        })?;
        shots.take(&format!("{word}-5-field"))?;
        tell(shots, |s, _, cx| {
            s.field.agent = Some(true);
            s.suggest(cx);
        })?;
        shots.take(&format!("{word}-6-field-agent"))?;
        tell(shots, |s, w, cx| {
            s.field.agent = None;
            s.field.close(w, cx);
            s.toggle_talk(w, cx);
            s.keep_card(true, cx);
        })?;
        shots.take(&format!("{word}-7-sidebar"))?;
    }
    Ok(())
}
