// Modified by Longbridge for gpui-fast.
//! Tests of [`crate::fast::misc::idle_frame_power`].

use crate::{Context, IntoElement, Render, RequestFrameOptions, TestAppContext, Window, div};

struct EmptyView;

impl Render for EmptyView {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

/// A display link delivers a frame request on every refresh. One that finds
/// nothing to draw must not query the system's thermal state.
#[crate::test]
fn idle_frame_requests_skip_the_power_state(cx: &mut TestAppContext) {
    let window = cx.add_window(|_, _| EmptyView);
    let platform_window = cx.test_window(window.into());
    platform_window.simulate_frame_request(RequestFrameOptions::default());
    let queries = cx.test_platform.fast_thermal_state_queries.get();
    for _ in 0..10 {
        platform_window.simulate_frame_request(RequestFrameOptions::default());
    }
    assert_eq!(cx.test_platform.fast_thermal_state_queries.get(), queries);

    window.update(cx, |_, window, _| window.refresh()).unwrap();
    platform_window.simulate_frame_request(RequestFrameOptions::default());
    assert_eq!(
        cx.test_platform.fast_thermal_state_queries.get(),
        queries + 1
    );
}
