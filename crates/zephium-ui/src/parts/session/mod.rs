//! The work of a coding agent. It is a thing on the canvas like the others,
//! framed as a page is, and nothing in it is coloured but what waits for the
//! person.

mod asked;
mod changes;
mod code;
mod head;
mod section;
mod steps;

pub use asked::{Answered, Asked};
pub use changes::{Changed, ChangedFile, Changes, Counts, DiffKind, DiffLine, DiffLines};
pub use code::{inks, Told};
pub use head::{Head, Mark, Plate};
pub use section::Section;
pub use steps::{Step, Steps};

pub use super::answer::Scale;
