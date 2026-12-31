//! A conversation with an agent, whoever it is: how what is said comes onto
//! the screen, the rows it stands in, and the place where one speaks with
//! one's own.

pub(super) mod ask;
pub(super) mod dialogue;
mod gist;
pub(super) mod heard;
mod looks;
mod moves;
pub(super) mod pace;
pub(super) mod page;
mod place;
pub(super) mod point;
mod points;
mod reads;
pub(super) mod rows;
mod said;
mod soft;
mod start;
mod told;
mod wears;

#[cfg(test)]
mod tests;
