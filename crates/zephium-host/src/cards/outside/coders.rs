//! The coding agents on this computer that a step can be given to.
use std::path::PathBuf;

use zephium_agents::{installed, NativeConfig, Provider};
use zephium_product::{outside::coding, Doer, Error};

#[derive(Clone, Debug, PartialEq)]
pub struct Coder(Provider);

impl Coder {
    /// Only looks where they are kept. Nothing is started for it.
    pub fn here() -> Vec<Self> {
        installed(&NativeConfig::default())
            .into_iter()
            .map(Self)
            .collect()
    }
    /// The one that `Doer::Coding` names.
    pub fn of(agent: &str) -> Option<Self> {
        serde_json::from_str(agent).ok().map(Self)
    }
    /// The name people know it by.
    pub fn name(&self) -> String {
        match &self.0 {
            Provider::Claude => "Claude Code".into(),
            Provider::Codex => "Codex".into(),
            Provider::Acp { preset_or_custom } => {
                let mut letters = preset_or_custom.chars();
                let first = letters.next().into_iter().flat_map(char::to_uppercase);
                first.chain(letters).collect()
            }
        }
    }
    /// It works in this folder and nowhere else.
    pub fn takes(&self, folder: PathBuf) -> Result<Doer, Error> {
        coding(&self.0, folder)
    }
}
