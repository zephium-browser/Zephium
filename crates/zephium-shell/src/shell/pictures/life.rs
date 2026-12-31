//! The window after a month of use: run with `ZEPHIUM_LIFE=month`.
use super::*;
use crate::model::Title as _;
use crate::shell::places::Panel;

/// The list of downloads comes from the web engine, which scenes do not have.
#[cfg(debug_assertions)]
fn downloads(shots: &mut Shots) -> anyhow::Result<()> {
    use crate::shell::downloads::{Downloading, Got};
    let now = jiff::Timestamp::now().as_second();
    let rows = zephium_host::life::FETCHED.iter().enumerate();
    let rows = rows.map(|(n, (name, source, bytes, ago))| Downloading {
        id: n.to_string().into(),
        name: (*name).into(),
        site: source.trim_start_matches("https://").to_owned().into(),
        received: if n == 0 { bytes / 3 } else { *bytes },
        total: Some(*bytes),
        got: match n {
            0 => Got::Paused,
            7 => Got::Stopped,
            _ => Got::Done,
        },
        insecure: false,
        at: now - i64::from(*ago) * 86_400 - 1800 - n as i64 * 60,
    });
    let mut rows: Vec<_> = rows.collect();
    rows.sort_by_key(|row| std::cmp::Reverse(row.at));
    shots.bench.update(|s, _, cx| s.set_downloads(rows, cx))
}

/// Pages show what was seen of them: scenes have no web engine.
pub(super) fn seen_pages(shots: &mut Shots) -> anyhow::Result<()> {
    let runtime = tokio::runtime::Handle::current();
    let pages = shots.bench.read(|s| {
        let of = |card: &std::sync::Arc<crate::model::Card>| {
            let url = s.store.address(card.id)?.to_owned();
            Some((card.id, s.store.link.page_picture(url)))
        };
        s.cards().iter().filter_map(of).collect::<Vec<_>>()
    });
    for (id, picture) in pages {
        let Some(picture) = runtime.block_on(picture) else {
            continue;
        };
        let picture = std::sync::Arc::new(crate::media::render(picture));
        shots
            .bench
            .update(|s, _, _| s.pages.borrow_mut().pictures.insert(id, picture))?;
    }
    Ok(())
}

/// Comes back to a workspace, looks at all of it and goes into one subject.
pub(super) fn returns(shots: &mut Shots) -> anyhow::Result<()> {
    shots.bench.update(|s, _, cx| s.quiet(cx))?;
    seen_pages(shots)?;
    shots.take("01-today")?;
    shots.bench.update(|s, _, cx| {
        s.quiet(cx);
        s.show_all(cx);
    })?;
    shots.rest()?;
    shots.take("02-today-all")?;
    for (name, step) in [
        ("Pottery", "03-film"),
        ("Flat", "04-flat"),
        ("Dad", "05-few"),
        ("Lamp", "06-one"),
    ] {
        workspace(shots, name, step)?;
        if name == "Dad" {
            asked_from_anywhere(shots)?;
        }
    }
    let known: Vec<String> = shots.bench.read(|s| {
        let pages = s.cards().iter();
        pages
            .filter_map(|c| Some(s.store.address(c.id)?.to_owned()))
            .collect()
    });
    shots.bench.update(|s, w, cx| s.create_workspace(w, cx))?;
    shots.rest()?;
    shots.take("07-new")?;
    // One page after the other by its address, each time back to the canvas.
    for (n, url) in known.into_iter().take(3).enumerate() {
        shots
            .bench
            .update(|s, _, _| s.open_page(url, crate::model::Origin::Field))?;
        shots.rest()?;
        shots.bench.update(|s, w, cx| s.go_back(w, cx))?;
        shots.rest()?;
        seen_pages(shots)?;
        shots.take(&format!("08-opened-{}", n + 1))?;
    }
    Ok(())
}

/// From all of it and from an open page a press leads to the question, and
/// where it is seen the press is free for the rest.
fn asked_from_anywhere(shots: &mut Shots) -> anyhow::Result<()> {
    anyhow::ensure!(shots.bench.update(|s, w, cx| s.go_to_asking(w, cx))?);
    shots.rest()?;
    anyhow::ensure!(!shots.bench.update(|s, w, cx| s.go_to_asking(w, cx))?);
    shots.bench.update(|s, w, cx| {
        let mut cards = s.cards().iter();
        let page = cards.find(|c| matches!(c.kind, CardKind::Page(_)));
        if let Some(page) = page.map(|card| card.id) {
            s.show_page(page, w, cx);
        }
    })?;
    shots.rest()?;
    anyhow::ensure!(shots.bench.read(|s| s.place.card().is_some()));
    anyhow::ensure!(shots.bench.update(|s, w, cx| s.go_to_asking(w, cx))?);
    shots.rest()?;
    shots.take("05-few-asked")
}

/// The way out to all of it, and the way into one subject.
pub(super) fn far(shots: &mut Shots) -> anyhow::Result<()> {
    shots.bench.update(|s, w, cx| {
        let rows = &s.store.state.places.active;
        let found = rows
            .iter()
            .rev()
            .find(|row| row.title().starts_with("Flat"));
        if let Some(id) = found.map(|row| row.id) {
            s.enter_workspace(id, w, cx);
        }
    })?;
    shots.rest()?;
    seen_pages(shots)?;
    shots.rest()?;
    shots.bench.update(|s, _, cx| {
        s.quiet(cx);
        s.show_all(cx);
    })?;
    shots.film("out", 12)?;
    shots.take("out-rests")?;
    shots.bench.update(|s, _, cx| {
        let rows = &s.rows.laid.rows;
        let to = rows.iter().rev().nth(3).map(|row| row.id);
        s.leave_covers(to, cx);
    })?;
    shots.film("in", 12)?;
    shots.take("in-rests")
}

/// Goes to the newest workspace whose name begins so, and shows all that lies
/// there.
fn workspace(shots: &mut Shots, name: &str, step: &str) -> anyhow::Result<()> {
    shots.bench.update(|s, w, cx| {
        let rows = &s.store.state.places.active;
        let found = rows.iter().rev().find(|row| row.title().starts_with(name));
        if let Some(id) = found.map(|row| row.id) {
            s.show_panel(None, cx);
            s.enter_workspace(id, w, cx);
        }
    })?;
    shots.rest()?;
    seen_pages(shots)?;
    shots.bench.update(|s, _, cx| s.quiet(cx))?;
    shots.take(step)?;
    shots.bench.update(|s, _, cx| s.show_all(cx))?;
    shots.rest()?;
    shots.take(&format!("{step}-all"))
}

pub(super) fn screens(shots: &mut Shots) -> anyhow::Result<()> {
    #[cfg(debug_assertions)]
    if std::env::var("ZEPHIUM_LIFE").is_ok_and(|size| !size.is_empty()) {
        downloads(shots)?;
    }
    shots.bench.update(|s, _, cx| s.quiet(cx))?;
    seen_pages(shots)?;
    shots.take("01-opens")?;
    shots.bench.update(|s, _, cx| {
        s.quiet(cx);
        s.show_all(cx);
    })?;
    shots.take("02-today-all")?;
    workspace(shots, "Pottery", "03-film")?;
    workspace(shots, "Flat", "04-flat")?;
    workspace(shots, "Tidepool", "04-project")?;
    for (step, panel) in [
        ("05-tasks", Panel::Tasks),
        ("06-notes", Panel::Notes),
        ("07-time", Panel::Time),
        ("08-bookmarks", Panel::Bookmarks),
        ("09-history", Panel::History),
        ("10-downloads", Panel::Downloads),
    ] {
        shots
            .bench
            .update(|s, _, cx| s.show_panel(Some(panel), cx))?;
        shots.take(step)?;
    }
    shots.bench.update(|s, w, cx| {
        s.show_panel(Some(Panel::Tasks), cx);
        s.show_runs(w, cx);
    })?;
    shots.take("11-agents-work")?;
    shots.bench.update(|s, _, cx| {
        s.show_panel(Some(Panel::Time), cx);
        s.show_time_spent(true, cx);
    })?;
    shots.rest()?;
    shots.take("12-time-spent")?;
    Ok(())
}
