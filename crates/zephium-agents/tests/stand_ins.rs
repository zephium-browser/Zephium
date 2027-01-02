//! What a check says about where programs may be found holds for all of it, so
//! this has a process of its own. Nothing is started here.
use zephium_agents::{build, installed, only_in, NativeConfig, Provider};

#[test]
fn a_check_never_finds_what_the_person_has() {
    let here = tempfile::tempdir().unwrap();
    let program = here
        .path()
        .join(format!("codex{}", std::env::consts::EXE_SUFFIX));
    std::fs::write(&program, "").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700)).unwrap();
    }
    only_in(vec![here.path().to_owned()]);
    let config = NativeConfig::default();
    assert_eq!(installed(&config), [Provider::Codex]);
    let codex = build(&config, &Provider::Codex).unwrap();
    assert!(codex.contains(&*here.path().file_name().unwrap().to_string_lossy()));
    assert_eq!(build(&config, &Provider::Claude), None);
    // Said once, it stays.
    only_in(vec!["/usr/local/bin".into()]);
    assert_eq!(installed(&config), [Provider::Codex]);
}
