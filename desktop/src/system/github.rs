use super::*;
use zephium_app::system::github_sync::{github_error, GithubSync, RemoteCommit, RemoteTaskChange};
use zephium_core::github::GithubError;
use zephium_github::{api::MergeMethod, Error};

struct Inbound;
impl RemoteCommit for Inbound {
    fn commit(&self, _: ProfileId, _: RemoteTaskChange<'_>) -> Result<(), Error> {
        // The cursor must never advance independently of the reducer effects.
        Err(Error::Unavailable)
    }
}

pub(super) fn native(
    profile: ProfileId,
    store: Arc<zephium_store::SqliteStore>,
) -> Result<GithubSync, Error> {
    GithubSync::native(profile, store, Arc::new(Inbound))
}

fn broker_error(e: Error) -> GithubErrorV1 {
    GithubErrorV1::Github {
        error: github_error(e),
    }
}

fn scoped(app: &AppHandle, profile: ProfileId) -> Result<(), GithubErrorV1> {
    current_scope(app, profile)
        .map(|_| ())
        .map_err(admission_error)
}

pub(super) fn admission_error(e: ResourceError) -> GithubErrorV1 {
    match e {
        ResourceError::Private => GithubErrorV1::Private,
        ResourceError::Invalid => GithubErrorV1::Github {
            error: GithubError::Invalid,
        },
        _ => GithubErrorV1::Unavailable,
    }
}

pub(super) async fn call(
    app: &AppHandle,
    profile: ProfileId,
    call: GithubCallV1,
    admission: tokio::sync::SemaphorePermit<'static>,
) -> Result<GithubReplyV1, GithubErrorV1> {
    let worker = workers::worker(app, profile)?;
    let mut closing = worker.closing();
    let run = || async {
        let sync = worker.sync().await?;
        let mut guard = sync.lock().await;
        scoped(app, profile)?;
        let reply = match call {
            GithubCallV1::Merge {
                item,
                generation,
                option,
                method,
            } => {
                let answer = MergeAnswer {
                    profile,
                    item,
                    generation,
                    option,
                };
                let (task, link) = answer.target().await?;
                let (method, name) = match method {
                    GithubMergeMethodV1::Merge => (MergeMethod::Merge, "merge"),
                    GithubMergeMethodV1::Squash => (MergeMethod::Squash, "squash"),
                    GithubMergeMethodV1::Rebase => (MergeMethod::Rebase, "rebase"),
                };
                let preview = guard
                    .prepare_merge(task, link, method)
                    .await
                    .map_err(broker_error)?;
                drop(guard);
                drop(admission);
                scoped(app, profile)?;
                let card = merge_card(preview.preview(), name)?;
                let control = app
                    .try_state::<Arc<ControlState>>()
                    .ok_or(GithubErrorV1::Unavailable)?;
                let decision = control
                    .needs
                    .confirm(profile, profile.to_string(), card)
                    .map_err(|_| GithubErrorV1::Unavailable)?;
                tokio::time::timeout(zephium_app::control::CONTROL_REQUEST_TIMEOUT, decision)
                    .await
                    .map_err(|_| GithubErrorV1::Expired)?
                    .map_err(|_| GithubErrorV1::Declined)?;
                let _permit = permit().map_err(admission_error)?;
                let mut guard = sync.lock().await;
                scoped(app, profile)?;
                if answer.target().await? != (task, link) {
                    return Err(broker_error(Error::Forbidden));
                }
                scoped(app, profile)?;
                guard
                    .submit_confirmed_merge(preview)
                    .await
                    .map_err(broker_error)?;
                workers::changed(app, profile);
                tauri::async_runtime::spawn_blocking(move || {
                    let store = store().ok_or(GithubErrorV1::Unavailable)?;
                    ProfileSystem {
                        store: &store,
                        profile,
                    }
                    .settle_confirmed_merge(item, &answer.generation, &answer.option)
                    .map_err(|_| GithubErrorV1::Unavailable)
                })
                .await
                .map_err(|_| GithubErrorV1::Unavailable)??;
                guard.person_call(GithubCallV1::Status).await
            }
            call => {
                let wake = matches!(
                    call,
                    GithubCallV1::PollDevice { .. }
                        | GithubCallV1::ImportGh
                        | GithubCallV1::Disconnect
                        | GithubCallV1::Resolve { .. }
                );
                let reply = guard.person_call(call).await;
                if wake && !matches!(reply, GithubReplyV1::Error { .. }) {
                    workers::changed(app, profile);
                }
                reply
            }
        };
        scoped(app, profile)?;
        within_budget(&reply)
            .then_some(reply)
            .ok_or(GithubErrorV1::Unavailable)
    };
    tokio::select! {
        biased;
        _=closing.wait_for(|v|*v)=> Err(GithubErrorV1::Unavailable),
        reply = run() => reply,
    }
}

#[derive(Clone)]
struct MergeAnswer {
    profile: ProfileId,
    item: ResourceId,
    generation: String,
    option: String,
}

impl MergeAnswer {
    async fn target(&self) -> Result<(ResourceId, ResourceId), GithubErrorV1> {
        let answer = self.clone();
        tauri::async_runtime::spawn_blocking(move || {
            let store = store().ok_or(GithubErrorV1::Unavailable)?;
            ProfileSystem {
                store: &store,
                profile: answer.profile,
            }
            .merge_target(answer.item, &answer.generation, &answer.option)
            .map_err(|_| broker_error(Error::Forbidden))?
            .ok_or_else(|| broker_error(Error::Invalid))
        })
        .await
        .map_err(|_| GithubErrorV1::Unavailable)?
    }
}

fn merge_card(
    preview: &zephium_github::api::PullPreview,
    method: &str,
) -> Result<zephium_ipc::control::ControlConfirmV1, GithubErrorV1> {
    let title = crate::menu_text::message("task_agent_merge_title", "Merge {title}?")
        .replace("{title}", &preview.title);
    let detail = format!("{title} · {} · {method}", preview.base);
    if detail.chars().count() > 512 || detail.chars().any(char::is_control) {
        return Err(broker_error(Error::Invalid));
    }
    Ok(zephium_ipc::control::ControlConfirmV1 {
        id: zephium_app::agent_sessions::new_id(),
        client_label: "GitHub".into(),
        action_label: crate::menu_text::message("task_agent_merge_title", "Merge {title}?")
            .replace("{title}", "PR"),
        detail,
        danger: true,
        created_at: zephium_github::api::now_ms().to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn merge_confirmation_binds_method_and_base_and_refuses_ambiguous_text() {
        let mut preview = zephium_github::api::PullPreview {
            title: "Ship fixes".into(),
            base: "release".into(),
            head: "a".repeat(40),
        };
        let card = merge_card(&preview, "squash").unwrap();
        assert!(card.danger);
        assert!(card.detail.contains("Ship fixes") && card.detail.ends_with("release · squash"));
        preview.title = "main\nother".into();
        assert!(merge_card(&preview, "merge").is_err());
    }
}
