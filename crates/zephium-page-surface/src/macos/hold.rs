//! Where a page's holder lies, and at what size what is in it is drawn.
use objc2::{rc::Retained, MainThreadMarker, MainThreadOnly as _};
use objc2_app_kit::NSView;
use objc2_foundation::{NSPoint, NSRect, NSSize};

/// The view a page is held in. Its size says how large the page looks, never
/// how large it is.
pub(super) fn holder(mtm: MainThreadMarker) -> Retained<NSView> {
    let holder = NSView::initWithFrame(NSView::alloc(mtm), NSRect::ZERO);
    holder.setWantsLayer(true);
    holder.setAutoresizesSubviews(false);
    holder
}

/// Lays `page` out at `laid` and draws it over `seen`. The holder's bounds are
/// the one and its frame the other, so that AppKit turns the pointer back the
/// way the drawing was turned. A layer's transform turns the drawing only.
pub(super) fn hold(holder: &NSView, page: &NSView, seen: NSRect, laid: NSSize) {
    if holder.frame() != seen {
        holder.setFrame(seen);
    }
    // A new frame carries the old ratio into the bounds, so they follow it.
    if holder.bounds().size != laid {
        holder.setBoundsSize(laid);
    }
    let at = NSRect::new(NSPoint::ZERO, laid);
    if page.frame() != at {
        page.setFrame(at);
    }
}
