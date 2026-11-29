pub mod api;
pub mod auth;
pub mod model;
pub mod rate;
pub mod transport;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Offline,
    OutcomeUnknown,
    SignedOut,
    NotFound,
    Forbidden,
    Rate(i64),
    Invalid,
    Unavailable,
    Pending,
    Declined,
    Expired,
    Vault(zephium_credentials::VaultError),
}

#[cfg(test)]
mod github_tests;
