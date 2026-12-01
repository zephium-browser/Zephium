use super::*;
use zephium_core::{
    resources::*,
    work::{environment::*, port::WorkReply, WorkCommandId},
};
use zephium_ipc::work::WorkCallV1;

tokio::task_local! {
    static DEADLINE: tokio::time::Instant;
}

pub(super) fn deadline() -> Option<tokio::time::Instant> {
    DEADLINE.try_with(|deadline| *deadline).ok()
}

pub(super) fn still_admitting() -> Result<()> {
    if deadline().is_some_and(|deadline| tokio::time::Instant::now() >= deadline) {
        Err(R::AdmissionTimeout)
    } else {
        Ok(())
    }
}

pub async fn bounded<T: Send + 'static>(
    admit: impl Future<Output = Result<T>> + Send + 'static,
) -> Result<T> {
    bounded_for(Duration::from_secs(15), admit).await
}

async fn bounded_for<T: Send + 'static>(
    budget: Duration,
    admit: impl Future<Output = Result<T>> + Send + 'static,
) -> Result<T> {
    // Store commits and filesystem calls may block inside a single future poll.
    static WORKERS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(5);
    let slot = WORKERS.try_acquire().map_err(|_| R::Busy)?;
    let deadline = tokio::time::Instant::now() + budget;
    let (cancel, mut cancelled) = tokio::sync::oneshot::channel::<()>();
    let worker = tokio::task::spawn_blocking(move || {
        let _slot = slot;
        tokio::runtime::Handle::current().block_on(DEADLINE.scope(deadline, async {
            still_admitting()?;
            tokio::select! {
                biased;
                _ = &mut cancelled => Err(R::AdmissionTimeout),
                result = admit => result,
            }
        }))
    });
    let result = tokio::time::timeout_at(deadline, worker).await;
    drop(cancel);
    result
        .map_err(|_| R::AdmissionTimeout)?
        .map_err(|_| R::Unavailable)?
}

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

pub fn protected_folder(path: &Path) -> bool {
    cfg!(target_os = "macos")
        && std::env::home_dir().is_some_and(|home| protected_under(&home, path))
}

fn protected_under(home: &Path, path: &Path) -> bool {
    let Ok(relative) = path.strip_prefix(home) else {
        return false;
    };
    [
        "Documents",
        "Desktop",
        "Downloads",
        "Library/Mobile Documents",
        "Library/CloudStorage/iCloud Drive",
    ]
    .iter()
    .any(|root| {
        let mut parts = relative.components();
        Path::new(root).components().all(|part| {
            parts
                .next()
                .is_some_and(|p| p.as_os_str().eq_ignore_ascii_case(part.as_os_str()))
        })
    })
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

pub(super) struct NewFolder(Option<PathBuf>);

impl NewFolder {
    pub(super) fn path(&self) -> &Path {
        self.0.as_deref().expect("new folder")
    }

    pub(super) fn keep(mut self) -> PathBuf {
        self.0.take().expect("new folder")
    }
}

impl Drop for NewFolder {
    fn drop(&mut self) {
        if let Some(path) = self.0.take() {
            // A late system call may complete after the admission has timed out.
            let _ = std::fs::remove_dir(path);
        }
    }
}

pub(super) async fn new_folder(home: PathBuf, title: String) -> Result<NewFolder> {
    create_bounded(Duration::from_secs(5), move || {
        create_task_folder(&home, &title)
    })
    .await
}

async fn create_bounded(
    budget: Duration,
    create: impl FnOnce() -> Result<PathBuf> + Send + 'static,
) -> Result<NewFolder> {
    static CREATES: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(5);
    let slot = CREATES.try_acquire().map_err(|_| R::Busy)?;
    tokio::time::timeout(
        budget,
        tokio::task::spawn_blocking(move || {
            let _slot = slot;
            create().map(|path| NewFolder(Some(path)))
        }),
    )
    .await
    .map_err(|_| R::FolderTimeout)?
    .map_err(|_| R::CreateFolder)?
}

pub(super) fn create_task_folder(home: &Path, title: &str) -> Result<PathBuf> {
    use std::{fs, io::ErrorKind::AlreadyExists};

    let mut base = folder(home).map_err(|_| R::CreateFolder)?;
    for name in ["Zephium", "Tasks"] {
        let next = base.join(name);
        match fs::create_dir(&next) {
            Ok(()) => {}
            Err(error) if error.kind() == AlreadyExists => {}
            Err(_) => return Err(R::CreateFolder),
        }
        if !fs::symlink_metadata(&next).is_ok_and(|m| m.is_dir())
            || !folder(&next).is_ok_and(|path| path == next)
        {
            return Err(R::CreateFolder);
        }
        base = next;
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
    let reply = tokio::task::spawn_blocking(move || rx.recv_timeout(Duration::from_secs(15)))
        .await
        .map_err(|_| R::Unavailable)?
        .map_err(|e| match e {
            std::sync::mpsc::RecvTimeoutError::Timeout => R::AdmissionTimeout,
            std::sync::mpsc::RecvTimeoutError::Disconnected => R::Unavailable,
        })?;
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

async fn desk_snapshot(
    shell: &crate::Handle,
    owner: Scope,
    requested: Option<WorkEnvironmentId>,
) -> Result<WorkEnvironmentSnapshot> {
    let desk = match requested {
        Some(id) => id,
        None => selected_desk(shell, owner).await?,
    };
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

pub(super) async fn home(
    shell: &crate::Handle,
    owner: Scope,
    desk: Option<WorkEnvironmentId>,
    area: WorkAreaId,
) -> Result<zephium_core::ids::ResourceId> {
    let desk = desk_snapshot(shell, owner, desk).await?;
    desk.areas
        .iter()
        .find(|a| a.id == area)
        .and_then(|a| a.task)
        .ok_or(R::NotFound)
}
pub(super) async fn existing_task(
    shell: &crate::Handle,
    owner: Scope,
    desk: Option<WorkEnvironmentId>,
    wanted: &str,
) -> Result<(WorkAreaId, String)> {
    let area = WorkAreaId::parse(wanted).ok_or(R::Invalid)?;
    let snapshot = desk_snapshot(shell, owner, desk).await?;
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
            if desk.is_none() && selected_desk(shell, owner).await? != snapshot.id {
                return Err(R::NotFound);
            }
            Ok((area, record.draft.title))
        }
        _ => Err(R::NotFound),
    }
}

/// A Task for an agent's work, owned by the session started for it.
pub async fn new_task(
    shell: &crate::Handle,
    owner: Scope,
    title: &str,
) -> Result<zephium_core::resources::ResourceRecord> {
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
                    status: TaskState::Ready,
                    owner: TaskOwner::Agent,
                    area: Some(owner.space),
                    project: None,
                    agent: None,
                    repeat: None,
                    reminders: vec![],
                    next_action: None,
                    origin: TaskOrigin::Agent { session: None },
                    context: None,
                    work: None,
                    sort_key: None,
                    details: Default::default(),
                },
            },
        },
    };
    match resource(
        shell,
        owner,
        ResourceCall::Mutate {
            command: Box::new(command),
        },
    )
    .await?
    {
        ResourceResponse::Applied { record, .. } => Ok(record),
        _ => Err(R::Unavailable),
    }
}

pub async fn trash_task(shell: &crate::Handle, owner: Scope, id: &str) -> Result<()> {
    let ResourceResponse::Record { record } =
        resource(shell, owner, ResourceCall::Get { id: id.into() }).await?
    else {
        return Err(R::NotFound);
    };
    if record.trashed {
        return Ok(());
    }
    resource(
        shell,
        owner,
        ResourceCall::Mutate {
            command: Box::new(ResourceCommand {
                version: 1,
                request_id: new_id(),
                intent: ResourceIntent::Trash {
                    id: record.id,
                    expected_revision: record.revision,
                },
            }),
        },
    )
    .await
    .map(|_| ())
}

pub async fn task(
    shell: &crate::Handle,
    owner: Scope,
    desk: Option<WorkEnvironmentId>,
    wanted: Option<&str>,
    title: &str,
) -> Result<WorkAreaId> {
    if let Some(id) = wanted {
        return existing_task(shell, owner, desk, id)
            .await
            .map(|(area, _)| area);
    }
    let snapshot = desk_snapshot(shell, owner, desk).await?;
    let desk = snapshot.id;
    let record = new_task(shell, owner, title).await?;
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
                trash_task(shell, owner, &record.id).await?;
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

    #[tokio::test]
    async fn blocking_admission_reports_timeout_and_cannot_launch_late() {
        let (release, blocked) = std::sync::mpsc::channel();
        let (checked, late) = tokio::sync::oneshot::channel();
        let result = bounded_for(Duration::from_millis(100), async move {
            blocked.recv_timeout(Duration::from_secs(3)).unwrap();
            let _ = checked.send(still_admitting());
            Ok(())
        })
        .await;
        assert_eq!(result, Err(R::AdmissionTimeout));
        release.send(()).unwrap();
        assert_eq!(late.await.unwrap(), Err(R::AdmissionTimeout));
    }

    #[test]
    fn folder_timeout_cleans_up_only_an_empty_new_directory() {
        let home = tempfile::tempdir().unwrap();
        let path = home.path().join("Slow");
        let late = path.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        let (created, observed) = std::sync::mpsc::channel();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let result = create_bounded(Duration::from_millis(20), move || {
                rx.recv_timeout(Duration::from_secs(3)).unwrap();
                std::fs::create_dir(&late).unwrap();
                created.send(()).unwrap();
                Ok(late)
            })
            .await;
            assert!(matches!(result, Err(R::FolderTimeout)));
            tx.send(()).unwrap();
        });
        drop(rt);
        observed.try_recv().unwrap();
        assert!(!path.exists());
        let occupied = home.path().join("Occupied");
        std::fs::create_dir(&occupied).unwrap();
        std::fs::write(occupied.join("work"), b"keep").unwrap();
        drop(NewFolder(Some(occupied.clone())));
        assert!(occupied.join("work").is_file());
    }

    #[test]
    fn privacy_warning_matches_directory_components_in_the_chosen_home() {
        let home = Path::new("/Users/person");
        for name in [
            "Documents",
            "Desktop/task",
            "downloads/Data",
            "Library/Mobile Documents/com~apple~CloudDocs/task",
            "Library/CloudStorage/iCloud Drive/task",
        ] {
            assert!(protected_under(home, &home.join(name)), "{name}");
        }
        for name in [
            "Zephium/Tasks/Documents",
            "Documents-old",
            "Library/CloudStorage/iCloud Drive-old",
            "/Users/other/Desktop",
        ] {
            assert!(!protected_under(home, &home.join(name)), "{name}");
        }
    }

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
        let home = tempfile::tempdir().unwrap();
        let base = home.path().join("Zephium/Tasks");
        std::fs::create_dir_all(&base).unwrap();
        std::fs::write(base.join("Review"), b"occupied").unwrap();
        std::fs::create_dir(base.join("Review (2)")).unwrap();
        assert_eq!(
            create_task_folder(home.path(), "Review").unwrap(),
            base.join("Review (3)").canonicalize().unwrap()
        );
        assert_eq!(std::fs::read(base.join("Review")).unwrap(), b"occupied");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn task_folder_creation_refuses_unwritable_home_and_redirected_base() {
        use std::{
            fs,
            os::unix::fs::{symlink, PermissionsExt},
        };
        let home = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let original = fs::metadata(home.path()).unwrap().permissions();
        fs::set_permissions(home.path(), fs::Permissions::from_mode(0o500)).unwrap();
        let result = create_task_folder(home.path(), "Review");
        fs::set_permissions(home.path(), original).unwrap();
        assert_eq!(result, Err(R::CreateFolder));
        symlink(outside.path(), home.path().join("Zephium")).unwrap();
        assert_eq!(
            create_task_folder(home.path(), "Review"),
            Err(R::CreateFolder)
        );
        assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 0);
    }
}
