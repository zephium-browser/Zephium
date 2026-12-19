//! Session records shared by the profile database and outside agents.
#![forbid(unsafe_code)]
pub mod agent_session;

/// The versioned envelope used to check the stored project page byte limit.
pub mod system {
    use serde::Serialize;
    #[derive(Serialize)]
    #[serde(tag = "kind", rename_all = "snake_case")]
    pub enum AreaReplyV1 {
        Projects {
            items: Vec<zephium_core::tasks::ProjectRef>,
            next: Option<zephium_core::ids::ResourceId>,
        },
    }
}
