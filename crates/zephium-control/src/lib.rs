//! How other programs work with Zephium: one table of commands, one local
//! server, a command line and a tool server in front of it.
pub mod auth;
pub mod catalog;
pub mod client;
pub mod files;
pub mod grants;
mod issuer;
mod limits;
pub mod mcp;
pub mod ports;
pub mod registry;
pub mod reply;
pub mod server;
#[cfg(any(test, feature = "test-support"))]
pub mod testing;
#[cfg(test)]
mod tests;
pub mod transport;
pub mod wire;
