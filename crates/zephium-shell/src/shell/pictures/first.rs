//! The first start.

use super::*;
use crate::shell::places::StartStep as Step;

pub(super) fn scenes(shots: &mut Shots) -> anyhow::Result<()> {
    for (name, step) in [
        ("bring", Step::Bring),
        ("apps", Step::Apps),
        ("try", Step::Try),
    ] {
        shots.bench.update(|s, _, cx| s.stage_start(step, cx))?;
        shots.take(name)?;
    }
    Ok(())
}

/// What was set up in another launcher comes over.
pub(super) fn exported(shots: &mut Shots) -> anyhow::Result<()> {
    let _keys = shots
        .bench
        .cx
        .update(|cx| crate::launcher::pretend(cx, Vec::new(), |_, _| {}));
    for step in [
        "asks", "locked", "wrong", "failed", "review", "open", "done",
    ] {
        shots
            .bench
            .update(|s, w, cx| s.picture_exported(step, w, cx))??;
        shots.take(step)?;
    }
    Ok(())
}

pub(super) fn upgrade(shots: &mut Shots) -> anyhow::Result<()> {
    use zephium_host::migration::{Migration, MigrationState::*};
    let all = Migration {
        folder: Some(shots.dir.clone()),
        profiles: 3,
        pages: 24,
        notes: 12,
        bookmarks: 327,
        visits: 18_942,
        ..Default::default()
    };
    let few = Migration {
        scripts: 2,
        unfinished: 1,
        ..all.clone()
    };
    let many = Migration {
        pages: 162,
        notes: 3_000,
        visits: 100_000,
        skipped_notes: 5,
        damaged_indexes: 1,
        extensions_to_reinstall: 3,
        rich_notes: 2,
        splits: 1,
        folders: 3,
        hidden: 2,
        ..few.clone()
    };
    shots.rest()?;
    for (name, state, open) in [
        ("none", Review(all), false),
        ("few", Review(few.clone()), false),
        ("few-open", Review(few), true),
        ("many", Review(many.clone()), false),
        ("result", Done(many), true),
    ] {
        shots
            .bench
            .update(|s, _, cx| s.stage_upgrade(state, open, cx))?;
        shots.take(name)?;
    }
    Ok(())
}
