//! The clipboard, and the keys that paste.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData,
    GetClipboardFormatNameW, GetClipboardOwner, GetClipboardSequenceNumber, OpenClipboard,
    RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
};
use windows::Win32::System::Ole::{CF_DIB, CF_HDROP, CF_UNICODETEXT};
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetLastInputInfo, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT,
    KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP, LASTINPUTINFO, VIRTUAL_KEY, VK_CONTROL, VK_LWIN, VK_MENU,
    VK_RWIN, VK_SHIFT, VK_V,
};
use windows::Win32::UI::Shell::{DragQueryFileW, DROPFILES, HDROP};

pub use super::running::{in_front, named};
use crate::clipboard::{dress, files, picture, text, Content, Copied, Dress, Left, May};
use crate::Big;

/// Stands for an app's word that this is not for a history.
pub const NOT_FOR_HISTORY: &str = "\0";
const HISTORY: &str = "CanIncludeInClipboardHistory";
/// What this system has for its own history and for other computers, and what
/// programs that watch the clipboard agreed on.
const CLOUD: &str = "CanUploadToCloudClipboard";
const HIDDEN: &str = "ExcludeClipboardContentFromMonitorProcessing";
const TEXT: &str = "CF_UNICODETEXT";
const FILES: &str = "CF_HDROP";
const LOOSE: &str = "CF_DIB";
const HTML: &str = "HTML Format";
const RICH: &str = "Rich Text Format";
const PNG: &str = "PNG";
/// More than this is not even looked at.
const LARGEST: usize = 128 << 20;

#[derive(Clone)]
pub enum Board {
    Person,
    Made(Arc<Mutex<Made>>),
}

#[derive(Default)]
pub struct Made {
    count: i64,
    content: Option<Content>,
    dress: Vec<Dress>,
    concealed: bool,
}

/// The clipboard, open to this thread as long as this lives.
struct Open;

impl Open {
    fn now() -> Option<Self> {
        // Another app may hold it for a moment.
        for _ in 0..8 {
            // SAFETY: closed when this is dropped, on the same thread.
            if unsafe { OpenClipboard(None) }.is_ok() {
                return Some(Self);
            }
            std::thread::sleep(Duration::from_millis(12));
        }
        None
    }

    fn kinds(&self) -> Vec<String> {
        let mut kinds = Vec::new();
        let mut kind = 0;
        loop {
            // SAFETY: the clipboard is open; nothing after the last one.
            kind = unsafe { EnumClipboardFormats(kind) };
            if kind == 0 {
                return kinds;
            }
            let name = match u16::try_from(kind) {
                Ok(kind) if kind == CF_UNICODETEXT.0 => TEXT.to_owned(),
                Ok(kind) if kind == CF_HDROP.0 => FILES.to_owned(),
                Ok(kind) if kind == CF_DIB.0 => LOOSE.to_owned(),
                _ => {
                    let mut name = [0u16; 128];
                    // SAFETY: the buffer says how long it is.
                    let long = unsafe { GetClipboardFormatNameW(kind, &mut name) };
                    String::from_utf16_lossy(&name[..usize::try_from(long).unwrap_or(0)])
                }
            };
            if name == HISTORY && self.bytes(kind).is_none_or(|b| b.iter().all(|b| *b == 0)) {
                kinds.push(NOT_FOR_HISTORY.to_owned());
            }
            kinds.push(name);
        }
    }

    fn handle(&self, kind: u32) -> Option<HANDLE> {
        // SAFETY: the clipboard is open, and keeps what it lends.
        unsafe { GetClipboardData(kind) }.ok()
    }

    fn bytes(&self, kind: u32) -> Option<Vec<u8>> {
        self.lent(kind, <[u8]>::to_vec)
    }

    /// Lets `with` see what lies there, without a copy of it.
    fn lent<T>(&self, kind: u32, with: impl FnOnce(&[u8]) -> T) -> Option<T> {
        let lent = HGLOBAL(self.handle(kind)?.0);
        // SAFETY: the memory is the clipboard's while it is open; it is read
        // for as long as it says it is, between locking and unlocking.
        unsafe {
            let long = GlobalSize(lent);
            if long == 0 || long > LARGEST {
                return None;
            }
            let at = GlobalLock(lent);
            if at.is_null() {
                return None;
            }
            let seen = with(std::slice::from_raw_parts(at.cast::<u8>(), long));
            let _ = GlobalUnlock(lent);
            Some(seen)
        }
    }

    fn named(&self, name: &str) -> Option<Vec<u8>> {
        self.bytes(registered(name)?)
    }

    fn words(&self) -> Option<String> {
        let bytes = self.bytes(u32::from(CF_UNICODETEXT.0))?;
        let units = bytes.as_chunks::<2>().0.iter();
        let units: Vec<u16> = units
            .map(|two| u16::from_le_bytes(*two))
            .take_while(|unit| *unit != 0)
            .collect();
        Some(String::from_utf16_lossy(&units))
    }

    fn paths(&self) -> Vec<String> {
        let Some(list) = self.handle(u32::from(CF_HDROP.0)) else {
            return Vec::new();
        };
        let list = HDROP(list.0);
        // SAFETY: the list is the clipboard's while it is open, and every
        // buffer is as long as the call was told.
        unsafe {
            (0..DragQueryFileW(list, u32::MAX, None))
                .map(|i| {
                    let mut path = vec![0u16; DragQueryFileW(list, i, None) as usize + 1];
                    let long = DragQueryFileW(list, i, Some(&mut path)) as usize;
                    String::from_utf16_lossy(&path[..long])
                })
                .filter(|path| !path.is_empty())
                .collect()
        }
    }

    fn give(&self, kind: u32, bytes: &[u8]) -> bool {
        // SAFETY: the memory is as large as what is copied into it. The
        // clipboard owns it once it took it, and it is freed here if not.
        unsafe {
            let Ok(own) = GlobalAlloc(GMEM_MOVEABLE, bytes.len().max(1)) else {
                return false;
            };
            let at = GlobalLock(own);
            if at.is_null() {
                let _ = GlobalFree(Some(own));
                return false;
            }
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), at.cast::<u8>(), bytes.len());
            let _ = GlobalUnlock(own);
            let took = SetClipboardData(kind, Some(HANDLE(own.0))).is_ok();
            if !took {
                let _ = GlobalFree(Some(own));
            }
            took
        }
    }

    fn give_named(&self, name: &str, bytes: &[u8]) -> bool {
        registered(name).is_some_and(|kind| self.give(kind, bytes))
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: opened on this thread.
        let _ = unsafe { CloseClipboard() };
    }
}

fn registered(name: &str) -> Option<u32> {
    let name = HSTRING::from(name);
    // SAFETY: the name lives through the call.
    let kind = unsafe { RegisterClipboardFormatW(PCWSTR(name.as_ptr())) };
    (kind != 0).then_some(kind)
}

fn wide(text: &str) -> Vec<u8> {
    let units = text.encode_utf16().chain([0]);
    units.flat_map(u16::to_le_bytes).collect()
}

/// The page a piece of a page says it is from, in the lines before it.
fn page(html: &[u8]) -> Option<String> {
    let begins = &html[..html.len().min(2048)];
    let begins = String::from_utf8_lossy(begins);
    let page = begins
        .lines()
        .take(12)
        .find_map(|line| line.strip_prefix("SourceURL:"))?;
    Some(page.trim().to_owned()).filter(|page| page.starts_with("http"))
}

impl Board {
    pub fn of_the_person() -> Self {
        Self::Person
    }

    pub fn made_up() -> Self {
        Self::Made(Arc::default())
    }

    pub fn count(&self) -> i64 {
        match self {
            // SAFETY: only asks.
            Self::Person => i64::from(unsafe { GetClipboardSequenceNumber() }),
            Self::Made(made) => made.lock().map_or(0, |made| made.count),
        }
    }

    pub fn may(&self) -> May {
        May::Read
    }

    pub fn kinds(&self) -> Vec<String> {
        match self {
            Self::Person => Open::now().map_or_else(Vec::new, |open| open.kinds()),
            Self::Made(made) => match made.lock() {
                Ok(made) if made.concealed => vec![HIDDEN.to_owned()],
                _ => Vec::new(),
            },
        }
    }

    pub fn read(&self, kinds: &[String]) -> Result<Copied, Left> {
        if let Self::Made(made) = self {
            let made = made.lock().map_err(|_| Left::Nothing)?;
            return Ok(Copied {
                content: made.content.clone().ok_or(Left::Nothing)?,
                dress: made.dress.clone(),
                page: None,
                app: None,
                shot: false,
                far: false,
            });
        }
        let has = |name: &str| kinds.iter().any(|kind| kind == name);
        let mut worn = Vec::new();
        let mut from = None;
        let (owner, loose, packed) = {
            let open = Open::now().ok_or(Left::Changed)?;
            // SAFETY: only asks.
            let owner = unsafe { GetClipboardOwner() }.ok();
            if has(FILES) {
                let content = files(open.paths())?;
                drop(open);
                return Ok(copied(content, worn, None, owner));
            }
            if has(TEXT) {
                let content = text(open.words().ok_or(Left::Nothing)?)?;
                for name in [HTML, RICH].into_iter().filter(|name| has(name)) {
                    let bytes = open.named(name).unwrap_or_default();
                    if name == HTML {
                        from = page(&bytes);
                    }
                    worn.extend(dress(name, bytes));
                }
                drop(open);
                return Ok(copied(content, worn, from, owner));
            }
            let packed = has(PNG)
                .then(|| registered(PNG).and_then(|kind| open.lent(kind, Big::of)))
                .flatten();
            let loose = (packed.is_none() && has(LOOSE))
                .then(|| open.bytes(u32::from(CF_DIB.0)))
                .flatten();
            (owner, loose, packed)
        };
        // The clipboard is given back before the slow part.
        let bytes = match (packed, loose) {
            (Some(packed), _) => packed,
            (_, Some(loose)) => {
                let file = as_file(&loose).ok_or(Left::Nothing)?;
                let packed = super::picture::convert(&file, None);
                Big::from(packed.ok_or(Left::Nothing)?.0)
            }
            _ => return Err(Left::Nothing),
        };
        let mut copied = copied(picture(bytes)?, worn, None, owner);
        // Nothing in the file says so here; who put it there does.
        copied.shot = owner.is_some_and(super::running::takes_shots);
        Ok(copied)
    }

    pub fn put(&self, content: &[Content], worn: &[Dress], concealed: bool) -> Option<i64> {
        if let Self::Made(made) = self {
            let mut made = made.lock().ok()?;
            made.count += 1;
            made.content = content.first().cloned();
            let words = matches!(made.content, Some(Content::Text(_)));
            made.concealed = concealed;
            made.dress = if words { worn.to_vec() } else { Vec::new() };
            return Some(made.count);
        }
        // One thing of every kind has room on it.
        let (mut words, mut image, mut paths) = (None, None, Vec::new());
        for one in content {
            match one {
                Content::Text(text) => words = words.or(Some(text)),
                Content::Picture(bytes) => image = image.or(Some(bytes)),
                Content::Files(more) => paths.extend(more.iter().cloned()),
            }
        }
        let loose = image.and_then(|bytes| super::picture::loose(bytes));
        let open = Open::now()?;
        // SAFETY: the clipboard is open.
        unsafe { EmptyClipboard() }.ok()?;
        // The marks first, so that it never lies there without them.
        let mut all = !concealed
            || [HISTORY, CLOUD, HIDDEN]
                .iter()
                .all(|mark| open.give_named(mark, &0u32.to_le_bytes()));
        if !all {
            return None;
        }
        if let Some(words) = words {
            let words = words.replace('\n', "\r\n");
            all &= open.give(u32::from(CF_UNICODETEXT.0), &wide(&words));
            for look in worn {
                all &= open.give_named(&look.kind, &look.bytes);
            }
        }
        if let Some(bytes) = image {
            if bytes.starts_with(&[0x89, b'P']) {
                all &= open.give_named(PNG, bytes);
            }
            all &= loose.is_some_and(|loose| open.give(u32::from(CF_DIB.0), &loose));
        }
        if !paths.is_empty() {
            all &= open.give(u32::from(CF_HDROP.0), &dropped(&paths));
        }
        drop(open);
        all.then(|| self.count())
    }
}

fn copied(
    content: Content,
    dress: Vec<Dress>,
    page: Option<String>,
    owner: Option<HWND>,
) -> Copied {
    Copied {
        content,
        dress,
        page,
        app: owner.and_then(super::running::app_of),
        shot: false,
        far: false,
    }
}

/// A list of files as the shell reads it.
fn dropped(paths: &[String]) -> Vec<u8> {
    let head = DROPFILES {
        pFiles: size_of::<DROPFILES>() as u32,
        fWide: true.into(),
        ..Default::default()
    };
    // SAFETY: plain numbers without gaps, read as bytes while they live.
    let head = unsafe {
        std::slice::from_raw_parts((&raw const head).cast::<u8>(), size_of::<DROPFILES>())
    };
    let mut out = head.to_vec();
    for path in paths {
        out.extend(wide(path));
    }
    out.extend([0, 0]);
    out
}

/// The points of a picture as the file they would be.
fn as_file(loose: &[u8]) -> Option<Vec<u8>> {
    let number = |at: usize| {
        let four = loose.get(at..at + 4)?;
        Some(u32::from_le_bytes(four.try_into().ok()?))
    };
    let head = number(0)?;
    let (deep, packed, colours) = (number(12)? >> 16, number(16)?, number(32)?);
    let table = match (deep, colours) {
        (1..=8, 0) => 4 << deep,
        (_, colours) => colours.checked_mul(4)?,
    };
    // Three numbers say where the colours lie, behind an old header.
    let masks = if packed == 3 && head == 40 { 12 } else { 0 };
    let start = 14u32
        .checked_add(head)?
        .checked_add(table)?
        .checked_add(masks)?;
    let long = u32::try_from(loose.len()).ok()?.checked_add(14)?;
    let mut file = b"BM".to_vec();
    file.extend(long.to_le_bytes());
    file.extend([0; 4]);
    file.extend(start.to_le_bytes());
    file.extend_from_slice(loose);
    Some(file)
}

pub fn untouched() -> Duration {
    let mut last = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    // SAFETY: the answer lives through the call and says its size.
    let ago = unsafe {
        if !GetLastInputInfo(&mut last).as_bool() {
            return Duration::ZERO;
        }
        GetTickCount().wrapping_sub(last.dwTime)
    };
    Duration::from_millis(u64::from(ago))
}

/// The person's own folder for programs is in no backup of the system.
pub fn keep_out_of_backups(_: &std::path::Path) -> bool {
    true
}

/// Windows lets every program press keys, but for those above it.
pub fn may_paste() -> bool {
    true
}

pub fn ask_to_paste() {}

pub fn paste() -> bool {
    let key = |key: VIRTUAL_KEY, up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: key,
                dwFlags: if up {
                    KEYEVENTF_KEYUP
                } else {
                    KEYBD_EVENT_FLAGS(0)
                },
                ..Default::default()
            },
        },
    };
    // A key still held from the launcher would make other keys of these.
    let held = [VK_SHIFT, VK_MENU, VK_LWIN, VK_RWIN];
    // SAFETY: only asks.
    let held = held
        .into_iter()
        .filter(|key| unsafe { GetAsyncKeyState(i32::from(key.0)) } < 0);
    let mut keys: Vec<INPUT> = held.map(|held| key(held, true)).collect();
    keys.extend([
        key(VK_CONTROL, false),
        key(VK_V, false),
        key(VK_V, true),
        key(VK_CONTROL, true),
    ]);
    // SAFETY: every one of them is as large as is said.
    let sent = unsafe { SendInput(&keys, size_of::<INPUT>() as i32) };
    sent as usize == keys.len()
}
