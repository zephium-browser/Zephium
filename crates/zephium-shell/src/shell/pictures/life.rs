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
