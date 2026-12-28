#![cfg(target_os = "windows")]
//! Only what every Windows has, and folders made here.
use zephium_system::{icon, icon_of_kind, Apps};

#[test]
fn it_reads_all_apps_once() {
    let mut apps = Apps::default();
    let began = std::time::Instant::now();
    assert!(apps.refresh());
    println!("{} apps in {:?}", apps.all().len(), began.elapsed());
    let began = std::time::Instant::now();
    assert!(!apps.refresh());
    println!("nothing new in {:?}", began.elapsed());
    let all = apps.all().clone();
    let explorer = all.iter().find(|a| a.id == "Microsoft.Windows.Explorer");
    let explorer = explorer.expect("every Windows has its file explorer");
    assert_eq!(
        explorer.path,
        "shell:AppsFolder\\Microsoft.Windows.Explorer"
    );
    assert!(all.iter().any(|a| a.id.to_lowercase().contains("notepad")));
    let began = std::time::Instant::now();
    let shown = icon(&explorer.path, 64).expect("it has an icon");
    println!("icon in {:?}", began.elapsed());
    assert_eq!(shown.bgra.len(), 64 * 64 * 4);
    assert!(shown.bgra.iter().any(|b| *b > 0));
    let points = shown.bgra.as_chunks::<4>().0;
    assert!(points.iter().all(|p| p[..3].iter().all(|c| *c <= p[3])));
    for (ending, folder) in [("pdf", false), ("", true)] {
        for side in [32, 64] {
            let kind = icon_of_kind(ending, folder, side).expect("every kind has an icon");
            assert_eq!(kind.bgra.len(), (side * side * 4) as usize);
            assert!(kind.bgra.iter().any(|b| *b > 0));
        }
    }
}

#[test]
fn a_folder_that_changed_is_read_again() {
    let folder = tempfile::tempdir().unwrap();
    let mut apps = Apps::within(vec![folder.path().to_owned()]);
    apps.refresh();
    assert!(apps.all().is_empty());
    let inside = folder.path().join("Boats");
    std::fs::create_dir_all(&inside).unwrap();
    for name in ["Paper Boat.exe", "unins000.exe", "Read me.txt"] {
        std::fs::write(inside.join(name), "").unwrap();
    }
    assert!(apps.refresh());
    let all = apps.all();
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].name, "Paper Boat");
    assert_eq!(all[0].id, all[0].path);
}
