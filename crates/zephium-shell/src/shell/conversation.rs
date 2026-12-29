//! A conversation with an agent, whoever it is: how what is said comes onto
//! the screen, the rows it stands in, and the place where one speaks with
//! one's own.

pub(super) mod ask;
pub(super) mod dialogue;
pub(super) mod pace;
pub(super) mod page;
pub(super) mod rows;
mod soft;
mod told;

#[cfg(test)]
mod tests;
