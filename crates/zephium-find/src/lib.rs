#![forbid(unsafe_code)]
//! What the words a person types lead to. The field in a window and the
//! launcher over other apps both ask here, so the same words find the same
//! things in the same order. Nothing here waits, reads a file or draws.

pub mod copied;
pub mod doing;
pub mod everywhere;
pub mod files;
pub mod fit;
pub mod habits;
pub mod list;
pub mod named;
pub mod pages;
pub mod steady;
pub mod words;

pub use everywhere::{everywhere, List};
pub use files::Files;
pub use habits::Habits;
pub use list::{Found, Sources, What};
pub use named::{Named, Thing};
pub use pages::Memory;
pub use steady::steady;
