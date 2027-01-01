use super::*;
use crate::dragged::{
    bitmap, choose, fragment, url_and_title, wide, Carried, Drag, Dragged, Listener, MAX_HTML,
    MAX_PICTURE, MAX_TEXT, MAX_URL,
};
use gpui::{AsyncWindowContext, ExternalPaths, FileDropEvent, PlatformInput};
use std::{cell::OnceCell, ffi::OsString, os::windows::ffi::OsStringExt, path::PathBuf};
use windows::{
    core::{implement, w, Ref, Result as WinResult, PCWSTR},
    Win32::{
        Foundation::{DRAGDROP_E_NOTREGISTERED, E_POINTER, POINTL, S_OK},
        System::{
            Com::{
                CoCreateInstance, IDataObject, CLSCTX_INPROC_SERVER, DVASPECT_CONTENT, FORMATETC,
                TYMED_HGLOBAL,
            },
            DataExchange::RegisterClipboardFormatW,
            Memory::{GlobalLock, GlobalSize, GlobalUnlock},
            Ole::*,
            SystemServices::MODIFIERKEYS_FLAGS,
        },
        UI::{
            HiDpi::GetDpiForWindow,
            Shell::{CLSID_DragDropHelper, DragQueryFileW, IDropTargetHelper, HDROP},
        },
    },
};

thread_local! {
    /// Who is told about what is dragged over each window's canvas.
    static CATCHES: RefCell<Vec<(isize, Rc<Listener>)>> = const { RefCell::new(Vec::new()) };
    /// The page a button is held on. What is dragged then comes out of it: the
    /// system itself doesn't say where a drag began.
    static HELD: Cell<Option<ItemId>> = const { Cell::new(None) };
}

pub(super) fn held(page: Option<ItemId>) {
    HELD.set(page);
}

/// Takes the drags over one window's canvas until it is dropped.
pub struct Catch {
    window: isize,
    listener: Rc<Listener>,
}

impl Catch {
    /// Where in the window a drop is taken, from its top left. All of it until
    /// this is called. A live page keeps what is dragged over it either way.
    pub fn canvas(&self, rects: &[Rect]) {
        self.listener.set_canvas(rects);
    }
}

impl Drop for Catch {
    fn drop(&mut self) {
        CATCHES.with_borrow_mut(|catches| {
            catches.retain(|(window, listener)| {
                *window != self.window || !Rc::ptr_eq(listener, &self.listener)
            });
        });
    }
}

/// Tells `on` about links, pictures and text dragged over the window. Files
/// stay GPUI's. It is our drop target that hears them, which the window gets
/// with its first composed page.
pub fn catch_drags(
    window: &mut Window,
    cx: &mut App,
    on: impl FnMut(Drag, &mut Window, &mut App) + 'static,
) -> Result<Catch> {
    let RawWindowHandle::Win32(handle) = HasWindowHandle::window_handle(window)?.as_raw() else {
        bail!("Win32 window required")
    };
    let window_id = handle.hwnd.get();
    let listener = Listener::new(window, cx, on);
    CATCHES.with_borrow_mut(|catches| {
        catches.retain(|(window, _)| *window != window_id);
        catches.push((window_id, listener.clone()));
    });
    Ok(Catch {
        window: window_id,
        listener,
    })
}

fn listener(hwnd: HWND) -> Option<Rc<Listener>> {
    CATCHES.with_borrow(|catches| {
        catches
            .iter()
            .find(|(window, _)| *window == hwnd.0 as isize)
            .map(|(_, listener)| listener.clone())
    })
}

#[implement(IDropTarget)]
struct Drops {
    hwnd: HWND,
    window: AsyncWindowContext,
    /// Draws what is being dragged under the pointer.
    picture: OnceCell<Option<IDropTargetHelper>>,
    /// The files being dragged, for the window's own content.
    files: RefCell<Vec<PathBuf>>,
    /// Whether the window's content has been told of the files.
    offered: Cell<bool>,
    /// The drag has no files and something the canvas may take.
    web: Cell<bool>,
    /// Who was told that it is over the canvas.
    over: RefCell<Option<Rc<Listener>>>,
    object: RefCell<Option<IDataObject>>,
    current: RefCell<Option<(Weak<Page>, u64)>>,
}

pub(super) fn install(hwnd: HWND, window: AsyncWindowContext) -> Result<()> {
    let target: IDropTarget = Drops {
        hwnd,
        window,
        picture: OnceCell::new(),
        files: RefCell::default(),
        offered: Cell::new(false),
        web: Cell::new(false),
        over: RefCell::default(),
        object: RefCell::default(),
        current: RefCell::default(),
    }
    .into();
    // OLE allows one target per window, so this one takes the place of GPUI's
    // and passes on what is not over a page.
    unsafe {
        if let Err(e) = RevokeDragDrop(hwnd)
            && e.code() != DRAGDROP_E_NOTREGISTERED
        {
            return Err(e.into());
        }
        RegisterDragDrop(hwnd, &target)?;
    }
    Ok(())
}

/// The files a drag carries, or none.
fn files(data: &IDataObject) -> Vec<PathBuf> {
    let format = FORMATETC {
        cfFormat: CF_HDROP.0,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    };
    unsafe {
        let Ok(mut medium) = data.GetData(&format) else {
            return Vec::new();
        };
        let drop = HDROP(medium.u.hGlobal.0);
        let count = if drop.is_invalid() {
            0
        } else {
            DragQueryFileW(drop, u32::MAX, None)
        };
        let paths = (0..count)
            .filter_map(|i| {
                let mut name = vec![0; DragQueryFileW(drop, i, None) as usize + 1];
                let length = DragQueryFileW(drop, i, Some(&mut name)) as usize;
                (length > 0).then(|| OsString::from_wide(&name[..length]).into())
            })
            .collect();
        ReleaseStgMedium(&mut medium);
        paths
    }
}

/// The formats of a drag out of a page that have no fixed number.
#[derive(Clone, Copy)]
struct Formats {
    url: u16,
    listed: u16,
    html: u16,
    png: u16,
}

impl Formats {
    fn get() -> Self {
        // Registering gives the number a name already has, and reads nothing.
        let named = |name: PCWSTR| unsafe { RegisterClipboardFormatW(name) as u16 };
        Self {
            url: named(w!("UniformResourceLocatorW")),
            listed: named(w!("text/x-moz-url")),
            html: named(w!("HTML Format")),
            png: named(w!("PNG")),
        }
    }
}

fn format(kind: u16) -> FORMATETC {
    FORMATETC {
        cfFormat: kind,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    }
}

fn has(data: &IDataObject, kind: u16) -> bool {
    kind != 0 && unsafe { data.QueryGetData(&format(kind)) } == S_OK
}

/// Whether there is something the canvas may take, without reading it.
fn from_a_page(data: &IDataObject) -> bool {
    let formats = Formats::get();
    [
        formats.url,
        formats.listed,
        formats.html,
        formats.png,
        CF_UNICODETEXT.0,
        CF_DIB.0,
    ]
    .into_iter()
    .any(|kind| has(data, kind))
}

/// One format's bytes, unless there are more than `limit`.
fn bytes(data: &IDataObject, kind: u16, limit: usize) -> Option<Vec<u8>> {
    if !has(data, kind) {
        return None;
    }
    unsafe {
        let mut medium = data.GetData(&format(kind)).ok()?;
        let mut taken = None;
        if medium.tymed == TYMED_HGLOBAL.0 as u32 {
            let memory = medium.u.hGlobal;
            let size = GlobalSize(memory);
            if size > 0 && size <= limit {
                let start = GlobalLock(memory).cast::<u8>();
                if !start.is_null() {
                    taken = Some(std::slice::from_raw_parts(start, size).to_vec());
                    let _ = GlobalUnlock(memory);
                }
            }
        }
        ReleaseStgMedium(&mut medium);
        taken
    }
}

/// Reads the drag's own data object, and never the clipboard.
fn carried(data: &IDataObject) -> Carried {
    let formats = Formats::get();
    // A block of memory may be larger than what was asked for it.
    let string = |kind, limit: usize| {
        let text = wide(&bytes(data, kind, 2 * limit + 4096)?);
        (!text.is_empty() && text.len() <= limit).then_some(text)
    };
    let (listed, title) = string(formats.listed, 2 * MAX_URL)
        .map(|list| url_and_title(&list))
        .unwrap_or_default();
    let png = bytes(data, formats.png, MAX_PICTURE);
    let pictured = png.is_some() || has(data, formats.png) || has(data, CF_DIB.0);
    Carried {
        url: string(formats.url, MAX_URL).or(listed),
        title,
        text: string(CF_UNICODETEXT.0, MAX_TEXT),
        html: bytes(data, formats.html, MAX_HTML).and_then(|html| fragment(&html)),
        bytes: png.or_else(|| bitmap(&bytes(data, CF_DIB.0, MAX_PICTURE)?)),
        pictured,
        // What was dragged before is never handed over again here.
        on_picture: None,
    }
}

impl Drops {
    fn picture(&self) -> Option<&IDropTargetHelper> {
        self.picture
            .get_or_init(|| unsafe {
                CoCreateInstance(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER).ok()
            })
            .as_ref()
    }

    /// Passes a drag on to the window's content, where `client` is in pixels.
    fn tell(
        &self,
        client: POINT,
        event: impl FnOnce(gpui::Point<gpui::Pixels>) -> FileDropEvent + 'static,
    ) {
        self.window
            .spawn(async move |cx| {
                let _ = cx.update(|window, cx| {
                    let scale = window.scale_factor();
                    let at = point(px(client.x as f32 / scale), px(client.y as f32 / scale));
                    window.dispatch_event(PlatformInput::FileDrop(event(at)), cx);
                });
            })
            .detach();
    }

    /// Offers the files to the window's content, outside every page.
    fn offer(&self, client: POINT, drop: bool) -> bool {
        let files = self.files.borrow();
        if files.is_empty() {
            return false;
        }
        if !self.offered.replace(true) {
            let paths = ExternalPaths(files.iter().cloned().collect());
            self.tell(client, |position| FileDropEvent::Entered {
                position,
                paths,
            });
        } else if !drop {
            self.tell(client, |position| FileDropEvent::Pending { position });
        }
        if drop {
            self.offered.set(false);
            self.tell(client, |position| FileDropEvent::Submit { position });
        }
        true
    }

    fn left_canvas(&self) {
        if let Some(listener) = self.over.take() {
            listener.tell(Drag::Left);
        }
    }

    /// Tells the canvas of a drag without files, and says what would become of
    /// it there.
    fn canvas(&self, client: POINT, allowed: u32, drop: bool) -> DROPEFFECT {
        // Never a move, which would take the words out of where they are.
        let effect = [DROPEFFECT_COPY, DROPEFFECT_LINK]
            .into_iter()
            .find(|effect| allowed & effect.0 != 0);
        let scale = unsafe { GetDpiForWindow(self.hwnd) }.max(1) as f32 / 96.;
        let at = point(px(client.x as f32 / scale), px(client.y as f32 / scale));
        let listener = listener(self.hwnd).filter(|listener| listener.takes(at));
        let (Some(effect), Some(listener)) = (effect, listener) else {
            self.left_canvas();
            return DROPEFFECT_NONE;
        };
        if !drop {
            self.over.replace(Some(listener.clone()));
            listener.tell(Drag::Over(at));
            return effect;
        }
        // Reading may run other work, so no borrow is held over it.
        let data = self.object.borrow().clone();
        let what = data.and_then(|data| choose(carried(&data)));
        let Some(what) = what else {
            self.left_canvas();
            return DROPEFFECT_NONE;
        };
        self.over.take();
        listener.tell(Drag::Dropped(Dragged {
            what,
            from: HELD.take(),
            at,
        }));
        effect
    }

    fn withdraw(&self) {
        self.left_canvas();
        if self.offered.replace(false) {
            self.tell(POINT::default(), |_| FileDropEvent::Exited);
        }
    }

    fn leave(&self) -> WinResult<()> {
        let Some((old, generation)) = self.current.take() else {
            return Ok(());
        };
        let Some(page) = old.upgrade().filter(|p| p.generation.get() == generation) else {
            self.object.take();
            return Ok(());
        };
        if let Some(binding) = page.binding() {
            unsafe {
                binding
                    .visual
                    .cast::<ICoreWebView2CompositionController3>()?
                    .DragLeave()?;
            }
        }
        Ok(())
    }

    fn route(
        &self,
        key: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
        drop: bool,
    ) -> WinResult<()> {
        if effect.is_null() {
            return Err(E_POINTER.into());
        }
        let mut allowed = unsafe { (*effect).0 };
        unsafe {
            *effect = DROPEFFECT_NONE;
        }
        let mut client = POINT { x: pt.x, y: pt.y };
        unsafe {
            ScreenToClient(self.hwnd, &mut client).ok()?;
        }
        let Some(page) = pointer::at(self.hwnd, client) else {
            let left = self.leave();
            if self.web.get() {
                let chosen = self.canvas(client, allowed, drop);
                unsafe {
                    *effect = chosen;
                }
            } else if allowed & DROPEFFECT_COPY.0 != 0 && self.offer(client, drop) {
                unsafe {
                    *effect = DROPEFFECT_COPY;
                }
            }
            return left;
        };
        self.withdraw();
        let generation = page.generation.get();
        let previous = self.current.borrow().clone();
        let same = previous
            .as_ref()
            .is_some_and(|(p, _)| p.ptr_eq(&Rc::downgrade(&page)));
        if same && previous.is_some_and(|(_, seen)| seen != generation) {
            // A navigation retired the target. Require a fresh OLE DragEnter.
            self.current.take();
            self.object.take();
            return Ok(());
        }
        if !same {
            self.leave()?;
            if drop {
                return Ok(());
            }
        }
        let Some(binding) = page.live() else {
            return Ok(());
        };
        let Some(local) = page.local(client) else {
            return Ok(());
        };
        let Some(data) = self.object.borrow().clone() else {
            return Ok(());
        };
        let target = binding
            .visual
            .cast::<ICoreWebView2CompositionController3>()?;
        unsafe {
            if !same {
                target.DragEnter(&data, key.0, local, &mut allowed)?;
                self.current
                    .replace(Some((Rc::downgrade(&page), generation)));
            }
            if drop {
                self.current.take();
                target.Drop(&data, key.0, local, &mut allowed)?;
            } else if same {
                target.DragOver(key.0, local, &mut allowed)?;
            }
            if page.generation.get() == generation && page.live().is_some() {
                *effect = DROPEFFECT(allowed);
            }
        }
        Ok(())
    }
}

impl IDropTarget_Impl for Drops_Impl {
    fn DragEnter(
        &self,
        data: Ref<'_, IDataObject>,
        key: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> WinResult<()> {
        self.leave()?;
        let data = data.ok()?;
        self.object.replace(Some(data.clone()));
        self.withdraw();
        self.files.replace(files(data));
        self.web
            .set(self.files.borrow().is_empty() && from_a_page(data));
        let result = self.route(key, pt, effect, false);
        if let Some(picture) = self.picture() {
            let at = POINT { x: pt.x, y: pt.y };
            unsafe {
                let _ = picture.DragEnter(self.hwnd, data, &at, *effect);
            }
        }
        result
    }
    fn DragOver(
        &self,
        key: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> WinResult<()> {
        let result = self.route(key, pt, effect, false);
        if let Some(picture) = self.picture() {
            let at = POINT { x: pt.x, y: pt.y };
            unsafe {
                let _ = picture.DragOver(&at, *effect);
            }
        }
        result
    }
    fn DragLeave(&self) -> WinResult<()> {
        if let Some(picture) = self.picture() {
            unsafe {
                let _ = picture.DragLeave();
            }
        }
        self.withdraw();
        self.files.take();
        self.object.take();
        self.leave()
    }
    fn Drop(
        &self,
        data: Ref<'_, IDataObject>,
        key: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> WinResult<()> {
        let data = data.ok()?;
        if self.object.borrow().is_some() {
            self.object.replace(Some(data.clone()));
        }
        let result = self.route(key, pt, effect, true);
        if let Some(picture) = self.picture() {
            let at = POINT { x: pt.x, y: pt.y };
            unsafe {
                let _ = picture.Drop(data, &at, *effect);
            }
        }
        self.withdraw();
        self.files.take();
        self.object.take();
        result
    }
}
