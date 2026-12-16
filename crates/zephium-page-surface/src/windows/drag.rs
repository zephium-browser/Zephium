use super::*;
use windows::{
    core::{implement, Ref, Result as WinResult},
    Win32::{
        Foundation::{DRAGDROP_E_NOTREGISTERED, E_POINTER, POINTL},
        System::{Com::IDataObject, Ole::*, SystemServices::MODIFIERKEYS_FLAGS},
    },
};

#[implement(IDropTarget)]
struct Drops {
    hwnd: HWND,
    object: RefCell<Option<IDataObject>>,
    current: RefCell<Option<(Weak<Page>, u64)>>,
}

pub(super) fn install(hwnd: HWND) -> Result<()> {
    let target: IDropTarget = Drops {
        hwnd,
        object: RefCell::default(),
        current: RefCell::default(),
    }
    .into();
    // OLE allows one target per HWND. The native browser owns the entire window.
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

impl Drops {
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
            return self.leave();
        };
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
        self.object.replace(Some(data.ok()?.clone()));
        self.route(key, pt, effect, false)
    }
    fn DragOver(
        &self,
        key: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> WinResult<()> {
        self.route(key, pt, effect, false)
    }
    fn DragLeave(&self) -> WinResult<()> {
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
        if self.object.borrow().is_some() {
            self.object.replace(Some(data.ok()?.clone()));
        }
        let result = self.route(key, pt, effect, true);
        self.object.take();
        result
    }
}
