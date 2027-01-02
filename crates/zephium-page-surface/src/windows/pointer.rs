use super::*;
use crate::press::Down;
use windows::Win32::{
    Foundation::{LPARAM, LRESULT, WPARAM},
    UI::{
        Input::Pointer::*,
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
    },
};

thread_local! {
    static PAGES:RefCell<Vec<Weak<Page>>>=const{RefCell::new(Vec::new())};
}

pub(super) fn pages(hwnd: HWND) -> Vec<Rc<Page>> {
    PAGES.with_borrow(|pages| {
        pages
            .iter()
            .filter_map(Weak::upgrade)
            .filter(|p| p.hwnd == hwnd)
            .collect()
    })
}

pub(super) fn register(page: &Rc<Page>) -> Result<()> {
    if pages(page.hwnd).is_empty() {
        unsafe {
            SetWindowSubclass(page.hwnd, Some(messages), 1, 0).ok()?;
        }
        if let Err(e) = drag::install(page.hwnd, page.window.clone()) {
            unsafe {
                let _ = RemoveWindowSubclass(page.hwnd, Some(messages), 1);
            }
            return Err(e);
        }
    }
    PAGES.with_borrow_mut(|pages| {
        pages.retain(|p| p.strong_count() > 0);
        pages.push(Rc::downgrade(page));
    });
    Ok(())
}

// Pages sit beneath GPUI's content, as WebKit views do on macOS, and show
// through the cutouts their elements paint; what paints later covers them.
pub(super) fn order(window: &Window, hwnd: HWND) -> Result<()> {
    let composition = window.enable_window_composition()?;
    let mut group = pages(hwnd);
    group.sort_by_key(|page| page.geometry.get().map(|(p, _)| p.order));
    let base = composition.base_surface();
    for page in group {
        composition.place_below(page.portal.id(), base)?;
    }
    Ok(())
}

pub(super) fn at(hwnd: HWND, client: POINT) -> Option<Rc<Page>> {
    pages(hwnd)
        .into_iter()
        .filter(|p| p.hit(client) && p.live().is_some())
        .max_by_key(|p| p.geometry.get().map(|(p, _)| p.order))
}

unsafe extern "system" fn messages(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    match msg {
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            crate::press::pressed();
            let client = POINT {
                x: l.0 as i16 as i32,
                y: (l.0 >> 16) as i16 as i32,
            };
            if at(hwnd, client).is_none() && pages(hwnd).iter().any(|page| page.keyboard.get()) {
                unsafe {
                    let _ = SetFocus(Some(hwnd));
                }
            }
        }
        // The window has the keyboard back, from another program or from a
        // page that let go of it. The page the person was in takes it again.
        WM_SETFOCUS => {
            for page in pages(hwnd) {
                page.resume();
            }
        }
        WM_POINTERDOWN | WM_POINTERUPDATE | WM_POINTERUP | WM_POINTERENTER | WM_POINTERLEAVE => {
            let id = w.0 as u16 as u32;
            if msg == WM_POINTERDOWN {
                forget_contact(hwnd, id);
            }
            match forward(hwnd, msg, id) {
                Ok(true) => return LRESULT(0),
                Ok(false) => {}
                Err(_) => {
                    // A failed handoff must not leave the id on a page if
                    // Windows promotes the contact to mouse input.
                    forget_contact(hwnd, id);
                }
            }
        }
        WM_NCPOINTERDOWN | WM_POINTERCAPTURECHANGED => forget_contact(hwnd, w.0 as u16 as u32),
        WM_CAPTURECHANGED => {
            for page in pages(hwnd) {
                page.buttons.set(0);
            }
        }
        WM_SETCURSOR if l.0 as u16 == HTCLIENT as u16 => {
            if let Some(page) = pages(hwnd)
                .into_iter()
                .find(|p| p.hover.get() && p.live().is_some())
            {
                page.cursor();
                return LRESULT(1);
            }
        }
        WM_MOVE | WM_DPICHANGED => {
            for p in pages(hwnd) {
                if let Some(b) = p.binding() {
                    if p.defer(&b) {
                        b.pending_position.set(true);
                        continue;
                    }
                    unsafe {
                        #[cfg(all(debug_assertions, feature = "measure", feature = "check-app"))]
                        b.trace("ParentPosition");
                        let _ = b.controller.NotifyParentWindowPositionChanged();
                    }
                }
            }
        }
        WM_NCDESTROY => {
            PAGES.with_borrow_mut(|pages| {
                pages.retain(|p| p.upgrade().is_some_and(|p| p.hwnd != hwnd))
            });
            unsafe {
                let _ = RemoveWindowSubclass(hwnd, Some(messages), 1);
            }
        }
        _ => {}
    }
    unsafe { DefSubclassProc(hwnd, msg, w, l) }
}

fn forget_contact(hwnd: HWND, id: u32) {
    for page in pages(hwnd) {
        let mut contacts = page.contacts.borrow_mut();
        if contacts.contains(&id) {
            contacts.retain(|held| *held != id);
            page.press.touch(None);
        }
    }
}

fn page_may_start(msg: u32, flags: POINTER_FLAGS, hit: u32) -> bool {
    hit == HTCLIENT
        && msg != WM_POINTERUP
        && (msg == WM_POINTERDOWN || !flags.contains(POINTER_FLAG_INCONTACT))
        && !flags.contains(POINTER_FLAG_CANCELED)
}

#[test]
fn a_contact_from_the_caption_cannot_be_adopted_by_a_page() {
    for hit in [HTMINBUTTON, HTMAXBUTTON, HTCLOSE, HTCAPTION, HTTOPRIGHT] {
        assert!(!page_may_start(WM_POINTERDOWN, POINTER_FLAG_INCONTACT, hit));
    }
    assert!(!page_may_start(
        WM_POINTERUPDATE,
        POINTER_FLAG_INCONTACT,
        HTCLIENT
    ));
    assert!(!page_may_start(WM_POINTERUP, POINTER_FLAG_UP, HTCLIENT));
    assert!(page_may_start(
        WM_POINTERDOWN,
        POINTER_FLAG_INCONTACT,
        HTCLIENT
    ));
    assert!(page_may_start(
        WM_POINTERUPDATE,
        POINTER_FLAG_INRANGE,
        HTCLIENT
    ));
}

fn forward(hwnd: HWND, msg: u32, id: u32) -> Result<bool> {
    let mut info = POINTER_INFO::default();
    unsafe {
        GetPointerInfo(id, &mut info)?;
    }
    if !matches!(info.pointerType, PT_PEN | PT_TOUCH) {
        return Ok(false);
    }
    // Capture provenance and the queued message's time before WM_NCHITTEST
    // or a controller call can dispatch another message. POINTER_INFO.dwTime
    // may be zero when the device supplies a performance counter instead.
    let time =
        (matches!(msg, WM_POINTERDOWN | WM_POINTERUP) && Page::by_device(hwnd)).then(|| unsafe {
            pdf::ticks(
                GetMessageTime() as u32,
                windows::Win32::System::SystemInformation::GetTickCount64(),
            )
        });
    let mut point = info.ptPixelLocation;
    unsafe {
        ScreenToClient(hwnd, &mut point).ok()?;
    }
    let held = pages(hwnd)
        .into_iter()
        .find(|p| p.contacts.borrow().contains(&id));
    // Keep an entire contact with the owner of its down. Implicit capture
    // can deliver a caption's updates and up as client pointer messages.
    if held.is_none() {
        let screen = info.ptPixelLocation;
        let packed = LPARAM((screen.x as u16 as isize) | ((screen.y as u16 as isize) << 16));
        let hit = unsafe { SendMessageW(hwnd, WM_NCHITTEST, Some(WPARAM(0)), Some(packed)) };
        if !page_may_start(msg, info.pointerFlags, hit.0 as u32) {
            return Ok(false);
        }
    }
    let Some(page) = held.or_else(|| at(hwnd, point)) else {
        return Ok(false);
    };
    let Some(binding) = page.live() else {
        return Ok(false);
    };
    let generation = page.generation.get();
    let local = |s| {
        page.client(s)
            .and_then(|c| page.local(c))
            .context("missing pointer geometry")
    };
    let contact = |r: RECT| -> Result<RECT> {
        let a = local(POINT {
            x: r.left,
            y: r.top,
        })?;
        let b = local(POINT {
            x: r.right,
            y: r.bottom,
        })?;
        Ok(RECT {
            left: a.x,
            top: a.y,
            right: b.x,
            bottom: b.y,
        })
    };
    unsafe {
        let pointer = binding.environment.CreateCoreWebView2PointerInfo()?;
        pointer.SetPointerId(id)?;
        pointer.SetPointerKind(info.pointerType.0 as u32)?;
        pointer.SetFrameId(info.frameId)?;
        pointer.SetPointerFlags(info.pointerFlags.0)?;
        pointer.SetTime(info.dwTime)?;
        pointer.SetHistoryCount(info.historyCount)?;
        pointer.SetInputData(info.InputData)?;
        pointer.SetKeyStates(info.dwKeyStates)?;
        pointer.SetPerformanceCount(info.PerformanceCount)?;
        pointer.SetButtonChangeKind(info.ButtonChangeType.0)?;
        pointer.SetPixelLocation(local(info.ptPixelLocation)?)?;
        pointer.SetPixelLocationRaw(local(info.ptPixelLocationRaw)?)?;
        pointer.SetHimetricLocation(info.ptHimetricLocation)?;
        pointer.SetHimetricLocationRaw(info.ptHimetricLocationRaw)?;
        let mut device = RECT::default();
        let mut display = RECT::default();
        GetPointerDeviceRects(info.sourceDevice, &mut device, &mut display)?;
        pointer.SetPointerDeviceRect(device)?;
        pointer.SetDisplayRect(contact(display)?)?;
        if info.pointerType == PT_PEN {
            let mut pen = POINTER_PEN_INFO::default();
            GetPointerPenInfo(id, &mut pen)?;
            pointer.SetPenFlags(pen.penFlags)?;
            pointer.SetPenMask(pen.penMask)?;
            pointer.SetPenPressure(pen.pressure)?;
            pointer.SetPenRotation(pen.rotation)?;
            pointer.SetPenTiltX(pen.tiltX)?;
            pointer.SetPenTiltY(pen.tiltY)?;
        } else {
            let mut touch = POINTER_TOUCH_INFO::default();
            GetPointerTouchInfo(id, &mut touch)?;
            pointer.SetTouchFlags(touch.touchFlags)?;
            pointer.SetTouchMask(touch.touchMask)?;
            pointer.SetTouchContact(contact(touch.rcContact)?)?;
            pointer.SetTouchContactRaw(contact(touch.rcContactRaw)?)?;
            pointer.SetTouchOrientation(touch.orientation)?;
            pointer.SetTouchPressure(touch.pressure)?;
        }
        if generation != page.generation.get() {
            return Ok(true);
        }
        // Register the contact before MoveFocus can pump messages. A stray
        // hover or release cannot finish a different contact's tap.
        let alone = {
            let mut contacts = page.contacts.borrow_mut();
            if msg == WM_POINTERDOWN {
                ensure!(contacts.len() < 64);
                if !contacts.contains(&id) {
                    contacts.push(id);
                }
            }
            let alone = contacts.as_slice() == [id];
            if msg == WM_POINTERUP || info.pointerFlags.contains(POINTER_FLAG_CANCELED) {
                contacts.retain(|held| *held != id);
            }
            alone
        };
        page.touched(msg, &info, point, alone, time);
        if msg == WM_POINTERDOWN {
            page.enter(&binding, COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC)?;
            if generation != page.generation.get() {
                return Ok(true);
            }
        }
        if let Err(error) = binding
            .visual
            .SendPointerInput(COREWEBVIEW2_POINTER_EVENT_KIND(msg as i32), &pointer)
        {
            page.press.clear();
            return Err(error.into());
        }
    }
    Ok(true)
}

impl Page {
    /// Notes a tap of one finger or the tip of a pen.
    fn touched(&self, msg: u32, info: &POINTER_INFO, at: POINT, alone: bool, time: Option<u64>) {
        if info.pointerFlags.contains(POINTER_FLAG_CANCELED) || !alone {
            self.press.touch(None);
        } else if msg == WM_POINTERDOWN {
            let tip = info.pointerFlags.contains(POINTER_FLAG_FIRSTBUTTON);
            self.press
                .touch(time.filter(|_| tip).map(|t| Down::tap(t, at.x, at.y)));
        } else if msg == WM_POINTERUP {
            self.press.lift(time.filter(|_| self.hit(at)), at.x, at.y);
        } else {
            self.press.slide(at.x, at.y);
        }
    }
}

pub(super) fn enter_focused(hwnd: HWND, window: &Window, reason: COREWEBVIEW2_MOVE_FOCUS_REASON) {
    if let Some(page) = pages(hwnd).into_iter().find(|p| p.focus.is_focused(window))
        && let Some(binding) = page.live()
    {
        let _ = page.enter(&binding, reason);
    }
}
