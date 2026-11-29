use super::*;
use zephium_core::{
    resources::*,
    work::{environment::*, port::WorkReply, WorkCommandId},
};
use zephium_ipc::work::WorkCallV1;

pub async fn scope(shell: &crate::Handle) -> Result<Scope> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    if !shell.dispatch(crate::Command::ImportDestination {
        done: crate::ImportDestinationCompletion::new(move |s| {
            let _ = tx.send(s);
        }),
    }) {
        return Err(R::Busy);
    }
    rx.await.map_err(|_| R::Unavailable)?.ok_or(R::Private)
}

pub fn space_matches(scope: Scope, space: &str) -> Result<()> {
    if scope.space.to_string() == space {
        Ok(())
    } else {
        Err(R::NotFound)
    }
}

pub fn folder(path: &Path) -> Result<PathBuf> {
    let text = path.to_str().ok_or(R::Folder)?;
    if text.len() > 32768
        || !path.is_absolute()
        || text.starts_with("//")
        || text.starts_with(r"\\") && !text.starts_with(r"\\?\")
    {
        return Err(R::Folder);
    }
    #[cfg(windows)]
    if !local(path) {
        return Err(R::Folder);
    }
    let canonical = path.canonicalize().map_err(|_| R::Folder)?;
    if canonical.parent().is_none() || !canonical.is_dir() || !local(&canonical) {
        return Err(R::Folder);
    }
    Ok(canonical)
}

#[cfg(target_os = "macos")]
fn local(path: &Path) -> bool {
    use std::{ffi::CString, os::unix::ffi::OsStrExt};
    let Ok(path) = CString::new(path.as_os_str().as_bytes()) else {
        return false;
    };
    let mut info = std::mem::MaybeUninit::uninit();
    // statfs initializes the structure only on success.
    unsafe {
        libc::statfs(path.as_ptr(), info.as_mut_ptr()) == 0
            && info.assume_init().f_flags & libc::MNT_LOCAL as u32 != 0
    }
}
#[cfg(windows)]
fn local(path: &Path) -> bool {
    use std::path::{Component, Prefix};
    use windows::{core::PCWSTR, Win32::Storage::FileSystem::GetDriveTypeW};
    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return false;
    };
    let (Prefix::Disk(letter) | Prefix::VerbatimDisk(letter)) = prefix.kind() else {
        return false;
    };
    let root = [u16::from(letter), 58, 92, 0];
    matches!(
        unsafe { GetDriveTypeW(PCWSTR(root.as_ptr())) },
        2 | 3 | 5 | 6
    )
}
#[cfg(not(any(windows, target_os = "macos")))]
fn local(_: &Path) -> bool {
    false
}

pub fn mode(provider: &ProviderSel, value: &str, confirm: bool) -> Result<()> {
    let full = matches!(
        value,
        "full" | "full_access" | "full-access" | "danger-full-access" | "bypassPermissions"
    );
    if full && !confirm {
        return Err(R::FullAccessConfirmationRequired);
    }
    let valid = match provider {
        ProviderSel::Codex => matches!(
            value,
            "ask"
                | "read_only"
                | "read-only"
                | "workspace-write"
                | "full"
                | "full_access"
                | "full-access"
                | "danger-full-access"
        ),
        ProviderSel::Claude => matches!(
            value,
            "ask"
                | "default"
                | "edits"
                | "acceptEdits"
                | "plan"
                | "auto"
                | "full"
                | "full_access"
                | "full-access"
                | "bypassPermissions"
        ),
        ProviderSel::Acp { .. } => !value.is_empty() && value.len() <= 128,
    };
    if valid {
        Ok(())
    } else {
        Err(R::Invalid)
    }
}

async fn environment(
    shell: &crate::Handle,
    scope: Scope,
    request: WorkEnvironmentCall,
) -> Result<WorkEnvironmentReply> {
    let result = shell
        .work_call(
            scope.profile,
            WorkCallV1::Environment {
                version: 1,
                request,
            },
        )
        .map_err(|_| R::Busy)?
        .await
        .map_err(|_| R::NotFound)?;
    if result.profile != scope.profile {
        return Err(R::NotFound);
    }
    match result.reply {
        WorkReply::Environment(reply) => Ok(reply),
        _ => Err(R::Unavailable),
    }
}

async fn resource(
    shell: &crate::Handle,
    scope: Scope,
    call: ResourceCall,
) -> Result<ResourceResponse> {
    let rx = shell.resource_call(scope.profile, call);
    let reply = tokio::task::spawn_blocking(move || rx.recv())
        .await
        .map_err(|_| R::Unavailable)?
        .map_err(|_| R::Unavailable)?;
    if reply.profile.as_deref() != Some(&scope.profile.to_string()) {
        return Err(R::NotFound);
    }
    Ok(reply.response)
}

fn linked_area(title: &str, resource: &str) -> Result<WorkEnvironmentEdit> {
    serde_json::from_value(serde_json::json!({"kind":"create_area","title":title,"task":resource}))
        .map_err(|_| R::Unavailable)
}

pub async fn task(
    shell: &crate::Handle,
    owner: Scope,
    wanted: Option<&str>,
    title: &str,
) -> Result<WorkAreaId> {
    let listed = environment(
        shell,
        owner,
        WorkEnvironmentCall::List {
            space: owner.space,
            after: None,
            limit: 1,
        },
    )
    .await?;
    let WorkEnvironmentReply::Page { selected, .. } = listed else {
        return Err(R::Unavailable);
    };
    let desk = selected.ok_or(R::NotFound)?;
    let WorkEnvironmentReply::Snapshot { snapshot } =
        environment(shell, owner, WorkEnvironmentCall::ReadSelected { id: desk }).await?
    else {
        return Err(R::NotFound);
    };
    if snapshot.space != owner.space {
        return Err(R::NotFound);
    }
    if let Some(id) = wanted {
        let area = WorkAreaId::parse(id).ok_or(R::Invalid)?;
        let found = snapshot
            .areas
            .iter()
            .find(|a| a.id == area)
            .ok_or(R::NotFound)?;
        let wire = serde_json::to_value(found).map_err(|_| R::Unavailable)?;
        let id = wire["task"].as_str().ok_or(R::NotFound)?;
        return match resource(shell, owner, ResourceCall::Get { id: id.into() }).await? {
            ResourceResponse::Record { record }
                if !record.trashed && record.draft.kind() == ResourceKind::Task =>
            {
                Ok(area)
            }
            _ => Err(R::NotFound),
        };
    }
    // Check the linked-area contract before creating a durable task on older desk schemas.
    linked_area(
        title,
        &zephium_core::ids::ResourceId::generate().to_string(),
    )?;
    let command = ResourceCommand {
        version: 1,
        request_id: new_id(),
        intent: ResourceIntent::Create {
            draft: ResourceDraft {
                title: title.into(),
                pinned: false,
                related: vec![],
                content: ResourceContent::Task {
                    description: String::new(),
                    completed: false,
                    due_date: None,
                    due_time: None,
                    status: TaskStatus::Open,
                    assignee: TaskActor::Agent,
                    origin: TaskActor::Agent,
                    context: None,
                    work: None,
                    sort_key: None,
                    details: Default::default(),
                },
            },
        },
    };
    let ResourceResponse::Applied { record, .. } = resource(
        shell,
        owner,
        ResourceCall::Mutate {
            command: Box::new(command),
        },
    )
    .await?
    else {
        return Err(R::Unavailable);
    };
    let edit = linked_area(title, &record.id)?;
    let response = environment(
        shell,
        owner,
        WorkEnvironmentCall::Command {
            command: WorkCommandId::generate(),
            intent: WorkEnvironmentIntent::Edit {
                id: desk,
                expected: snapshot.revision,
                edit,
            },
        },
    )
    .await;
    let linked = |snapshot: &WorkEnvironmentSnapshot| {
        snapshot
            .areas
            .iter()
            .find(|area| serde_json::to_value(area).is_ok_and(|v| v["task"] == record.id))
            .map(|area| area.id)
    };
    let snapshot = match response {
        Ok(WorkEnvironmentReply::Applied { snapshot, .. }) => snapshot,
        _ => {
            // A lost reply can follow a committed edit. Verify before undoing the resource creation.
            let WorkEnvironmentReply::Snapshot { snapshot } =
                environment(shell, owner, WorkEnvironmentCall::ReadSelected { id: desk }).await?
            else {
                return Err(R::Unavailable);
            };
            if linked(&snapshot).is_none() {
                resource(
                    shell,
                    owner,
                    ResourceCall::Mutate {
                        command: Box::new(ResourceCommand {
                            version: 1,
                            request_id: new_id(),
                            intent: ResourceIntent::Trash {
                                id: record.id.clone(),
                                expected_revision: record.revision,
                            },
                        }),
                    },
                )
                .await?;
                return Err(R::Unavailable);
            }
            snapshot
        }
    };
    let area = linked(&snapshot).ok_or(R::Unavailable)?;
    let mut view = serde_json::to_value(&snapshot.view).map_err(|_| R::Unavailable)?;
    view["focus"] = serde_json::json!({"kind":"area","area":area});
    let checkpoint = environment(
        shell,
        owner,
        WorkEnvironmentCall::Checkpoint {
            id: desk,
            expected: snapshot.view.revision,
            view: serde_json::from_value(view).map_err(|_| R::Unavailable)?,
        },
    )
    .await?;
    match checkpoint {
        WorkEnvironmentReply::Checkpointed { .. } => Ok(area),
        _ => Err(R::Unavailable),
    }
}
