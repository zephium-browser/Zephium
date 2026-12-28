//! Markdown notes stored as files the person owns.
#![forbid(unsafe_code)]

mod folder;
mod index;
pub mod legacy;
mod library;
mod markdown;
mod names;
mod service;
pub mod words;

pub use library::Library;
pub use markdown::paragraph;
pub use names::valid_path as valid_note_path;
pub use service::{Host, NoteService, SETTLE as WATCH_SETTLE};
