//! Springs for things that move, fades for things that appear, from the
//! interface's named motion.

pub use zephium_ui::motion::{Fade, Spring};

/// How often a page that asks the person something is looked at for whether it
/// goes on.
pub const LOOKS: std::time::Duration = std::time::Duration::from_millis(400);
