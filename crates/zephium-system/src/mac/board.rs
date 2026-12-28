//! The pasteboard, and the keys that paste.

use std::ffi::c_void;
use std::path::Path;
use std::time::Duration;

use objc2::rc::{autoreleasepool, Retained};
use objc2::runtime::ProtocolObject;
use objc2::{msg_send, sel, ClassType as _};
use objc2_app_kit::{
    NSPasteboard, NSPasteboardAccessBehavior, NSPasteboardContentsOptions, NSPasteboardItem,
    NSPasteboardTypeFileURL, NSPasteboardTypeHTML, NSPasteboardTypePNG, NSPasteboardTypeRTF,
    NSPasteboardTypeString, NSPasteboardTypeTIFF, NSPasteboardWriting, NSWorkspace,
};
use objc2_core_foundation::{CFBoolean, CFData, CFDictionary, CFString};
use objc2_core_graphics::{
    CGEvent, CGEventFlags, CGEventSource, CGEventSourceStateID, CGEventTapLocation, CGEventType,
};
use objc2_foundation::{
    NSArray, NSData, NSNumber, NSObjectProtocol as _, NSString, NSURLIsExcludedFromBackupKey, NSURL,
};

use crate::clipboard::{
    dress, files, picture, text, Content, Copied, Dress, Left, May, LARGEST_PICTURE,
};
use crate::{helper, Big};

/// Only the other system has one of these.
pub const NOT_FOR_HISTORY: &str = "\0";
/// Where a page says what page it is, and an app what app.
const PAGE: &str = "org.chromium.source-url";
const APP: &str = "org.nspasteboard.source";
const JPEG: &str = "public.jpeg";
/// What was copied on another device says so with this. Asking for its data
/// is what fetches it.
const FAR: &str = "com.apple.is-remote-clipboard";
/// A picture nobody packed yet may be so large.
const LARGEST_LOOSE: usize = 128 << 20;
/// The largest address that is still one.
const LONGEST_PAGE: usize = 4096;

#[derive(Clone)]
pub struct Board(Option<Retained<NSPasteboard>>);

// SAFETY: a pasteboard is only a name for what the pasteboard server keeps.
// The launcher reads from one background thread at a time and otherwise only
// asks for the count.
unsafe impl Send for Board {}
// SAFETY: as above.
unsafe impl Sync for Board {}

impl Board {
    pub fn of_the_person() -> Self {
        // SAFETY: a class method that lends the board. Where no pasteboard
        // server runs it gives nothing, which its annotation doesn't say.
        Self(unsafe { msg_send![NSPasteboard::class(), generalPasteboard] })
    }

    pub fn made_up() -> Self {
        Self(Some(NSPasteboard::pasteboardWithUniqueName()))
    }

    pub fn count(&self) -> i64 {
        self.0
            .as_ref()
            .map_or(0, |board| board.changeCount() as i64)
    }

    pub fn may(&self) -> May {
        let Some(board) = &self.0 else {
            return May::Never;
        };
        if !board.respondsToSelector(sel!(accessBehavior)) {
            return May::Read;
        }
        match board.accessBehavior() {
            NSPasteboardAccessBehavior::AlwaysAllow => May::Read,
            NSPasteboardAccessBehavior::Ask => May::AskAlways,
            NSPasteboardAccessBehavior::AlwaysDeny => May::Never,
            _ => May::AskFirst,
        }
    }

    /// What kinds of things lie on it. This is never the content.
    pub fn kinds(&self) -> Vec<String> {
        autoreleasepool(|_| {
            let types = self.0.as_ref().and_then(|board| board.types());
            types.map_or_else(Vec::new, |types| {
                types.iter().map(|kind| kind.to_string()).collect()
            })
        })
    }

    fn bytes(&self, kind: &NSString) -> Option<Vec<u8>> {
        Some(self.0.as_ref()?.dataForType(kind)?.to_vec())
    }

    /// The picture of this kind. Reading it here leaves the system's copy
    /// counted in our memory, so a helper does it where there is one.
    fn picture(&self, kind: &NSString) -> Result<Big, Left> {
        let name = self.0.as_ref().map(|board| board.name().to_string());
        let count = self.count();
        let grabbed = name.and_then(|name| helper::grab(&name, count, &kind.to_string()));
        grabbed.unwrap_or_else(|| {
            // Without an answer it is read here, if it is still the same.
            if self.count() != count {
                return Err(Left::Changed);
            }
            self.taken(kind)
        })
    }

    /// The same, read by this process.
    fn taken(&self, kind: &NSString) -> Result<Big, Left> {
        autoreleasepool(|_| {
            let data = self.0.as_ref().and_then(|board| board.dataForType(kind));
            let data = data.ok_or(Left::Nothing)?;
            // SAFETY: nobody changes what the pasteboard handed over, and it
            // isn't kept longer than `data`.
            let bytes = unsafe { data.as_bytes_unchecked() };
            // SAFETY: the system's own constant name.
            let loose = kind.to_string() == unsafe { NSPasteboardTypeTIFF }.to_string();
            if loose && bytes.len() <= LARGEST_LOOSE {
                // Every point of it is written out in these.
                if let Some((packed, _)) = super::picture::convert(bytes, None) {
                    return Ok(packed.into());
                }
            }
            if bytes.len() > LARGEST_PICTURE {
                return Err(Left::Large);
            }
            Ok(Big::of(bytes))
        })
    }

    fn words(&self, kind: &NSString) -> Option<String> {
        Some(self.0.as_ref()?.stringForType(kind)?.to_string())
    }

    pub fn read(&self, kinds: &[String]) -> Result<Copied, Left> {
        autoreleasepool(|_| {
            let has = |kind: &NSString| {
                let kind = kind.to_string();
                kinds.contains(&kind)
            };
            // SAFETY: the system's own constant names, which never change.
            let (plain, url, html, rtf, png, tiff) = unsafe {
                (
                    NSPasteboardTypeString,
                    NSPasteboardTypeFileURL,
                    NSPasteboardTypeHTML,
                    NSPasteboardTypeRTF,
                    NSPasteboardTypePNG,
                    NSPasteboardTypeTIFF,
                )
            };
            let mut worn = Vec::new();
            let far = kinds.iter().any(|kind| kind == FAR);
            let content = if has(url) {
                if far {
                    return Err(Left::Far);
                }
                files(self.paths(url))?
            } else if has(plain) {
                let content = text(self.words(plain).ok_or(Left::Nothing)?)?;
                for kind in [html, rtf].into_iter().filter(|kind| has(kind)) {
                    let bytes = self.bytes(kind).unwrap_or_default();
                    worn.extend(dress(&kind.to_string(), bytes));
                }
                content
            } else {
                let jpeg = NSString::from_str(JPEG);
                let kind = [png, &*jpeg, tiff].into_iter().find(|kind| has(kind));
                let kind = kind.ok_or(Left::Nothing)?;
                if far {
                    return Err(Left::Far);
                }
                picture(self.picture(kind)?)?
            };
            let said = |kind: &str| {
                kinds
                    .iter()
                    .any(|k| k == kind)
                    .then(|| self.words(&NSString::from_str(kind)))
                    .flatten()
                    .filter(|said| !said.is_empty() && said.len() <= LONGEST_PAGE)
            };
            let shot = matches!(&content, Content::Picture(file) if super::shot::marked(file));
            Ok(Copied {
                content,
                dress: worn,
                page: said(PAGE),
                app: said(APP),
                shot,
                far,
            })
        })
    }

    fn paths(&self, url: &NSString) -> Vec<String> {
        let items = self.0.as_ref().and_then(|board| board.pasteboardItems());
        let Some(items) = items else {
            return Vec::new();
        };
        let path = |item: Retained<NSPasteboardItem>| {
            let url = NSURL::URLWithString(&*item.stringForType(url)?)?;
            // A file may be named by a number that only lasts until a restart.
            let url = url.filePathURL()?;
            Some(url.path()?.to_string())
        };
        items.iter().filter_map(path).collect()
    }

    pub fn put(&self, content: &[Content], worn: &[Dress], concealed: bool) -> Option<i64> {
        let board = self.0.as_ref()?;
        autoreleasepool(|_| {
            // SAFETY: the system's own constant names, which never change.
            let (plain, url, png, tiff) = unsafe {
                (
                    NSPasteboardTypeString,
                    NSPasteboardTypeFileURL,
                    NSPasteboardTypePNG,
                    NSPasteboardTypeTIFF,
                )
            };
            let mut items = Vec::new();
            for one in content {
                match one {
                    Content::Text(words) => {
                        let item = NSPasteboardItem::new();
                        item.setString_forType(&NSString::from_str(words), plain);
                        for look in worn {
                            let kind = NSString::from_str(&look.kind);
                            item.setData_forType(&NSData::with_bytes(&look.bytes), &kind);
                        }
                        items.push(item);
                    }
                    Content::Picture(bytes) => {
                        let item = NSPasteboardItem::new();
                        let jpeg = NSString::from_str(JPEG);
                        let kind = match bytes.get(..2) {
                            Some([0x89, b'P']) => png,
                            Some([0xff, 0xd8]) => &*jpeg,
                            _ => tiff,
                        };
                        item.setData_forType(&NSData::with_bytes(bytes), kind);
                        items.push(item);
                    }
                    Content::Files(paths) => {
                        for path in paths {
                            let item = NSPasteboardItem::new();
                            let file = NSURL::fileURLWithPath(&NSString::from_str(path));
                            item.setString_forType(&*file.absoluteString()?, url);
                            items.push(item);
                        }
                    }
                }
            }
            if concealed {
                let mark = NSString::from_str(crate::clipboard::CONCEALED);
                let marked = |item: &Retained<NSPasteboardItem>| {
                    item.setString_forType(&NSString::new(), &mark)
                };
                // Without the mark it isn't put there at all.
                if !items.iter().all(marked) {
                    return None;
                }
            }
            let items: Vec<_> = items.iter().map(|item| writes(item)).collect();
            if concealed {
                // Nor does it go to the person's other computers.
                board
                    .prepareForNewContentsWithOptions(NSPasteboardContentsOptions::CurrentHostOnly);
            } else {
                board.clearContents();
            }
            board
                .writeObjects(&NSArray::from_slice(&items))
                .then(|| board.changeCount() as i64)
        })
    }
}

fn writes(item: &NSPasteboardItem) -> &ProtocolObject<dyn NSPasteboardWriting> {
    ProtocolObject::from_ref(item)
}

/// The helper's part of [`Board::picture`]: the named pasteboard, if it still
/// holds what was counted.
pub fn grab(name: &str, count: i64, kind: &str) -> Result<Big, Left> {
    autoreleasepool(|_| {
        let board = NSPasteboard::pasteboardWithName(&NSString::from_str(name));
        let board = Board(Some(board));
        if board.count() != count {
            return Err(Left::Changed);
        }
        // The system may answer a helper differently. It never makes the
        // system ask: without a plain yes the one that started it reads.
        if board.may() != May::Read {
            return Err(Left::Nothing);
        }
        let bytes = board.taken(&NSString::from_str(kind))?;
        if board.count() != count {
            return Err(Left::Changed);
        }
        Ok(bytes)
    })
}

pub fn untouched() -> Duration {
    // Any kind of event at all; the binding has no name for it.
    let any = CGEventType(u32::MAX);
    let ago = CGEventSource::seconds_since_last_event_type(
        CGEventSourceStateID::CombinedSessionState,
        any,
    );
    Duration::try_from_secs_f64(ago).unwrap_or_default()
}

pub fn in_front() -> Option<(String, String)> {
    let app = NSWorkspace::sharedWorkspace().frontmostApplication()?;
    let id = app.bundleIdentifier()?.to_string();
    let name = app.localizedName().map(|name| name.to_string());
    Some((id, name.unwrap_or_default()))
}

/// What this app is called.
pub fn named(id: &str) -> String {
    let url = NSWorkspace::sharedWorkspace()
        .URLForApplicationWithBundleIdentifier(&NSString::from_str(id));
    let name = url.and_then(|url| url.lastPathComponent());
    let name = name.map(|name| name.to_string()).unwrap_or_default();
    name.trim_end_matches(".app").to_owned()
}

pub fn keep_out_of_backups(folder: &Path) -> bool {
    let Some(path) = folder.to_str() else {
        return false;
    };
    let url = NSURL::fileURLWithPath(&NSString::from_str(path));
    let yes = NSNumber::new_bool(true);
    // SAFETY: the key is one of the system's own, and takes a truth value.
    unsafe { url.setResourceValue_forKey_error(Some(&yes), NSURLIsExcludedFromBackupKey) }.is_ok()
}

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    static kAXTrustedCheckOptionPrompt: &'static CFString;
    fn AXIsProcessTrusted() -> u8;
    fn AXIsProcessTrustedWithOptions(options: *const CFDictionary) -> u8;
}

pub fn may_paste() -> bool {
    // SAFETY: it takes nothing and only looks.
    unsafe { AXIsProcessTrusted() != 0 }
}

pub fn ask_to_paste() {
    // SAFETY: a constant string of the system's.
    let prompt = unsafe { kAXTrustedCheckOptionPrompt };
    let yes = CFBoolean::new(true);
    let options = CFDictionary::from_slices(&[prompt], &[yes]);
    // SAFETY: the dictionary lives through the call.
    unsafe { AXIsProcessTrustedWithOptions(options.as_opaque()) };
}

pub fn paste() -> bool {
    let Some(key) = key_of('v') else {
        return false;
    };
    let source = CGEventSource::new(CGEventSourceStateID::CombinedSessionState);
    for down in [true, false] {
        let Some(event) = CGEvent::new_keyboard_event(source.as_deref(), key, down) else {
            return false;
        };
        CGEvent::set_flags(Some(&event), CGEventFlags::MaskCommand);
        CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&event));
    }
    true
}

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    static kTISPropertyUnicodeKeyLayoutData: &'static CFString;
    fn TISCopyCurrentASCIICapableKeyboardLayoutInputSource() -> *mut c_void;
    fn TISGetInputSourceProperty(source: *mut c_void, name: &CFString) -> *const CFData;
    fn CFRelease(what: *mut c_void);
    fn LMGetKbdType() -> u8;
    fn UCKeyTranslate(
        layout: *const u8,
        key: u16,
        action: u16,
        with: u32,
        keyboard: u32,
        options: u32,
        dead: *mut u32,
        room: usize,
        written: *mut usize,
        out: *mut u16,
    ) -> i32;
}

/// Where this letter lies on the person's keyboard.
fn key_of(letter: char) -> Option<u16> {
    const COMMAND: u32 = 1;
    const SHOWN: u16 = 3;
    // SAFETY: the source is released once below, and what it lends isn't used
    // after that. Every output is as large as its call is told.
    unsafe {
        let source = TISCopyCurrentASCIICapableKeyboardLayoutInputSource();
        if source.is_null() {
            return None;
        }
        let layout = TISGetInputSourceProperty(source, kTISPropertyUnicodeKeyLayoutData);
        let found = layout.as_ref().and_then(|layout| {
            (0..128).find(|key| {
                let (mut dead, mut written, mut out) = (0, 0, [0u16; 4]);
                let failed = UCKeyTranslate(
                    layout.byte_ptr(),
                    *key,
                    SHOWN,
                    COMMAND,
                    u32::from(LMGetKbdType()),
                    1,
                    &raw mut dead,
                    out.len(),
                    &raw mut written,
                    out.as_mut_ptr(),
                );
                failed == 0 && written == 1 && u32::from(out[0]) == u32::from(letter)
            })
        });
        CFRelease(source);
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Clipboard;

    fn with(kinds: &[(&str, &str)]) -> (Clipboard, Board) {
        let board = Board::made_up();
        let item = NSPasteboardItem::new();
        for (kind, words) in kinds {
            item.setString_forType(&NSString::from_str(words), &NSString::from_str(kind));
        }
        let own = board.0.as_ref().unwrap();
        own.clearContents();
        assert!(own.writeObjects(&NSArray::from_slice(&[writes(&item)])));
        (Clipboard::from_board(board.clone()), board)
    }

    impl Drop for Gone {
        fn drop(&mut self) {
            // SAFETY: a board only this test knows.
            unsafe { msg_send![&*self.0, releaseGlobally] }
        }
    }
    struct Gone(Retained<NSPasteboard>);

    #[test]
    fn what_an_app_marks_is_never_read() {
        for (mark, why) in [
            ("org.nspasteboard.ConcealedType", Left::Marked),
            ("org.nspasteboard.TransientType", Left::Passing),
            ("org.nspasteboard.AutoGeneratedType", Left::Passing),
        ] {
            let (clipboard, board) = with(&[("public.utf8-plain-text", "hidden"), (mark, "")]);
            let _gone = Gone(board.0.clone().unwrap());
            assert_eq!(clipboard.read(), Err(why), "{mark}");
        }
    }

    /// From another device only words are fetched, and a mark still comes
    /// first.
    #[test]
    fn from_another_device_only_words_are_read() {
        for (kind, mark, expected) in [
            ("public.utf8-plain-text", None, Ok(true)),
            ("public.png", None, Err(Left::Far)),
            ("public.tiff", None, Err(Left::Far)),
            ("public.file-url", None, Err(Left::Far)),
            (
                "public.utf8-plain-text",
                Some("org.nspasteboard.ConcealedType"),
                Err(Left::Marked),
            ),
        ] {
            let mut kinds = vec![(kind, "words"), (FAR, "")];
            kinds.extend(mark.map(|mark| (mark, "")));
            let (clipboard, board) = with(&kinds);
            let _gone = Gone(board.0.clone().unwrap());
            assert_eq!(
                clipboard.read().map(|copied| copied.far),
                expected,
                "{kind}"
            );
        }
    }

    #[test]
    fn everything_comes_back_as_it_was_put() {
        let clipboard = Clipboard::made_up();
        let _gone = Gone(clipboard.board().0.clone().unwrap());
        let worn = [Dress {
            kind: "public.html".into(),
            bytes: b"<b>words</b>".to_vec(),
        }];
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().canonicalize().unwrap().join("a file.txt");
        std::fs::write(&file, "x").unwrap();
        let all = [
            Content::Text("words\nand more".into()),
            Content::Picture(Big::of(&[0x89, b'P', b'N', b'G', 1, 2, 3])),
            Content::Files(vec![file.to_str().unwrap().into()]),
        ];
        for content in all {
            let count = clipboard
                .put(std::slice::from_ref(&content), &worn, false)
                .unwrap();
            assert_eq!(clipboard.count(), count);
            let copied = clipboard.read().unwrap();
            let words = matches!(content, Content::Text(_));
            assert_eq!(copied.content, content);
            assert_eq!(copied.dress, if words { worn.to_vec() } else { vec![] });
        }
    }

    #[test]
    fn a_page_says_where_words_came_from() {
        let (clipboard, board) = with(&[
            ("public.utf8-plain-text", "words"),
            (PAGE, "https://example.com/a"),
        ]);
        let _gone = Gone(board.0.clone().unwrap());
        let copied = clipboard.read().unwrap();
        assert_eq!(copied.page.as_deref(), Some("https://example.com/a"));
    }

    #[test]
    fn the_key_that_pastes_is_there() {
        assert!(key_of('v').is_some());
    }
}
