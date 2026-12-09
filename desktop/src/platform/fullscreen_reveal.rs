//! Whether the corner controls stay revealed in macOS fullscreen.
//!
//! AppKit hides the traffic lights when a window enters fullscreen and shows
//! them again only while the pointer is in the top-left region. The controls
//! Zephium draws in their place must follow that pointer, not a one-shot
//! entrance animation: they appear as soon as the pointer enters the corner
//! and stay there however long it lingers. They go only when the pointer
//! leaves. This is the state behind those decisions, independent of AppKit so
//! the behaviour can be tested off macOS.

use std::cell::Cell;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum PointerRoute {
    CornerReveal(bool),
    Light(bool),
}

#[derive(Default)]
pub(crate) struct FullscreenReveal {
    fullscreen: Cell<bool>,
    inside: Cell<bool>,
    /// WillExitFullScreen has hidden the native buttons but DidExit has not
    /// laid the titlebar out again. No corner callback may change opacity in
    /// this window: the buttons must stay hidden until the final restore.
    exiting: Cell<bool>,
}

impl FullscreenReveal {
    /// Fullscreen tracking areas own the corner only while normal hover is
    /// suspended. Both entering and leaving retain their pointer direction.
    pub(crate) fn pointer_route(suspended: bool, inside: bool) -> PointerRoute {
        if suspended {
            PointerRoute::CornerReveal(inside)
        } else {
            PointerRoute::Light(inside)
        }
    }

    /// Keep this short-circuit: ordinary repaints do not read reveal state.
    pub(crate) fn draw_suppressed(&self, suspended: bool) -> bool {
        suspended && !self.visible()
    }

    pub(crate) fn fade_duration(reduce_motion: bool, animated_seconds: f64) -> f64 {
        if reduce_motion {
            0.0
        } else {
            animated_seconds
        }
    }

    /// Applies a fullscreen transition. Entry reads the initial pointer once;
    /// the non-suspended path only cleans up and never reads the pointer.
    pub(crate) fn transition(
        &self,
        fullscreen: bool,
        initial_pointer_inside: impl FnOnce() -> bool,
    ) {
        self.set_fullscreen(fullscreen);
        if fullscreen {
            self.pointer(initial_pointer_inside());
        }
    }

    /// Fullscreen begins or ends. Either way the old corner state is stale:
    /// a pointer already in the corner is rediscovered from its position.
    fn set_fullscreen(&self, fullscreen: bool) {
        self.fullscreen.set(fullscreen);
        self.inside.set(false);
        self.exiting.set(false);
    }

    /// The window is between WillExitFullScreen and DidExitFullScreen. Set
    /// the barrier before hiding native controls so a synchronous tracking
    /// callback cannot start another fade during that work.
    pub(crate) fn begin_exit(&self, hide_controls: impl FnOnce()) {
        self.exiting.set(true);
        self.inside.set(false);
        hide_controls();
    }

    pub(crate) fn exiting(&self) -> bool {
        self.exiting.get()
    }

    /// The pointer entered or left the top-left region.
    pub(crate) fn pointer(&self, inside: bool) {
        if !self.exiting.get() {
            self.inside.set(self.fullscreen.get() && inside);
        }
    }

    /// Whether the controls must be visible now. There is deliberately no
    /// timer that hides them while the pointer remains inside.
    pub(crate) fn visible(&self) -> bool {
        !self.exiting.get() && self.fullscreen.get() && self.inside.get()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_corner_reveal_only_exists_in_fullscreen() {
        let reveal = FullscreenReveal::default();
        reveal.pointer(true);
        assert!(!reveal.visible(), "in a normal window AppKit owns them");
        reveal.transition(true, || false);
        assert!(!reveal.visible(), "an initial pointer outside stays hidden");
    }

    #[test]
    fn the_reveal_stays_as_long_as_the_pointer_stays_in_the_corner() {
        let reveal = FullscreenReveal::default();
        reveal.transition(true, || true);
        for _ in 0..1_000 {
            assert!(
                reveal.visible(),
                "no timer may hide them under a resting pointer"
            );
        }
    }

    #[test]
    fn leaving_the_corner_hides_the_reveal() {
        let reveal = FullscreenReveal::default();
        reveal.transition(true, || true);
        assert!(reveal.visible());
        reveal.pointer(false);
        assert!(!reveal.visible());
        reveal.pointer(false);
        assert!(!reveal.visible(), "repeated exits do not resurrect it");
    }

    #[test]
    fn suspended_enter_and_exit_use_corner_routing_instead_of_lighting() {
        for inside in [true, false] {
            assert_eq!(
                FullscreenReveal::pointer_route(true, inside),
                PointerRoute::CornerReveal(inside)
            );
            assert_eq!(
                FullscreenReveal::pointer_route(false, inside),
                PointerRoute::Light(inside)
            );
        }
    }

    #[test]
    fn drawing_is_suppressed_only_while_suspended_without_a_reveal() {
        let reveal = FullscreenReveal::default();
        assert!(!reveal.draw_suppressed(false));
        reveal.transition(true, || false);
        assert!(reveal.draw_suppressed(true));
        assert!(!reveal.draw_suppressed(false));
        reveal.pointer(true);
        assert!(!reveal.draw_suppressed(true));
        reveal.begin_exit(|| {});
        assert!(reveal.draw_suppressed(true));
    }

    #[test]
    fn fullscreen_entry_seeds_the_initial_pointer_exactly_once() {
        let reveal = FullscreenReveal::default();
        let reads = Cell::new(0);
        reveal.transition(true, || {
            reads.set(reads.get() + 1);
            true
        });
        assert_eq!(reads.get(), 1);
        assert!(reveal.visible(), "an initial pointer inside is revealed");

        reveal.transition(true, || {
            reads.set(reads.get() + 1);
            false
        });
        assert_eq!(reads.get(), 2);
        assert!(!reveal.visible(), "an initial pointer outside stays hidden");
    }

    #[test]
    fn reduce_motion_removes_the_corner_fade_duration() {
        assert_eq!(FullscreenReveal::fade_duration(true, 0.14), 0.0);
        assert_eq!(FullscreenReveal::fade_duration(false, 0.14), 0.14);
    }

    #[test]
    fn will_exit_sets_the_barrier_before_hiding_and_blocks_corner_callbacks() {
        let reveal = FullscreenReveal::default();
        reveal.transition(true, || true);
        assert!(reveal.visible());
        // WillExit -> hide native controls -> a tracking-area exit -> DidExit.
        let mut during_hide = None;
        reveal.begin_exit(|| {
            during_hide = Some((reveal.exiting(), reveal.visible()));
        });
        assert_eq!(
            during_hide,
            Some((true, false)),
            "the exit barrier precedes every native fade"
        );
        reveal.pointer(false);
        assert!(reveal.exiting());
        assert!(
            !reveal.visible(),
            "no corner fade during the exit animation"
        );
        // DidExit restores the ordinary controls and clears the barrier.
        reveal.transition(false, || panic!("exit cleanup must not read the pointer"));
        assert!(!reveal.exiting());
        reveal.transition(true, || false);
        assert!(!reveal.visible(), "the stale corner state is not replayed");
    }

    #[test]
    fn will_exit_suppresses_overlay_drawing_during_reentrant_corner_entry() {
        let reveal = FullscreenReveal::default();
        reveal.transition(true, || true);
        assert!(!reveal.draw_suppressed(true));

        reveal.begin_exit(|| {
            assert!(reveal.draw_suppressed(true));
            reveal.pointer(true);
            assert!(reveal.draw_suppressed(true));
        });
    }

    #[test]
    fn non_suspended_cleanup_clears_exit_without_a_pointer_read() {
        let reveal = FullscreenReveal::default();
        reveal.transition(true, || true);
        reveal.begin_exit(|| {});
        reveal.transition(false, || panic!("normal controls do not seed a reveal"));
        assert!(!reveal.visible());
        assert!(!reveal.exiting());
        reveal.pointer(true);
        assert!(
            !reveal.visible(),
            "normal hover cannot reveal fullscreen discs"
        );
        reveal.transition(true, || false);
        assert!(!reveal.visible(), "the old pointer state is not replayed");
    }
}
