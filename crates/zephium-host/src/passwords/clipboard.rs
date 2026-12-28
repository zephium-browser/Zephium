//! A receipt for one write. Neither the timer nor shutdown needs the text.
pub const RETRY: std::time::Duration = std::time::Duration::from_millis(100);
#[cfg(target_os = "macos")]
mod native {
    use objc2::{msg_send, rc::Retained, runtime::ProtocolObject, ClassType};
    use objc2_app_kit::{
        NSPasteboard, NSPasteboardContentsOptions, NSPasteboardItem, NSPasteboardTypeString,
        NSPasteboardWriting,
    };
    use objc2_foundation::{NSArray, NSString};

    pub struct Copy(isize);

    fn general() -> Option<Retained<NSPasteboard>> {
        // SAFETY: AppKit class method returning a borrowed board. A session
        // without a pasteboard server can return nil despite the annotation.
        unsafe { msg_send![NSPasteboard::class(), generalPasteboard] }
    }

    pub fn write(secret: &str) -> Option<Copy> {
        put(&*general()?, secret)
    }

    fn marked(secret: &str) -> Option<Retained<NSPasteboardItem>> {
        let item = NSPasteboardItem::new();
        for marker in [
            "org.nspasteboard.ConcealedType",
            "org.nspasteboard.TransientType",
        ] {
            if !item.setString_forType(&NSString::new(), &NSString::from_str(marker)) {
                return None;
            }
        }
        // SAFETY: AppKit's immutable string type constant.
        if !item.setString_forType(&NSString::from_str(secret), unsafe {
            NSPasteboardTypeString
        }) {
            return None;
        }
        Some(item)
    }

    fn put(board: &NSPasteboard, secret: &str) -> Option<Copy> {
        let item = marked(secret)?;
        let object: &ProtocolObject<dyn NSPasteboardWriting> = ProtocolObject::from_ref(&*item);
        let items = NSArray::from_slice(&[object]);
        board.prepareForNewContentsWithOptions(NSPasteboardContentsOptions::CurrentHostOnly);
        board
            .writeObjects(&items)
            .then(|| Copy(board.changeCount()))
    }
    impl Copy {
        pub fn clear(&self) -> bool {
            let Some(board) = general() else { return false };
            self.clear_from(&board);
            true
        }

        fn clear_from(&self, board: &NSPasteboard) {
            if board.changeCount() == self.0 {
                board.clearContents();
            }
        }
    }

    #[test]
    fn text_and_both_privacy_markers_travel_as_one_item() {
        let item = marked("fixture").unwrap();
        let types = item.types();
        for marker in [
            "org.nspasteboard.ConcealedType",
            "org.nspasteboard.TransientType",
            "public.utf8-plain-text",
        ] {
            assert!(types.containsObject(&NSString::from_str(marker)));
        }
    }

    /// Requires a desktop session. Never touch the general clipboard.
    #[cfg(debug_assertions)]
    pub fn check_expiry() -> bool {
        // SAFETY: as for general(), but creates a fresh private pasteboard.
        let board: Option<Retained<NSPasteboard>> =
            unsafe { msg_send![NSPasteboard::class(), pasteboardWithUniqueName] };
        let Some(board) = board else { return false };
        let Some(first) = put(&board, "fixture") else {
            return false;
        };
        let Some(second) = put(&board, "fixture") else {
            return false;
        };
        let count = board.changeCount();
        first.clear_from(&board);
        if board.changeCount() != count {
            return false;
        }
        second.clear_from(&board);
        board.changeCount() != count
    }
}

#[cfg(windows)]
mod native {
    use windows::core::w;
    use windows::Win32::{
        Foundation::{GlobalFree, HANDLE},
        System::{
            DataExchange::{
                CloseClipboard, EmptyClipboard, GetClipboardSequenceNumber, OpenClipboard,
                RegisterClipboardFormatW, SetClipboardData,
            },
            Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE},
            Ole::CF_UNICODETEXT,
        },
        UI::Input::KeyboardAndMouse::GetActiveWindow,
    };
    use zeroize::{Zeroize, Zeroizing};

    pub struct Copy(u32);
    struct Open;
    impl Drop for Open {
        fn drop(&mut self) {
            // SAFETY: created only after opening on this thread.
            unsafe {
                let _ = CloseClipboard();
            }
        }
    }

    fn put(format: u32, bytes: &[u8]) -> Option<()> {
        // SAFETY: a movable block of exactly this size, locked for the copy.
        // SetClipboardData takes ownership only on success.
        unsafe {
            let block = GlobalAlloc(GMEM_MOVEABLE, bytes.len()).ok()?;
            let ptr = GlobalLock(block).cast::<u8>();
            if !ptr.is_null() {
                ptr.copy_from_nonoverlapping(bytes.as_ptr(), bytes.len());
                let _ = GlobalUnlock(block);
                if SetClipboardData(format, Some(HANDLE(block.0))).is_ok() {
                    return Some(());
                }
                let ptr = GlobalLock(block).cast::<u8>();
                if !ptr.is_null() {
                    std::slice::from_raw_parts_mut(ptr, bytes.len()).zeroize();
                    let _ = GlobalUnlock(block);
                }
            }
            let _ = GlobalFree(Some(block));
            None
        }
    }

    pub fn write(secret: &str) -> Option<Copy> {
        // SAFETY: this is the calling thread's active window, if any.
        write_owned(secret, unsafe { GetActiveWindow() })
    }

    /// During quit the owning window is hidden but still alive.
    pub fn rescue(text: &str, window: isize) -> bool {
        use windows::Win32::{
            Foundation::HWND, System::Threading::GetCurrentThreadId,
            UI::WindowsAndMessaging::GetWindowThreadProcessId,
        };
        let owner = HWND(window as *mut _);
        // SAFETY: only use a handle that still belongs to this UI thread.
        if unsafe { GetWindowThreadProcessId(owner, None) != GetCurrentThreadId() } {
            return false;
        }
        write_owned(text, owner).is_some()
    }

    fn write_owned(secret: &str, owner: windows::Win32::Foundation::HWND) -> Option<Copy> {
        let mut bytes = Zeroizing::new(Vec::with_capacity((secret.len() + 1) * 2));
        for unit in secret.encode_utf16().chain([0]) {
            bytes.extend_from_slice(&unit.to_le_bytes());
        }
        // SAFETY: the foreground thread owns the window. Install all exclusions
        // before the text, with the clipboard held exclusively throughout.
        unsafe {
            if owner.is_invalid() {
                return None;
            }
            OpenClipboard(Some(owner)).ok()?;
            let _open = Open;
            EmptyClipboard().ok()?;
            for name in [
                w!("ExcludeClipboardContentFromMonitorProcessing"),
                w!("CanIncludeInClipboardHistory"),
                w!("CanUploadToCloudClipboard"),
            ] {
                let format = RegisterClipboardFormatW(name);
                if format == 0 {
                    return None;
                }
                put(format, &0u32.to_le_bytes())?;
            }
            put(CF_UNICODETEXT.0.into(), &bytes)?;
            let sequence = GetClipboardSequenceNumber();
            if sequence == 0 {
                let _ = EmptyClipboard();
                return None;
            }
            Some(Copy(sequence))
        }
    }
    impl Copy {
        pub fn clear(&self) -> bool {
            // SAFETY: check ownership inside the same exclusive open as the clear.
            unsafe {
                if OpenClipboard(None).is_err() {
                    return false;
                }
                let _open = Open;
                GetClipboardSequenceNumber() != self.0 || EmptyClipboard().is_ok()
            }
        }
    }
}

pub use native::{write, Copy};

#[cfg(all(debug_assertions, target_os = "macos"))]
pub use native::check_expiry;

#[cfg(windows)]
pub use native::rescue;
