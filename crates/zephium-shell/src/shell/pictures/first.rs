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
