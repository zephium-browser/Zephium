//! The window after a month of use: run with `ZEPHIUM_LIFE=month`.
use super::*;
use crate::model::Title as _;
use crate::shell::places::Panel;

/// Goes to the workspace whose name begins so, and shows all that lies there.
fn workspace(shots: &mut Shots, name: &str, step: &str) -> anyhow::Result<()> {
    shots.bench.update(|s, w, cx| {
        let rows = &s.store.state.places.active;
        let found = rows.iter().find(|row| row.title().starts_with(name));
        if let Some(id) = found.map(|row| row.id) {
            s.show_panel(None, cx);
            s.enter_workspace(id, w, cx);
        }
    })?;
    shots.rest()?;
    shots.take(step)?;
    shots.bench.update(|s, _, cx| s.show_all(cx))?;
    shots.take(&format!("{step}-all"))
}

pub(super) fn screens(shots: &mut Shots) -> anyhow::Result<()> {
    shots.take("01-opens")?;
    shots.bench.update(|s, _, cx| s.show_all(cx))?;
    shots.take("02-today-all")?;
    workspace(shots, "Pottery", "03-film")?;
    workspace(shots, "Flat", "04-flat")?;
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
    Ok(())
}

/// The left side as it stands after some use: run with `ZEPHIUM_LIFE`.
pub(super) fn home(shots: &mut Shots) -> anyhow::Result<()> {
    shots.take("01-today")?;
    for (name, step) in [("Pottery", "02-film"), ("Flat", "03-flat")] {
        shots.bench.update(|s, w, cx| {
            let rows = &s.store.state.places.active;
            let found = rows.iter().find(|row| row.title().starts_with(name));
            if let Some(id) = found.map(|row| row.id) {
                s.enter_workspace(id, w, cx);
            }
        })?;
        shots.rest()?;
        shots.take(step)?;
    }
    shots.bench.update(|s, _, cx| {
        s.side.pretends = vec![(0, "news"), (2, "open"), (1, "open")];
        s.side.tells = vec![
            (
                0,
                "Ada Nowak: the proofs came back from the printer",
                "10:12",
            ),
            (2, "zephium/zephium: review asked for by Tom", "09:40"),
        ];
        cx.notify();
    })?;
    shots.take("04-told")?;
    shots.bench.update(|s, _, cx| {
        s.side.top = true;
        cx.notify();
    })?;
    shots.take("05-top")?;
    shots.bench.update(|s, w, cx| {
        s.side.top = false;
        let past = s.store.state.places.days.get(1).map(|day| day.workspace);
        if let Some(id) = past {
            s.enter_workspace(id, w, cx);
        }
    })?;
    shots.rest()?;
    shots.take("06-past-day")?;
    shots.bench.update(|s, _, cx| {
        s.side.list.scroll_to_bottom();
        cx.notify();
    })?;
    shots.take("07-end")
}
