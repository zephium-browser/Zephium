pub async fn work_choose_folder(
    caller: &crate::Client,
    path: std::path::PathBuf,
) -> Option<zephium_ipc::WorkFolderAdmitV1> {
    if !caller.current() {
        return None;
    }
    let path = path.into_os_string().into_string().ok()?;
    let folder = tokio::task::spawn_blocking(move || admit(path))
        .await
        .ok()?;
    caller.current().then_some(folder)
}
fn admit(path: String) -> zephium_ipc::WorkFolderAdmitV1 {
    use zephium_ipc::WorkFolderAdmitV1;
    let not_a_folder = std::path::Path::new(&path).is_file();

    {
        let (grant, _) = zephium_app::work_files::WorkFileGrant::admit(&[path]);
        match grant.roots().first() {
            Some(root) => WorkFolderAdmitV1::Admitted {
                path: root.to_string_lossy().into_owned(),
                name: root
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default(),
            },
            None => WorkFolderAdmitV1::Refused { not_a_folder },
        }
    }
}
