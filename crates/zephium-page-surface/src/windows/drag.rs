use super::*;
use gpui::{AsyncWindowContext, ExternalPaths, FileDropEvent, PlatformInput};
use std::{cell::OnceCell, ffi::OsString, os::windows::ffi::OsStringExt, path::PathBuf};
use windows::{
    core::{implement, Ref, Result as WinResult},
    Win32::{
        Foundation::{DRAGDROP_E_NOTREGISTERED, E_POINTER, POINTL},
        System::{
            Com::{
                CoCreateInstance, IDataObject, CLSCTX_INPROC_SERVER, DVASPECT_CONTENT, FORMATETC,
                TYMED_HGLOBAL,
            },
            Ole::*,
            SystemServices::MODIFIERKEYS_FLAGS,
        },
        UI::Shell::{CLSID_DragDropHelper, DragQueryFileW, IDropTargetHelper, HDROP},
    },
};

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

    fn withdraw(&self) {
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
            if allowed & DROPEFFECT_COPY.0 != 0 && self.offer(client, drop) {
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
