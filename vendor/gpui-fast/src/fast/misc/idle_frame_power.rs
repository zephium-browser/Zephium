// Modified by Longbridge for gpui-fast.
//! Idle frame requests skip the power state queries.
//!
//! A display link delivers a frame request on every refresh, and upstream
//! asks the system for the thermal state and power mode on each one. Only a
//! frame with demand is paced by them, so an idle tick skips both queries.

use anyhow::Context as _;
use gpui_util::ResultExt as _;

use crate::{AnyWindowHandle, AsyncApp, PowerMode, ThermalState};

/// The thermal state and power mode to pace a frame by, or `None` for a
/// request with nothing to draw (or when the window is gone).
pub(crate) fn power_state(
    has_frame_demand: bool,
    handle: AnyWindowHandle,
    cx: &mut AsyncApp,
) -> Option<(ThermalState, PowerMode)> {
    if !has_frame_demand {
        return None;
    }
    handle
        .update(cx, |_, _, cx| (cx.thermal_state(), cx.power_mode()))
        .with_context(|| {
            format!(
                "reading power state for frame request for window {:?}",
                handle.window_id()
            )
        })
        .log_err()
}

/// Counts a thermal state query on the test platform.
#[cfg(any(test, feature = "test-support"))]
pub(crate) fn count_query(queries: &std::cell::Cell<usize>) {
    queries.set(queries.get() + 1);
}
