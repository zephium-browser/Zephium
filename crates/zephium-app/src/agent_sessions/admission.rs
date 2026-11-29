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

fn task_folder_name(title: &str) -> String {
    let name: String = clipped(title, 160)
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') {
                '_'
            } else {
                c
            }
        })
        .collect();
    let name = name.trim_matches(|c: char| c.is_whitespace() || c == '.');
    if name.is_empty() {
        return "Task".into();
    }
    let stem = name.split('.').next().unwrap_or_default().trim_end();
    let upper = stem.to_ascii_uppercase();
    if matches!(
        upper.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || ["COM", "LPT"].iter().any(|prefix| {
        matches!(
            upper.strip_prefix(prefix),
            Some("0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³")
        )
    }) {
        return format!("_{name}");
    }
    name.into()
}

pub(super) fn create_task_folder(documents: &Path, title: &str) -> Result<PathBuf> {
    use std::{fs, io::ErrorKind::AlreadyExists};

    let documents = folder(documents).map_err(|_| R::CreateFolder)?;
    let base = documents.join("Zephium");
    match fs::create_dir(&base) {
        Ok(()) => {}
        Err(error) if error.kind() == AlreadyExists => {}
        Err(_) => return Err(R::CreateFolder),
    }
    if !fs::symlink_metadata(&base)
        .map_err(|_| R::CreateFolder)?
        .is_dir()
    {
        return Err(R::CreateFolder);
    }
    let base = folder(&base).map_err(|_| R::CreateFolder)?;
    if base.parent() != Some(documents.as_path())
        || !base
            .file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case("Zephium"))
    {
        return Err(R::CreateFolder);
    }
    let name = task_folder_name(title);
    for suffix in 1..=100 {
        let path = if suffix == 1 {
            base.join(&name)
        } else {
            base.join(format!("{name} ({suffix})"))
        };
        match fs::create_dir(&path) {
            Ok(()) if folder(&path).is_ok_and(|current| current == path) => return Ok(path),
            Ok(()) => return Err(R::CreateFolder),
            Err(error) if error.kind() == AlreadyExists => {}
            Err(_) => return Err(R::CreateFolder),
        }
    }
    Err(R::CreateFolder)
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
    Ok(WorkEnvironmentEdit::CreateArea {
        title: title.into(),
        task: Some(zephium_core::ids::ResourceId::parse(resource).ok_or(R::Invalid)?),
    })
}

async fn selected_desk(
    shell: &crate::Handle,
    owner: Scope,
) -> Result<zephium_core::work::WorkEnvironmentId> {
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
    selected.ok_or(R::NotFound)
}

async fn desk_snapshot(shell: &crate::Handle, owner: Scope) -> Result<WorkEnvironmentSnapshot> {
    let desk = selected_desk(shell, owner).await?;
    let WorkEnvironmentReply::Snapshot { snapshot } =
        environment(shell, owner, WorkEnvironmentCall::Read { id: desk }).await?
    else {
        return Err(R::NotFound);
    };
    if snapshot.profile != owner.profile || snapshot.space != owner.space {
        return Err(R::NotFound);
    }
    Ok(*snapshot)
}

pub(super) async fn existing_task(
    shell: &crate::Handle,
    owner: Scope,
    wanted: &str,
) -> Result<(WorkAreaId, String)> {
    let area = WorkAreaId::parse(wanted).ok_or(R::Invalid)?;
    let snapshot = desk_snapshot(shell, owner).await?;
    let found = snapshot
        .areas
        .iter()
        .find(|a| a.id == area)
        .ok_or(R::NotFound)?;
    let id = found.task.ok_or(R::NotFound)?.to_string();
    match resource(shell, owner, ResourceCall::Get { id }).await? {
        ResourceResponse::Record { record }
            if !record.trashed && record.draft.kind() == ResourceKind::Task =>
        {
            if selected_desk(shell, owner).await? != snapshot.id {
                return Err(R::NotFound);
            }
            Ok((area, record.draft.title))
        }
        _ => Err(R::NotFound),
    }
}

pub async fn task(
    shell: &crate::Handle,
    owner: Scope,
    wanted: Option<&str>,
    title: &str,
) -> Result<WorkAreaId> {
    if let Some(id) = wanted {
        return existing_task(shell, owner, id).await.map(|(area, _)| area);
    }
    let snapshot = desk_snapshot(shell, owner).await?;
    let desk = snapshot.id;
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
            .find(|area| area.task.is_some_and(|task| task.to_string() == record.id))
            .map(|area| area.id)
    };
    let snapshot = match response {
        Ok(WorkEnvironmentReply::Applied { snapshot, .. }) => snapshot,
        _ => {
            // A lost reply can follow a committed edit. Verify before undoing the resource creation.
            let WorkEnvironmentReply::Snapshot { snapshot } =
                environment(shell, owner, WorkEnvironmentCall::Read { id: desk }).await?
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
    let mut view = snapshot.view;
    view.focus = Some(WorkStageFocus::Area { area });
    let checkpoint = environment(
        shell,
        owner,
        WorkEnvironmentCall::Checkpoint {
            id: desk,
            expected: view.revision,
            view,
        },
    )
    .await?;
    match checkpoint {
        WorkEnvironmentReply::Checkpointed { .. } => Ok(area),
        _ => Err(R::Unavailable),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn task_folder_names_are_portable_and_bounded() {
        assert_eq!(task_folder_name(" .. "), "Task");
        assert_eq!(task_folder_name(" ../x\\y: <\0>|?* ."), "_x_y_ ______");
        assert_eq!(task_folder_name(" NuL.txt. "), "_NuL.txt");
        assert_eq!(task_folder_name("COM¹"), "_COM¹");
        assert_eq!(task_folder_name("📄 Review"), "📄 Review");
        assert_eq!(task_folder_name(&"🦀".repeat(50)), "🦀".repeat(40));
    }

    #[test]
    fn task_folder_creation_never_reuses_a_collision() {
        let documents = tempfile::tempdir().unwrap();
        let base = documents.path().join("Zephium");
        std::fs::create_dir(&base).unwrap();
        std::fs::write(base.join("Review"), b"occupied").unwrap();
        std::fs::create_dir(base.join("Review (2)")).unwrap();
        assert_eq!(
            create_task_folder(documents.path(), "Review").unwrap(),
            base.join("Review (3)").canonicalize().unwrap()
        );
        assert_eq!(std::fs::read(base.join("Review")).unwrap(), b"occupied");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn task_folder_creation_refuses_unwritable_documents_and_redirected_base() {
        use std::{
            fs,
            os::unix::fs::{symlink, PermissionsExt},
        };
        let documents = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let original = fs::metadata(documents.path()).unwrap().permissions();
        fs::set_permissions(documents.path(), fs::Permissions::from_mode(0o500)).unwrap();
        let result = create_task_folder(documents.path(), "Review");
        fs::set_permissions(documents.path(), original).unwrap();
        assert_eq!(result, Err(R::CreateFolder));
        symlink(outside.path(), documents.path().join("Zephium")).unwrap();
        assert_eq!(
            create_task_folder(documents.path(), "Review"),
            Err(R::CreateFolder)
        );
        assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 0);
    }
}
