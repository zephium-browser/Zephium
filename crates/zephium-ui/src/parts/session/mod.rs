//! The work of a coding agent. It is a thing on the canvas like the others:
//! no card goes around the whole of it, and nothing in it is coloured but
//! what waits for the person.

mod asked;
mod changes;
mod code;
mod head;
mod steps;

pub use asked::{Answered, Asked};
pub use changes::{Changed, ChangedFile, Changes, Counts, DiffKind, DiffLine, DiffLines};
pub use code::{inks, Told};
pub use head::{Badge, Head, Mark, Plate};
pub use steps::{Step, Steps};

pub use super::answer::Scale;
