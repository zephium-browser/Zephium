//! AccessKit supplies the frame's children itself, bypassing NSView's normal
//! subview traversal. Chain its three entry points on this content view only.
use super::*;
use objc2::{
    msg_send,
    runtime::{AnyClass, AnyObject, ClassBuilder, NSObjectProtocol, Sel},
    sel, Message,
};
use objc2_app_kit::{
    NSAccessibilityLayoutChangedNotification, NSAccessibilityPostNotification,
    NSAccessibilityUnignoredChildrenForOnlyChild,
};
use objc2_foundation::NSArray;
use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
    sync::OnceLock,
};

static BASE: OnceLock<&'static AnyClass> = OnceLock::new();
thread_local! {
    static PAGES:RefCell<Vec<Weak<Page>>>=const{RefCell::new(Vec::new())};
}

pub(super) struct Page {
    scaler: Retained<NSView>,
    placement: Cell<Option<Placement>>,
    shown: Cell<bool>,
    overlays: RefCell<Vec<Rect>>,
}

impl Page {
    pub fn attach(scaler: &NSView, window: &Window) -> Result<Rc<Self>> {
        use raw_window_handle::HasWindowHandle;
        let RawWindowHandle::AppKit(raw) = HasWindowHandle::window_handle(window)?.as_raw() else {
            anyhow::bail!("AppKit frame required")
        };
        // SAFETY: GPUI owns the frame on this thread. The subclass adds no
        // storage and retains the original dispatch for all non-page queries.
        let view = unsafe { raw.ns_view.cast::<NSView>().as_ref() };
        let content = view
            .window()
            .and_then(|w| w.contentView())
            .context("no content view")?;
        let object: &AnyObject = &content;
        let name = c"ZephiumPageAccessibility";
        if !AnyClass::get(name).is_some_and(|class| content.isKindOfClass(class)) {
            let base = object.class();
            ensure!(std::ptr::eq(*BASE.get_or_init(|| base), base));
            let class = if let Some(class) = AnyClass::get(name) {
                ensure!(class.superclass().is_some_and(|s| std::ptr::eq(s, base)));
                class
            } else {
                let mut builder = ClassBuilder::new(name, base).context("accessibility bridge")?;
                unsafe {
                    builder.add_method(
                        sel!(accessibilityChildren),
                        children as unsafe extern "C-unwind" fn(_, _) -> _,
                    );
                    builder.add_method(
                        sel!(accessibilityHitTest:),
                        hit as unsafe extern "C-unwind" fn(_, _, _) -> _,
                    );
                    builder.add_method(
                        sel!(accessibilityFocusedUIElement),
                        focus as unsafe extern "C-unwind" fn(_, _) -> _,
                    );
                }
                builder.register()
            };
            unsafe {
                AnyObject::set_class(object, class);
            }
        }
        let page = Rc::new(Self {
            scaler: scaler.retain(),
            placement: Cell::new(None),
            shown: Cell::new(false),
            overlays: Default::default(),
        });
        PAGES.with_borrow_mut(|pages| {
            pages.retain(|p| p.strong_count() > 0);
            pages.push(Rc::downgrade(&page));
        });
        Ok(page)
    }
    pub fn place(&self, p: Placement) {
        self.placement.set(Some(p))
    }
    pub fn show(&self, shown: bool) {
        if self.shown.replace(shown) != shown
            && let Some(w) = self.scaler.window()
        {
            unsafe { NSAccessibilityPostNotification(&w, NSAccessibilityLayoutChangedNotification) }
        }
    }
    #[cfg(all(debug_assertions, feature = "check-app"))]
    pub(super) fn exposed(&self, x: f64, y: f64) -> bool {
        self.placement
            .get()
            .is_some_and(|p| p.contains(p.bounds.x + x, p.bounds.y + y, &self.overlays.borrow()))
    }
    pub fn overlays(&self, regions: &[Rect]) {
        let mut v = self.overlays.borrow_mut();
        v.clear();
        v.extend_from_slice(regions);
    }
}

fn document(root: &NSView, class: &AnyClass, depth: u8) -> Option<Retained<NSView>> {
    if depth == 0 || root.isHidden() {
        return None;
    }
    if root.isKindOfClass(class) {
        return Some(root.retain());
    }
    root.subviews()
        .to_vec()
        .into_iter()
        .rev()
        .find_map(|v| document(&v, class, depth - 1))
}

fn pages(frame: &NSView) -> Vec<(Rc<Page>, Retained<NSView>)> {
    let Some(class) = AnyClass::get(c"WKWebView") else {
        return vec![];
    };
    let pages = PAGES.with_borrow(|v| v.iter().filter_map(Weak::upgrade).collect::<Vec<_>>());
    let mut visible = pages
        .into_iter()
        .filter_map(|p| {
            if !p.shown.get()
                || !p.scaler.isDescendantOf(frame)
                || p.scaler.isHiddenOrHasHiddenAncestor()
            {
                return None;
            }
            let view = document(&p.scaler, class, 8)?;
            (!view.visibleRect().is_empty()).then_some((p, view))
        })
        .collect::<Vec<_>>();
    visible.sort_by_key(|(p, _)| p.placement.get().map(|g| g.order));
    visible
}

unsafe extern "C-unwind" fn children(frame: &NSView, _: Sel) -> *mut NSArray {
    let Some(base) = BASE.get() else {
        return std::ptr::null_mut();
    };
    let original: Option<Retained<NSArray>> =
        unsafe { msg_send![super(frame, *base), accessibilityChildren] };
    let mut nodes = original.map(|a| a.to_vec()).unwrap_or_default();
    for (_, view) in pages(frame) {
        nodes.extend(unsafe { NSAccessibilityUnignoredChildrenForOnlyChild(&view) }.to_vec());
    }
    Retained::autorelease_return(NSArray::from_retained_slice(&nodes))
}

unsafe extern "C-unwind" fn focus(frame: &NSView, _: Sel) -> *mut AnyObject {
    if let Some(responder) = frame.window().and_then(|w| w.firstResponder())
        && let Some(current) = responder.downcast_ref::<NSView>()
    {
        for (_, view) in pages(frame) {
            if current.isDescendantOf(&view) {
                return unsafe { msg_send![&*view, accessibilityFocusedUIElement] };
            }
        }
    }
    let Some(base) = BASE.get() else {
        return std::ptr::null_mut();
    };
    unsafe { msg_send![super(frame, *base), accessibilityFocusedUIElement] }
}

unsafe extern "C-unwind" fn hit(frame: &NSView, _: Sel, point: NSPoint) -> *mut AnyObject {
    if let Some(w) = frame.window() {
        let local = frame.convertPoint_fromView(w.convertPointFromScreen(point), None);
        let y = if frame.isFlipped() {
            local.y
        } else {
            frame.bounds().size.height - local.y
        };
        for (page, view) in pages(frame).into_iter().rev() {
            if page
                .placement
                .get()
                .is_some_and(|p| p.contains(local.x, y, &page.overlays.borrow()))
            {
                return unsafe { msg_send![&*view,accessibilityHitTest:point] };
            }
        }
    }
    let Some(base) = BASE.get() else {
        return std::ptr::null_mut();
    };
    unsafe { msg_send![super(frame,*base),accessibilityHitTest:point] }
}
