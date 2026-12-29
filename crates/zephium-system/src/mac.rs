//! macOS: the workspace, the bundles and Spotlight's index.

mod board;
mod keys;
mod picture;
mod power;
mod shot;
mod signed;
mod words;

use std::path::{Path, PathBuf};
use std::ptr::NonNull;

use objc2::rc::autoreleasepool;
use objc2::{MainThreadMarker, Message as _};
use objc2_app_kit::{
    NSApplicationActivationPolicy, NSImage, NSRunningApplication, NSScreen, NSWorkspace,
    NSWorkspaceOpenConfiguration,
};
use objc2_core_foundation::{
    CFAbsoluteTimeGetCurrent, CFArray, CFDate, CFRange, CFRetained, CFString, CFType, CGPoint,
    CGRect, CGSize,
};
use objc2_core_graphics::{
    CGBitmapContextCreate, CGColorSpace, CGContext, CGImageAlphaInfo, CGImageByteOrderInfo,
    CGInterpolationQuality,
};
use objc2_core_services::{kMDQueryScopeHome, MDItem, MDQuery, MDQueryOptionFlags};
use objc2_foundation::{NSArray, NSBundle, NSFileManager, NSLocale, NSNumber, NSString, NSURL};
use objc2_uniform_type_identifiers::{UTType, UTTypeFolder};

use crate::{App, File, Picture};

pub use board::{
    ask_to_paste, grab, in_front, keep_out_of_backups, may_paste, named, paste, untouched, Board,
    NOT_FOR_HISTORY,
};
pub use keys::{holding, is_kept, pressed, sign, OwnKey};
pub use picture::{convert, shrink};
pub use power::{display_off, lock, on_mains, sleep};
pub use signed::signed;
pub use words::words;

pub fn home() -> Option<PathBuf> {
    std::env::home_dir()
}

pub fn places() -> Vec<PathBuf> {
    let mut places: Vec<PathBuf> = [
        "/Applications",
        "/System/Applications",
        "/System/Cryptexes/App/System/Applications",
        "/System/Library/CoreServices/Applications",
    ]
    .iter()
    .map(PathBuf::from)
    .collect();
    if let Some(home) = home() {
        places.push(home.join("Applications"));
    }
    places
}

/// `whole` also has what lies outside of the folders.
pub fn read(folders: &[PathBuf], whole: bool) -> Vec<App> {
    let mut paths: Vec<PathBuf> = Vec::new();
    for folder in folders {
        let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
        let app = |path: &PathBuf| path.extension().is_some_and(|e| e == "app");
        paths.extend(entries.map(|e| e.path()).filter(app));
    }
    if whole {
        paths.push("/System/Library/CoreServices/Finder.app".into());
    }
    // An app may stand in one folder and lie in another.
    let mut there = std::collections::HashSet::new();
    let paths = paths
        .into_iter()
        .map(|path| path.canonicalize().unwrap_or(path));
    let paths: Vec<_> = paths.filter(|path| there.insert(path.clone())).collect();
    // One autorelease pool for each, so a long list needs no large memory.
    paths
        .iter()
        .filter_map(|path| autoreleasepool(|_| app(path, whole)))
        .collect()
}

fn app(path: &Path, dated: bool) -> Option<App> {
    let file = path.file_stem()?.to_str()?.to_owned();
    let path = path.to_str()?.to_owned();
    let bundle = NSBundle::bundleWithPath(&NSString::from_str(&path))?;
    let id = bundle.bundleIdentifier().map(|id| id.to_string());
    let shown = NSFileManager::defaultManager().displayNameAtPath(&NSString::from_str(&path));
    let shown = shown.to_string();
    let name = shown.strip_suffix(".app").unwrap_or(&shown).to_owned();
    let own = bundle.objectForInfoDictionaryKey(&NSString::from_str("CFBundleName"));
    let own = own.and_then(|own| own.downcast::<NSString>().ok());
    let mut also = Vec::new();
    for other in [Some(file), own.map(|own| own.to_string())]
        .into_iter()
        .flatten()
    {
        if other != name && !also.contains(&other) {
            also.push(other);
        }
    }
    Some(App {
        id: id.unwrap_or_default(),
        name,
        also,
        used: dated.then(|| used(&path)).flatten(),
        path,
    })
}

/// What the dictionaries that were chosen in the system's own write of it.
pub fn meaning(word: &str) -> Option<String> {
    #[link(name = "CoreServices", kind = "framework")]
    unsafe extern "C" {
        fn DCSCopyTextDefinition(
            dictionary: *const CFType,
            text: &CFString,
            range: CFRange,
        ) -> *mut CFString;
    }
    let text = CFString::from_str(word);
    let range = CFRange {
        location: 0,
        length: text.length(),
    };
    // SAFETY: Both are alive during the call, no dictionary means those the
    // person chose, and what it gives is ours.
    let found = unsafe {
        let found = DCSCopyTextDefinition(std::ptr::null(), &text, range);
        CFRetained::from_raw(std::ptr::NonNull::new(found)?)
    };
    Some(found.to_string())
}

fn used(path: &str) -> Option<u32> {
    let path = CFString::from_str(path);
    // SAFETY: the path is a string that lives through the call.
    let item = unsafe { MDItem::new(None, Some(&path)) }?;
    last_used(&item)
}

fn attribute<T: objc2_core_foundation::ConcreteType>(
    item: &MDItem,
    name: &str,
) -> Option<CFRetained<T>> {
    let name = CFString::from_str(name);
    // SAFETY: the name lives through the call, and the kind of what comes
    // back is checked.
    let value: CFRetained<CFType> = unsafe { item.attribute(Some(&name)) }?;
    value.downcast::<T>().ok()
}

fn last_used(item: &MDItem) -> Option<u32> {
    let date = attribute::<CFDate>(item, "kMDItemLastUsedDate")?;
    Some(days_since(&date))
}

fn days_since(date: &CFDate) -> u32 {
    let ago = CFAbsoluteTimeGetCurrent() - date.absolute_time();
    (ago / 86400.).clamp(0., f64::from(u32::MAX)) as u32
}

pub fn icon(path: &str, side: u32) -> Option<Picture> {
    autoreleasepool(|_| {
        let workspace = NSWorkspace::sharedWorkspace();
        draw(&workspace.iconForFile(&NSString::from_str(path)), side)
    })
}

pub fn icon_of_kind(ending: &str, folder: bool, side: u32) -> Option<Picture> {
    autoreleasepool(|_| {
        let workspace = NSWorkspace::sharedWorkspace();
        let kind = UTType::typeWithFilenameExtension(&NSString::from_str(ending));
        // SAFETY: the system's own constant.
        let kind = if folder {
            Some(unsafe { UTTypeFolder }.retain())
        } else {
            kind
        };
        let kind =
            kind.or_else(|| UTType::typeWithIdentifier(&NSString::from_str("public.data")))?;
        draw(&workspace.iconForContentType(&kind), side)
    })
}

fn draw(image: &NSImage, side: u32) -> Option<Picture> {
    if !(1..=512).contains(&side) {
        return None;
    }
    let edge = f64::from(side);
    let mut at = CGRect::new(CGPoint::new(0., 0.), CGSize::new(edge, edge));
    // SAFETY: the rectangle lives through the call; there are no hints.
    let image = unsafe { image.CGImageForProposedRect_context_hints(&mut at, None, None) }?;
    let row = side as usize * 4;
    let mut bgra = vec![0u8; row * side as usize];
    let space = CGColorSpace::new_device_rgb()?;
    let kind = CGImageAlphaInfo::PremultipliedFirst.0 | CGImageByteOrderInfo::Order32Little.0;
    // SAFETY: the bytes are exactly as many as the sizes say, and the context
    // is gone before they are given on.
    let context = unsafe {
        CGBitmapContextCreate(
            bgra.as_mut_ptr().cast(),
            side as usize,
            side as usize,
            8,
            row,
            Some(&space),
            kind,
        )
    }?;
    CGContext::set_interpolation_quality(Some(&context), CGInterpolationQuality::High);
    let whole = CGRect::new(CGPoint::new(0., 0.), CGSize::new(edge, edge));
    CGContext::draw_image(Some(&context), whole, Some(&image));
    drop(context);
    Some(Picture { side, bgra })
}

fn id_of(app: &NSRunningApplication) -> Option<String> {
    let path = || Some(app.bundleURL()?.path()?.to_string());
    app.bundleIdentifier()
        .map(|id| id.to_string())
        .or_else(path)
}

pub fn running() -> Vec<String> {
    autoreleasepool(|_| {
        let workspace = NSWorkspace::sharedWorkspace();
        let front = workspace.frontmostApplication().and_then(|app| id_of(&app));
        let apps = workspace.runningApplications();
        let shown = |app: &NSRunningApplication| {
            app.activationPolicy() == NSApplicationActivationPolicy::Regular
        };
        let rest = apps
            .iter()
            .filter(|app| shown(app))
            .filter_map(|app| id_of(&app));
        let mut all: Vec<String> = front.into_iter().collect();
        for id in rest {
            if !all.contains(&id) {
                all.push(id);
            }
        }
        all
    })
}

pub fn open(path: &str, app: bool) {
    autoreleasepool(|_| {
        let workspace = NSWorkspace::sharedWorkspace();
        let url = NSURL::fileURLWithPath(&NSString::from_str(path));
        let how = NSWorkspaceOpenConfiguration::configuration();
        if app {
            workspace.openApplicationAtURL_configuration_completionHandler(&url, &how, None);
        } else {
            workspace.openURL_configuration_completionHandler(&url, &how, None);
        }
    });
}

pub fn open_address(address: &str) {
    autoreleasepool(|_| {
        if let Some(url) = NSURL::URLWithString(&NSString::from_str(address)) {
            NSWorkspace::sharedWorkspace().openURL(&url);
        }
    });
}

pub fn figures() -> (String, String) {
    autoreleasepool(|_| {
        let region = NSLocale::currentLocale();
        let decimal = region.decimalSeparator().to_string();
        (decimal, region.groupingSeparator().to_string())
    })
}

pub fn reveal(path: &str) {
    let url = NSURL::fileURLWithPath(&NSString::from_str(path));
    NSWorkspace::sharedWorkspace()
        .activateFileViewerSelectingURLs(&NSArray::from_retained_slice(&[url]));
}

fn of(id: &str) -> Option<objc2::rc::Retained<NSRunningApplication>> {
    let all = NSWorkspace::sharedWorkspace().runningApplications();
    all.iter().find(|app| id_of(app).as_deref() == Some(id))
}

pub fn hide(id: &str) {
    if let Some(app) = of(id) {
        app.hide();
    }
}

pub fn quit(id: &str) {
    if let Some(app) = of(id) {
        app.terminate();
    }
}

/// Whatever a person opened in this time is asked for by itself: among all
/// that has a common word in its name it would be lost.
const YEAR: &str = "kMDItemLastUsedDate >= $time.now(-31536000)";

pub fn find(words: &[String], within: Option<&str>, many: usize) -> Vec<File> {
    let ask =
        |many, opened| autoreleasepool(|_| look(words, within, many, opened)).unwrap_or_default();
    // Each waits for the system for as long as the other.
    let (mut found, more) = std::thread::scope(|scope| {
        let opened = scope.spawn(|| ask(many / 4, true));
        let more = ask(many, false);
        (opened.join().unwrap_or_default(), more)
    });
    let there: std::collections::HashSet<_> = found.iter().map(|f| f.path.clone()).collect();
    found.extend(more.into_iter().filter(|file| !there.contains(&file.path)));
    found.truncate(many);
    found
}

fn look(words: &[String], within: Option<&str>, many: usize, opened: bool) -> Option<Vec<File>> {
    let mut asks: Vec<_> = words
        .iter()
        .map(|word| format!("kMDItemFSName == \"{word}*\"cdw"))
        .collect();
    asks.push("kMDItemContentTypeTree != \"com.apple.application\"".into());
    if opened {
        asks.push(YEAR.into());
    }
    let ask = CFString::from_str(&asks.join(" && "));
    // Read together with the answer. One by one each is a question of its own.
    let [kind, used] = ["kMDItemContentType", "kMDItemLastUsedDate"].map(CFString::from_static_str);
    let read = CFArray::from_objects(&[&*kind, &*used]);
    // SAFETY: every argument lives through the call and has the kind that
    // the function wants.
    let query = unsafe { MDQuery::new(None, Some(&ask), Some(read.as_opaque()), None) }?;
    let scope = match within {
        Some(folder) => CFArray::from_retained_objects(&[CFString::from_str(folder)]),
        // SAFETY: the system's own constant.
        None => CFArray::from_objects(&[unsafe { kMDQueryScopeHome }?]),
    };
    // SAFETY: as above; the query is only used on this thread.
    let there = unsafe {
        query.set_search_scope(Some(scope.as_opaque()), 0);
        query.set_max_count(many as isize);
        if !query.execute(MDQueryOptionFlags::Synchronous.0 as _) {
            return None;
        }
        query.result_count()
    };
    let mut found = Vec::new();
    for i in 0..there.min(many as isize) {
        // SAFETY: one of its results, which it keeps alive.
        let path = unsafe {
            let item = NonNull::new(query.result_at_index(i).cast_mut().cast::<MDItem>());
            item.and_then(|item| attribute::<CFString>(item.as_ref(), "kMDItemPath"))
        };
        let Some(path) = path else { continue };
        let path = path.to_string();
        let Some(name) = path.rsplit('/').next().filter(|n| !n.is_empty()) else {
            continue;
        };
        let kind = answer::<CFString>(&query, &kind, i);
        found.push(File {
            name: name.to_owned(),
            folder: kind.is_some_and(|kind| kind.to_string() == "public.folder"),
            used: answer::<CFDate>(&query, &used, i).map(|date| days_since(&date)),
            theirs: false,
            path,
        });
    }
    Some(found)
}

/// What a query that has ended read of one result.
fn answer<T: objc2_core_foundation::ConcreteType>(
    query: &MDQuery,
    name: &CFString,
    at: isize,
) -> Option<CFRetained<T>> {
    // SAFETY: `at` is one of its results, which stay as they are. What comes
    // back is the query's own, so it is held anew, and its kind is checked.
    let value: CFRetained<CFType> = unsafe {
        let value = query.attribute_value_of_result_at_index(Some(name), at);
        CFRetained::retain(NonNull::new(value)?.cast())
    };
    value.downcast::<T>().ok()
}

/// The program a person was in, to bring it forward again later. There is
/// none while they are in this one.
pub struct Before(String);

impl Before {
    pub fn now() -> Option<Self> {
        autoreleasepool(|_| {
            let front = NSWorkspace::sharedWorkspace().frontmostApplication()?;
            let own = front.processIdentifier() == std::process::id().cast_signed();
            id_of(&front).filter(|_| !own).map(Self)
        })
    }

    pub fn id(&self) -> &str {
        &self.0
    }

    /// Whether it is still there to go back to.
    pub fn go_back(&self) -> bool {
        let path = autoreleasepool(|_| Some(of(&self.0)?.bundleURL()?.path()?.to_string()));
        path.map(|path| open(&path, true)).is_some()
    }
}

/// Where the person was. A panel over other apps never takes that from them
/// here, so there is nothing to give back.
pub struct Front;

impl Front {
    pub fn now() -> Self {
        Self
    }
    pub fn give_back(self) {}

    /// The screen the keyboard is on, by the number the system gives it.
    pub fn screen(&self) -> Option<u64> {
        let screen = NSScreen::mainScreen(MainThreadMarker::new()?)?;
        let known = screen.deviceDescription();
        let number = known.objectForKey(&NSString::from_str("NSScreenNumber"))?;
        let number = number.downcast::<NSNumber>().ok()?;
        Some(u64::from(number.unsignedIntValue()))
    }
}
