use crate::{
    bounds, codex,
    locate::{self, Located},
    protocol::Link,
    *,
};
use serde_json::json;
use std::{path::PathBuf, time::Duration};
use tokio::sync::oneshot;

/// What does the same in a terminal, where it cannot be begun from here.
pub fn sign_in_command(provider: &Provider) -> Option<&'static str> {
    match provider {
        Provider::Codex => Some("codex login"),
        Provider::Claude => Some("claude auth login"),
        Provider::Acp { .. } => None,
    }
}

/// How often it is asked after its own end whether somebody is signed in now.
/// One that only said that it cannot ask here ends well too.
const ASKED_AFTER: u8 = 2;

/// Whether it says that somebody is signed in. That can be out of date: a
/// sign-in that ran out is only found out by asking a model.
async fn says_signed_in(loc: &Located) -> bool {
    let told = locate::probe(loc, &["auth", "status"]).await;
    let told = told.filter(|(ok, out, _)| *ok && out.len() <= bounds::PROBE);
    let told = told.and_then(|(_, out, _)| serde_json::from_slice::<serde_json::Value>(&out).ok());
    told.is_some_and(|told| told["loggedIn"] == true)
}

pub(crate) async fn sign_in(loc: Located, url: oneshot::Sender<String>) -> Result<(), Failure> {
    let spec = StartSpec {
        id: SessionId(ulid::Ulid::new()),
        provider: loc.provider.clone(),
        folder: locate::home().ok_or(Failure::FolderMissing)?,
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
        attachments_dir: PathBuf::new(),
    };
    match loc.provider {
        Provider::Codex => {
            let mut link = Link::open(&loc, &spec, (codex::args(&spec)?, vec![]), None).await?;
            let mut backlog = vec![];
            codex::initialize(&mut link, &mut backlog).await?;
            let result = link
                .call(
                    "account/login/start",
                    json!({"type":"chatgpt"}),
                    &mut backlog,
                )
                .await?;
            let raw = result["authUrl"]
                .as_str()
                .filter(|s| s.len() <= 8192)
                .ok_or(Failure::Protocol)?;
            let parsed = url::Url::parse(raw).map_err(|_| Failure::Protocol)?;
            if parsed.scheme() != "https"
                || !parsed.has_host()
                || !parsed.username().is_empty()
                || parsed.password().is_some()
            {
                return Err(Failure::Protocol);
            }
            let login = result["loginId"].as_str().ok_or(Failure::Protocol)?;
            url.send(raw.into()).map_err(|_| Failure::Protocol)?;
            let mut replay = backlog.into_iter();
            loop {
                let v = match replay.next() {
                    Some(v) => v,
                    None => link.next().await?.ok_or(Failure::SignedOut)?,
                };
                if v["method"] == "account/login/completed" && v["params"]["loginId"] == login {
                    return if v["params"]["success"] == true {
                        Ok(())
                    } else {
                        Err(Failure::SignedOut)
                    };
                }
            }
        }
        Provider::Claude => {
            drop(url);
            // Where it says so already, only its own end tells that it is done.
            let ran_out = says_signed_in(&loc).await;
            let mut cmd = loc.command(spec.folder);
            cmd.args.extend(["auth".into(), "login".into()]);
            let (mut process, input, mut output, mut error) = cmd.spawn_bounded().await?;
            drop(input);
            let drain = async move {
                let mut stdout_sink = tokio::io::sink();
                let mut stderr_sink = tokio::io::sink();
                let _ = tokio::join!(
                    tokio::io::copy(&mut output, &mut stdout_sink),
                    tokio::io::copy(&mut error, &mut stderr_sink)
                );
            };
            tokio::pin!(drain);
            let (mut exited, mut asked) = (false, 0);
            let mut drained = false;
            let mut interval = tokio::time::interval(Duration::from_secs(2));
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                tokio::select! {
                    _=&mut drain,if !drained=>drained=true,
                    result = process.exited(), if !exited => {
                        if !result?.success() {
                            return Err(Failure::SignedOut);
                        }
                        exited = true;
                    }
                    _ = interval.tick(), if exited || !ran_out => {
                        if says_signed_in(&loc).await {
                            return Ok(());
                        }
                        asked += u8::from(exited);
                        if asked == ASKED_AFTER {
                            return Err(Failure::SignedOut);
                        }
                    }
                }
            }
        }
        _ => Err(Failure::Protocol),
    }
}
