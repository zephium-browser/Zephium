//! Everything the Start menu lists, from the shell's folder of all apps.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use windows::core::Interface as _;
use windows::Win32::Storage::EnhancedStorage::{
    PKEY_AppUserModel_ID, PKEY_Link_TargetParsingPath, PKEY_Software_DateLastUsed,
};
use windows::Win32::UI::Shell::{
    BHID_EnumItems, FOLDERID_AppsFolder, IEnumShellItems, IShellItem, IShellItem2,
    SHGetKnownFolderItem, KF_FLAG_DONT_VERIFY, SIGDN, SIGDN_NORMALDISPLAY,
    SIGDN_PARENTRELATIVEPARSING,
};

use super::{item, take, text, Com, APPS};
use crate::App;

/// What the last reading of all apps found, to know a window's app by.
#[derive(Default)]
pub(super) struct Known {
    pub ids: HashSet<String>,
    /// The id of an app by its program, in small letters.
    pub programs: HashMap<String, String>,
    /// What each one is called.
    pub names: HashMap<String, String>,
}

pub(super) static KNOWN: Mutex<Option<Known>> = Mutex::new(None);

/// `whole` reads all apps of the computer, not the folders.
pub fn read(folders: &[PathBuf], whole: bool) -> Vec<App> {
    let _com = Com::enter();
    if whole {
        all().unwrap_or_default()
    } else {
        within(folders)
    }
}

fn all() -> Option<Vec<App>> {
    // SAFETY: the system's own ids; the enumerator is used on this thread only.
    let list: IEnumShellItems = unsafe {
        let folder: IShellItem =
            SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DONT_VERIFY, None).ok()?;
        folder.BindToHandler(None, &BHID_EnumItems).ok()?
    };
    let mut apps = Vec::new();
    let mut known = Known::default();
    loop {
        let mut next = [None];
        let mut got = 0;
        // SAFETY: room for one item, and the count lives through the call.
        if unsafe { list.Next(&mut next, Some(&mut got)) }.is_err() || got == 0 {
            break;
        }
        let Some(entry) = next[0].take().and_then(|e| e.cast::<IShellItem2>().ok()) else {
            continue;
        };
        let (Some(name), Some(parsed)) = (
            called(&entry, SIGDN_NORMALDISPLAY),
            called(&entry, SIGDN_PARENTRELATIVEPARSING),
        ) else {
            continue;
        };
        let target = text(&entry, &PKEY_Link_TargetParsingPath);
        if !wanted(&name, &parsed) || target.as_deref().is_some_and(|t| !wanted(&name, t)) {
            continue;
        }
        let id = text(&entry, &PKEY_AppUserModel_ID).unwrap_or_else(|| parsed.clone());
        known.ids.insert(id.clone());
        known.names.insert(id.clone(), name.clone());
        if let Some(target) = &target {
            let target = target.to_lowercase();
            known.programs.entry(target).or_insert_with(|| id.clone());
        }
        apps.push(App {
            also: also(&name, target.as_deref(), &id),
            path: format!("{APPS}{parsed}"),
            used: used(&entry),
            id,
            name,
        });
    }
    if let Ok(mut last) = KNOWN.lock() {
        *last = Some(known);
    }
    Some(apps)
}

fn within(folders: &[PathBuf]) -> Vec<App> {
    let mut apps = Vec::new();
    for folder in folders {
        let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
        for path in entries.map(|e| e.path()) {
            let ending = path.extension().and_then(|e| e.to_str()).unwrap_or("");
            if !ending.eq_ignore_ascii_case("lnk") && !ending.eq_ignore_ascii_case("exe") {
                continue;
            }
            let Some(path) = path.to_str() else {
                continue;
            };
            let Some(entry) = item(path) else {
                continue;
            };
            let Some(mut name) = called(&entry, SIGDN_NORMALDISPLAY) else {
                continue;
            };
            // The shell shows the ending or not, as the person likes.
            if let Some((stem, end)) = name.rsplit_once('.')
                && end.eq_ignore_ascii_case(ending)
            {
                name = stem.to_owned();
            }
            let target = text(&entry, &PKEY_Link_TargetParsingPath);
            if !wanted(&name, path) || target.as_deref().is_some_and(|t| !wanted(&name, t)) {
                continue;
            }
            let id = text(&entry, &PKEY_AppUserModel_ID)
                .or_else(|| target.clone())
                .unwrap_or_default();
            apps.push(App {
                also: also(&name, target.as_deref(), &id),
                path: path.to_owned(),
                used: None,
                id,
                name,
            });
        }
    }
    apps
}

fn called(entry: &IShellItem2, how: SIGDN) -> Option<String> {
    // SAFETY: the string that comes back is freed.
    let name = unsafe { entry.GetDisplayName(how) };
    take(name.ok()?).filter(|name| !name.is_empty())
}

/// Not an uninstaller, a help file or a link to a web page. `leads` is where
/// the entry goes, or what the shell calls it.
fn wanted(name: &str, leads: &str) -> bool {
    let (name, leads) = (name.to_lowercase(), leads.to_lowercase());
    // Some apps are there to uninstall others: only the word alone, first or
    // last, says that this one removes itself.
    let mut words = name.split_whitespace();
    let removes = words.next() == Some("uninstall") || words.next_back() == Some("uninstall");
    if removes || leads.contains("://") {
        return false;
    }
    // An id of an app is no file, though it may have dots.
    if !leads.contains('\\') {
        return true;
    }
    let file = leads.rsplit('\\').next().unwrap_or("");
    let (stem, ending) = file.rsplit_once('.').unwrap_or((file, ""));
    !matches!(
        ending,
        "chm" | "hlp" | "url" | "htm" | "html" | "pdf" | "txt" | "rtf" | "md"
    ) && !stem.starts_with("unins0")
        && !stem.ends_with("uninstall")
        && !matches!(stem, "uninst" | "uninstaller")
        && file != "msiexec.exe"
}

/// The name of its program, or of its package.
fn also(name: &str, target: Option<&str>, id: &str) -> Vec<String> {
    let program = target.and_then(|target| {
        let file = target.rsplit('\\').next()?;
        let (stem, ending) = file.rsplit_once('.')?;
        ending.eq_ignore_ascii_case("exe").then_some(stem)
    });
    // A package is known as `Maker.ShortName_key!part`.
    let package = id
        .split_once('!')
        .and_then(|(family, _)| family.rsplit_once('_'))
        .and_then(|(package, _)| package.rsplit('.').next());
    program
        .or(package)
        .filter(|other| !other.is_empty() && *other != name)
        .map(str::to_owned)
        .into_iter()
        .collect()
}

fn used(entry: &IShellItem2) -> Option<u32> {
    // SAFETY: the system's own key; a time is only two numbers.
    let time = unsafe { entry.GetFileTime(&PKEY_Software_DateLastUsed) }.ok()?;
    let then = u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime);
    // Counted in tenths of a microsecond since 1601.
    let then = (then / 10_000_000).checked_sub(11_644_473_600)?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
    u32::try_from(now.saturating_sub(then) / 86400).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_apps_are_kept() {
        assert!(wanted("Notepad", "C:\\Windows\\notepad.exe"));
        assert!(wanted("Get Help", "Microsoft.GetHelp_8wekyb3d8bbwe!App"));
        assert!(wanted("Revo Uninstaller", "C:\\Revo\\RevoUnin.exe"));
        assert!(!wanted("Uninstall Boat", "C:\\Boat\\boat.exe"));
        assert!(!wanted("Boat entfernen", "C:\\Boat\\unins000.exe"));
        assert!(!wanted("Boat Help", "C:\\Boat\\boat.chm"));
        assert!(!wanted("Boat online", "https://example.com/"));
    }
}
