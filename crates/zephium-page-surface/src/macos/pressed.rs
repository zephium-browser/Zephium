//! What a press in a page was on, which only the page can tell. A drag that
//! begins there may carry a picture along that nobody took hold of.

use block2::RcBlock;
use objc2::{
    msg_send,
    rc::{Retained, Weak},
    runtime::{AnyClass, AnyObject},
};
use objc2_app_kit::{NSEvent, NSView};
use objc2_foundation::{NSNumber, NSString};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

/// Goes through what a page keeps to itself, as the press does.
const ASKS: &str = "((x, y) => {
    const seen = visualViewport;
    x = x * seen.width + seen.offsetLeft;
    y = y * seen.height + seen.offsetTop;
    let on = document.elementFromPoint(x, y);
    for (let within; (within = on?.shadowRoot?.elementFromPoint(x, y)) && within !== on;) on = within;
    if (!on || /^i?frame$/i.test(on.localName)) return null;
    return Number(!!on.closest('img, picture, svg, canvas, video, input[type=image]'));
})";

struct Press {
    page: Weak<NSView>,
    /// Nothing until the page has answered, or where it can't tell.
    picture: Rc<Cell<Option<bool>>>,
}

thread_local! {
    static LAST: RefCell<Option<Press>> = const { RefCell::new(None) };
}

/// Asks at the press already, so that it is known before anything is let go.
pub(super) fn ask(page: &Retained<NSView>, press: &NSEvent) {
    let size = page.bounds().size;
    let at = page.convertPoint_fromView(press.locationInWindow(), None);
    let picture = Rc::new(Cell::new(None));
    LAST.set(Some(Press {
        page: Weak::from_retained(page),
        picture: picture.clone(),
    }));
    let Some(world) = AnyClass::get(c"WKContentWorld") else {
        return;
    };
    if size.width < 1. || size.height < 1. {
        return;
    }
    let (x, y) = (at.x / size.width, at.y / size.height);
    let script = NSString::from_str(&format!("{ASKS}({x}, {y})"));
    let answers = RcBlock::new(move |answer: *mut AnyObject, _: *mut AnyObject| {
        // SAFETY: WebKit lends the answer, or none, during the callback.
        let answer = unsafe { answer.as_ref() };
        let answer = answer.and_then(|answer| answer.downcast_ref::<NSNumber>());
        picture.set(answer.map(|answer| answer.as_bool()));
    });
    // SAFETY: on the main thread, and with the types WebKit declares. The
    // page's own scripts are in another world and can't change the answer.
    unsafe {
        let world: Retained<AnyObject> = msg_send![world, defaultClientWorld];
        let _: () = msg_send![
            &**page,
            evaluateJavaScript: &*script,
            inFrame: std::ptr::null::<AnyObject>(),
            inContentWorld: &*world,
            completionHandler: &*answers,
        ];
    }
}

/// Whether the drag that came out of `source` was begun on a picture.
pub(super) fn on_picture(source: &NSView) -> Option<bool> {
    LAST.with_borrow(|last| {
        let last = last.as_ref()?;
        let page = last.page.load()?;
        let same = source.isDescendantOf(&page) || page.isDescendantOf(source);
        last.picture.get().filter(|_| same)
    })
}
