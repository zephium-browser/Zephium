//! Every state of a live conversation, with its real words.
use super::*;
use crate::shell::voice::live::tests::{acting, happen, moments, unanswered};

pub(super) fn scenes(shots: &mut Shots) -> anyhow::Result<()> {
    let ended = |name: &str| name.starts_with('1') && name > "11-z";
    for (name, events) in moments() {
        if name.starts_with("01") || ended(name) {
            let _events = unanswered(shots.bench)?;
        }
        shots.bench.update(|s, w, cx| happen(s, events, w, cx))?;
        shots.take(name)?;
        if name.starts_with("05") {
            shots.bench.update(|s, _, cx| acting(s, cx))?;
            shots.take("05-acting")?;
        }
    }
    Ok(())
}
