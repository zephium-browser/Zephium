//! What a program can do, asked of it before anything is said to it. No talk
//! begins and no model is asked, so it costs the person nothing.

use crate::{claude, codex, locate, protocol::Link, *};
use serde_json::json;
use std::time::Duration;

/// Longer than this nobody waits to choose.
const WAIT: Duration = Duration::from_secs(20);

/// What was learnt of it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Able {
    pub can: Capabilities,
    /// The model it takes where nobody names one.
    pub model: Option<String>,
}

/// Asks the program on this computer. It works in an empty folder and is
/// gone with the answer. One that nobody is signed in to is not asked, so
/// that it never begins a sign-in because of this.
pub async fn able(config: &NativeConfig, provider: &Provider) -> Result<Able, Failure> {
    let asked = async {
        let loc = locate::inspect(config, provider).await;
        let loc = loc.ok_or(Failure::NotInstalled)?;
        if loc.below_floor {
            return Err(Failure::BelowFloor);
        }
        if !matches!(loc.signed_in, SignedIn::Yes(_)) {
            return Err(Failure::SignedOut);
        }
        let empty = tempfile::tempdir().map_err(|_| Failure::Storage)?;
        let folder = empty.path().canonicalize().map_err(|_| Failure::Storage)?;
        let spec = StartSpec {
            id: SessionId(ulid::Ulid::new()),
            provider: provider.clone(),
            folder,
            launch: Launch::New { prompt: None },
            model: None,
            effort: None,
            mode: ModeId("ask".into()),
            mcp: None,
            own_setup: false,
            #[cfg(target_os = "macos")]
            group_record: None,
            place: Default::default(),
            copy_of: None,
            attachments_dir: Default::default(),
        };
        let mut unread = vec![];
        match provider {
            Provider::Codex => {
                let args = codex::args(&spec)?;
                let mut link = Link::open(&loc, &spec, (args, vec![]), None).await?;
                codex::initialize(&mut link, &mut unread).await?;
                let list = json!({"limit":100});
                let list = link.call("model/list", list, &mut unread).await?;
                let own = json!({"cwd":spec.folder,"includeLayers":false});
                let own = link.call("config/read", own, &mut unread).await?;
                Ok(codex::able(&list, own["config"]["model"].as_str()))
            }
            Provider::Claude => {
                let native = NativeId(uuid::Uuid::new_v4().to_string());
                let mut args = claude::args(&spec, &native, false)?;
                args.extend(setup::claude(&spec)?);
                let mut link = Link::open(&loc, &spec, (args, vec![]), None).await?;
                let told = claude::initialize(&mut link, &mut unread).await?;
                let can = claude::can(&told["response"]["response"]);
                let own = can.models.iter().find(|m| m.id == claude::OWN);
                let model = own.map(|m| m.id.clone());
                Ok(Able { can, model })
            }
            // Those that speak the common way say it with the talk alone.
            Provider::Acp { .. } => Err(Failure::Protocol),
        }
    };
    tokio::time::timeout(WAIT, asked)
        .await
        .map_err(|_| Failure::Overloaded)?
}
