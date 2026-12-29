//! The apps of this computer.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use crate::system;

/// More than this no one has; a folder with more is not one of apps.
const MOST: usize = 4000;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct App {
    /// What the system knows it by.
    pub id: String,
    /// What it is called in the person's language.
    pub name: String,
    /// What else it is called: its file, its own short name.
    pub also: Vec<String>,
    pub path: String,
    /// When it was used last, in days before now.
    pub used: Option<u32>,
}

/// The list of apps, read again only when a folder with apps changed.
pub struct Apps {
    places: Vec<PathBuf>,
    whole: bool,
    seen: Vec<Option<SystemTime>>,
    all: Arc<[App]>,
}

impl Default for Apps {
    fn default() -> Self {
        Self {
            whole: true,
            ..Self::within(system::places())
        }
    }
}

impl Apps {
    /// Only the apps in these folders.
    pub fn within(places: Vec<PathBuf>) -> Self {
        Self {
            places,
            whole: false,
            seen: Vec::new(),
            all: Arc::default(),
        }
    }

    pub fn all(&self) -> &Arc<[App]> {
        &self.all
    }

    /// Looks whether an app came or went, and says so. This only asks each
    /// folder when it changed, so it is done as often as the list is opened.
    pub fn refresh(&mut self) -> bool {
        let mut folders = self.places.clone();
        for place in &self.places {
            folders.extend(inner(place));
        }
        let seen: Vec<_> = folders.iter().map(|f| changed(f)).collect();
        if seen == self.seen && !self.all.is_empty() {
            return false;
        }
        self.seen = seen;
        let mut all = system::read(&folders, self.whole);
        all.truncate(MOST);
        all.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.path.cmp(&b.path)));
        let mut there = std::collections::HashSet::new();
        all.retain(|app| app.id.is_empty() || there.insert((app.id.clone(), app.name.clone())));
        // Two of one maker's with names of their own are two apps.
        let mut ids = std::collections::HashSet::new();
        for app in &mut all {
            if app.id.is_empty() || !ids.insert(app.id.clone()) {
                app.id = app.path.clone();
            }
        }
        let new = *self.all != *all;
        self.all = all.into();
        new
    }
}

fn changed(folder: &Path) -> Option<SystemTime> {
    std::fs::metadata(folder).ok()?.modified().ok()
}

/// Folders in a folder of apps, such as the tools of a maker.
fn inner(place: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(place) else {
        return Vec::new();
    };
    entries
        .take(MOST)
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|kind| kind.is_dir()))
        .map(|e| e.path())
        .filter(|path| path.extension().is_none_or(|e| e != "app"))
        .take(200)
        .collect()
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    #[test]
    fn an_app_that_stands_in_two_folders_is_one() {
        let home = tempfile::tempdir().unwrap();
        let folder = |name: &str| {
            let folder = home.path().join(name);
            std::fs::create_dir_all(&folder).unwrap();
            folder
        };
        let app = |at: &str, called: &str| {
            let info = format!(
                "<plist version=\"1.0\"><dict><key>CFBundleIdentifier</key>\
                 <string>example.paper-boat</string><key>CFBundleName</key>\
                 <string>{called}</string></dict></plist>"
            );
            let inside = folder(&format!("{at}/{called}.app/Contents"));
            std::fs::write(inside.join("Info.plist"), info).unwrap();
        };
        app("system", "Paper Boat");
        app("own", "Paper Boat Beta");
        let own = folder("own");
        std::os::unix::fs::symlink("../system/Paper Boat.app", own.join("Paper Boat.app")).unwrap();
        let mut apps = Apps::within(vec![own, folder("system")]);
        assert!(apps.refresh());
        let names: Vec<_> = apps.all().iter().map(|app| app.name.as_str()).collect();
        assert_eq!(names, ["Paper Boat", "Paper Boat Beta"]);
        assert_eq!(apps.all()[0].id, "example.paper-boat");
        assert!(apps.all()[0].path.contains("/system/"));
    }
}
