//! GPUI already answers WM_GETOBJECT for the frame. A transparent, input-free
//! automation site per document preserves that root and both document trees.
use super::*;
use windows::{
    core::{implement, w, Error, Result as WinResult},
    Win32::{
        Foundation::{E_NOTIMPL, LPARAM, LRESULT, WPARAM},
        System::{Com::SAFEARRAY, Variant::VARIANT},
        UI::{
            Accessibility::*,
            Shell::{DefSubclassProc, GetWindowSubclass, SetWindowSubclass},
        },
    },
};

/// The browser's own window for a page. It stays out of sight, at the page's
/// place on screen, and holds the document's accessibility tree. WebView2's
/// provider for a page drawn in our content has no children, but it stands for
/// a window in ours that names the browser's.
fn page_window(provider: &IRawElementProviderSimple) -> Option<HWND> {
    unsafe {
        let handle = provider
            .HostRawElementProvider()
            .ok()?
            .GetPropertyValue(UIA_NativeWindowHandlePropertyId)
            .ok()?;
        let ours = HWND(i32::try_from(&handle).ok()? as isize as *mut _);
        let page = HWND(GetPropW(ours, w!("CrossProcessChildHWND")).0);
        IsWindow(Some(page)).as_bool().then_some(page)
    }
}

/// The page in the window's accessibility tree: a root for its site, and the
/// browser's window, which Windows continues into by itself. A point or the
/// focus leads to that window, but it is not listed as a child: Windows takes
/// it for one of the desktop's, so a search that walked into it would go on to
/// the desktop and never reach the rest of our window.
#[implement(
    IRawElementProviderSimple,
    IRawElementProviderFragment,
    IRawElementProviderFragmentRoot
)]
struct Node {
    site: HWND,
    page: Option<HWND>,
    content: bool,
}

impl Node {
    fn part(&self, content: bool) -> Self {
        Self {
            site: self.site,
            page: self.page,
            content,
        }
    }

    fn document(&self) -> WinResult<IRawElementProviderFragment> {
        if self.page.is_some() {
            Ok(self.part(true).into())
        } else {
            Err(Error::empty())
        }
    }
}

impl IRawElementProviderSimple_Impl for Node_Impl {
    fn ProviderOptions(&self) -> WinResult<ProviderOptions> {
        Ok(ProviderOptions_ServerSideProvider | ProviderOptions_UseComThreading)
    }
    fn GetPatternProvider(&self, _: UIA_PATTERN_ID) -> WinResult<windows_core::IUnknown> {
        Err(Error::empty())
    }
    fn GetPropertyValue(&self, _: UIA_PROPERTY_ID) -> WinResult<VARIANT> {
        Ok(VARIANT::default())
    }
    fn HostRawElementProvider(&self) -> WinResult<IRawElementProviderSimple> {
        let window = match self.page {
            Some(page) if self.content => page,
            _ => self.site,
        };
        unsafe { UiaHostProviderFromHwnd(window) }
    }
}

impl IRawElementProviderFragment_Impl for Node_Impl {
    fn Navigate(&self, direction: NavigateDirection) -> WinResult<IRawElementProviderFragment> {
        if self.content && direction == NavigateDirection_Parent {
            Ok(self.part(false).into())
        } else {
            Err(Error::empty())
        }
    }
    // Both parts are windows, which Windows names by itself.
    fn GetRuntimeId(&self) -> WinResult<*mut SAFEARRAY> {
        Ok(std::ptr::null_mut())
    }
    fn BoundingRectangle(&self) -> WinResult<UiaRect> {
        let mut r = RECT::default();
        unsafe { GetWindowRect(self.site, &mut r)? };
        Ok(UiaRect {
            left: r.left.into(),
            top: r.top.into(),
            width: (r.right - r.left).into(),
            height: (r.bottom - r.top).into(),
        })
    }
    fn GetEmbeddedFragmentRoots(&self) -> WinResult<*mut SAFEARRAY> {
        Ok(std::ptr::null_mut())
    }
    fn SetFocus(&self) -> WinResult<()> {
        Err(E_NOTIMPL.into())
    }
    fn FragmentRoot(&self) -> WinResult<IRawElementProviderFragmentRoot> {
        Ok(self.part(false).into())
    }
}

impl IRawElementProviderFragmentRoot_Impl for Node_Impl {
    fn ElementProviderFromPoint(&self, _: f64, _: f64) -> WinResult<IRawElementProviderFragment> {
        self.document()
    }
    fn GetFocus(&self) -> WinResult<IRawElementProviderFragment> {
        self.document()
    }
}

pub(super) struct Bridge {
    hwnd: HWND,
    identity: Box<u8>,
}

impl Bridge {
    pub fn new(parent: HWND) -> Result<Self> {
        unsafe {
            let hwnd = CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE,
                w!("STATIC"),
                w!(""),
                WS_CHILD,
                0,
                0,
                0,
                0,
                Some(parent),
                None,
                None,
                None,
            )?;
            let bridge = Self {
                hwnd,
                identity: Box::new(0),
            };
            if let Err(e) = SetWindowSubclass(hwnd, Some(provider), bridge.id(), 0).ok() {
                let _ = DestroyWindow(hwnd);
                return Err(e.into());
            }

            Ok(bridge)
        }
    }

    fn id(&self) -> usize {
        std::ptr::from_ref(&*self.identity) as usize
    }

    fn owned(&self) -> bool {
        unsafe { GetWindowSubclass(self.hwnd, Some(provider), self.id(), None).as_bool() }
    }

    pub fn place(&self, visible: Option<Rect>, dpi: f64) -> Result<()> {
        ensure!(self.owned());
        if let Some(r) = visible {
            // It paints nothing and lies over nothing that has to be painted
            // again. Without this, each move had the whole window drawn anew,
            // out of step with the screen.
            unsafe {
                SetWindowPos(
                    self.hwnd,
                    None,
                    (r.x * dpi).round() as i32,
                    (r.y * dpi).round() as i32,
                    (r.width * dpi).round() as i32,
                    (r.height * dpi).round() as i32,
                    SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOREDRAW,
                )?;
            }
        }
        Ok(())
    }

    pub fn focused(&self) {
        if self.owned() && unsafe { IsWindowVisible(self.hwnd).as_bool() } {
            unsafe { NotifyWinEvent(EVENT_OBJECT_FOCUS, self.hwnd, OBJID_CLIENT.0, 0) };
        }
    }

    pub fn show(&self, visible: bool) {
        if self.owned() {
            unsafe {
                let was_visible =
                    ShowWindow(self.hwnd, if visible { SW_SHOWNA } else { SW_HIDE }).as_bool();
                if visible != was_visible
                    && let Ok(parent) = GetParent(self.hwnd)
                {
                    NotifyWinEvent(EVENT_OBJECT_REORDER, parent, OBJID_CLIENT.0, 0);
                }
            }
        }
    }
}

impl Drop for Bridge {
    fn drop(&mut self) {
        if self.owned() {
            unsafe {
                let _ = DestroyWindow(self.hwnd);
            }
        }
    }
}

unsafe extern "system" fn provider(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    // Keep an ordinary visible automation site without painting over the
    // composition visual or intercepting pointer input.
    if msg == WM_PAINT {
        let _ = unsafe { windows::Win32::Graphics::Gdi::ValidateRect(Some(hwnd), None) };
        return LRESULT(0);
    }
    if matches!(msg, WM_ERASEBKGND | WM_PRINTCLIENT) {
        return LRESULT(1);
    }
    if msg == WM_NCHITTEST {
        return LRESULT(HTTRANSPARENT as isize);
    }
    if msg == WM_GETOBJECT && l.0 as i32 == UiaRootObjectId {
        if unsafe { IsWindowVisible(hwnd).as_bool() }
            && let Ok(parent) = unsafe { GetParent(hwnd) }
            && let Some(binding) = pointer::pages(parent)
                .into_iter()
                .filter_map(|p| p.live())
                .find(|b| b.accessibility.hwnd == hwnd)
        {
            let root: IRawElementProviderSimple = Node {
                site: hwnd,
                page: page_window(&binding.provider),
                content: false,
            }
            .into();
            return unsafe { UiaReturnRawElementProvider(hwnd, w, l, &root) };
        }
        return LRESULT(0);
    }
    unsafe { DefSubclassProc(hwnd, msg, w, l) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(x: i32, y: i32) -> HWND {
        unsafe {
            CreateWindowExW(
                WS_EX_NOACTIVATE,
                w!("STATIC"),
                w!(""),
                WS_POPUP,
                x,
                y,
                300,
                200,
                None,
                None,
                None,
                None,
            )
            .expect("window")
        }
    }

    #[test]
    fn a_point_leads_to_the_page_and_a_walk_stays_in_the_window() {
        let (site, page) = (window(40, 60), window(400, 60));
        let node = |page| -> IRawElementProviderFragmentRoot {
            Node {
                site,
                page,
                content: false,
            }
            .into()
        };
        unsafe {
            let root = node(Some(page));
            let fragment: IRawElementProviderFragment = root.cast().expect("fragment");
            let rect = fragment.BoundingRectangle().expect("rectangle");
            assert_eq!(
                (rect.left, rect.top, rect.width, rect.height),
                (40., 60., 300., 200.)
            );
            assert!(fragment.Navigate(NavigateDirection_FirstChild).is_err());

            let found = root.ElementProviderFromPoint(50., 70.).expect("page");
            let host = found
                .cast::<IRawElementProviderSimple>()
                .and_then(|found| found.HostRawElementProvider())
                .expect("host");
            let handle = host
                .GetPropertyValue(UIA_NativeWindowHandlePropertyId)
                .expect("handle");
            assert_eq!(i32::try_from(&handle).expect("number"), page.0 as i32);
            assert!(found.Navigate(NavigateDirection_Parent).is_ok());
            assert!(found.Navigate(NavigateDirection_NextSibling).is_err());

            // Without the browser's window there is only the site.
            assert!(node(None).ElementProviderFromPoint(50., 70.).is_err());
            let _ = DestroyWindow(site);
            let _ = DestroyWindow(page);
        }
    }
}
