//! Springs for things that move, fades for things that appear. Both can be
//! retargeted at any moment and both stop asking for frames once at rest.

pub use zephium_ui::motion::{Fade, Spring};

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn a_spring_settles_and_reduced_motion_jumps() {
        let mut s = Spring::new(0.);
        s.set(1., false);
        let start = Instant::now();
        while s.step() {
            std::thread::sleep(Duration::from_millis(4));
            assert!(start.elapsed() < Duration::from_secs(2));
        }
        assert_eq!(s.value(), 1.);
        s.set(0., true);
        assert_eq!(s.value(), 0.);
        assert!(!s.moving());
    }
}
