#![cfg(target_os = "macos")]
//! Only what every Mac has, and folders made here.
use zephium_system::{icon, icon_of_kind, Apps};

#[test]
fn it_reads_the_apps_of_a_folder_once() {
    let mut apps = Apps::within(vec!["/System/Applications".into()]);
    let began = std::time::Instant::now();
    assert!(apps.refresh());
    println!("{} apps in {:?}", apps.all().len(), began.elapsed());
    let began = std::time::Instant::now();
    assert!(!apps.refresh());
    println!("nothing new in {:?}", began.elapsed());
    let all = apps.all().clone();
    let calendar = all.iter().find(|a| a.path.ends_with("/Calendar.app"));
    let calendar = calendar.expect("every Mac has a calendar");
    assert_eq!(calendar.id, "com.apple.iCal");
    assert!(all.iter().any(|a| a.path.contains("/Utilities/")));
    let began = std::time::Instant::now();
    let shown = icon(&calendar.path, 64).expect("it has an icon");
    println!("icon in {:?}", began.elapsed());
    assert_eq!(shown.bgra.len(), 64 * 64 * 4);
    assert!(shown.bgra.iter().any(|b| *b > 0));
    assert!(icon_of_kind("pdf", false, 64).is_some());
    assert!(icon_of_kind("", true, 64).is_some());
}

#[test]
fn a_folder_that_changed_is_read_again() {
    let folder = tempfile::tempdir().unwrap();
    let mut apps = Apps::within(vec![folder.path().to_owned()]);
    apps.refresh();
    assert!(apps.all().is_empty());
    let inside = folder.path().join("Paper Boat.app/Contents");
    std::fs::create_dir_all(&inside).unwrap();
    std::fs::write(
        inside.join("Info.plist"),
        "<plist version=\"1.0\"><dict><key>CFBundleIdentifier</key>\
         <string>example.paper</string><key>CFBundleName</key><string>Boat</string></dict></plist>",
    )
    .unwrap();
    assert!(apps.refresh());
    let app = &apps.all()[0];
    assert_eq!(
        (app.name.as_str(), app.id.as_str()),
        ("Paper Boat", "example.paper")
    );
    assert_eq!(app.also, ["Boat"]);
}
