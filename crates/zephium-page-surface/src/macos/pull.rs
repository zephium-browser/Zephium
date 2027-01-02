//! A hand over a page, for the check: it presses, pulls something out and
//! turns the wheel, and the page gets what AppKit would send it. The page
//! begins a drag itself and fills its pasteboard. Only the drag of the system,
//! which would follow the real mouse, is left out.

use super::catch::{Catch, Info};
use super::{Host, Sent};
use anyhow::{Context, Result};
use gpui::{Pixels, Point};
use objc2::{
    define_class, ffi, msg_send,
    rc::Retained,
    runtime::{AnyObject, Bool, Imp, Sel},
    sel, DefinedClass as _, MainThreadMarker, MainThreadOnly,
};
use objc2_app_kit::{
    NSApplication, NSDragOperation, NSDraggingItem, NSEvent, NSEventModifierFlags, NSEventType,
    NSPasteboard, NSPasteboardNameDrag, NSScreen, NSView,
    NSWindowDidChangeOcclusionStateNotification, NSWindowOcclusionState,
};
use objc2_foundation::{
    NSArray, NSNotificationCenter, NSObject, NSPoint, NSProcessInfo, NSSize, NSString,
};
use std::{cell::RefCell, ffi::c_void};

/// What a page would have dragged.
pub struct Pulled {
    board: Retained<NSPasteboard>,
    source: Retained<NSView>,
}

thread_local! {
    static PULLED: RefCell<Option<Pulled>> = const { RefCell::new(None) };
}

extern "C-unwind" fn drags_picture(
    this: &NSView,
    _: Sel,
    _: &AnyObject,
    _: NSPoint,
    _: NSSize,
    _: *mut AnyObject,
    board: &NSPasteboard,
    _: *mut AnyObject,
    _: Bool,
) {
    PULLED.replace(Some(Pulled {
        board: board.into(),
        source: this.into(),
    }));
}

extern "C-unwind" fn drags_items(
    this: &NSView,
    _: Sel,
    items: &NSArray<NSDraggingItem>,
    _: *mut AnyObject,
    _: *mut AnyObject,
) -> *mut AnyObject {
    // SAFETY: a name of the system's own.
    let board = NSPasteboard::pasteboardWithName(unsafe { NSPasteboardNameDrag });
    for item in items {
        // SAFETY: an item answers with who writes it, and that one with the
        // kinds it writes.
        let (who, kinds): (Retained<NSObject>, Option<Retained<NSArray<NSString>>>) = unsafe {
            let who: Retained<NSObject> = msg_send![&item, item];
            let kinds = msg_send![&who, writableTypesForPasteboard: &*board];
            (who, kinds)
        };
        let kinds = kinds.iter().flat_map(|kinds| kinds.iter());
        let kinds: Vec<_> = kinds.map(|kind| kind.to_string()).collect();
        println!("SEEN pull begins with {:?}, {kinds:?}", who.class().name());
    }
    PULLED.replace(Some(Pulled {
        board,
        source: this.into(),
    }));
    std::ptr::null_mut()
}

extern "C-unwind" fn turns(this: &NSView, _: Sel, event: &NSEvent) {
    println!("SEEN page gets the wheel, phase {:?}", event.phase());
    let Some(above) = this.class().superclass() else {
        return;
    };
    // SAFETY: the same call, to the class this was put in front of.
    unsafe {
        let _: () = msg_send![super(this, above), scrollWheel: event];
    }
}

/// From here on `page` hands its drags over instead of beginning them.
pub(super) fn listen(page: &NSView) {
    static ONCE: std::sync::Once = std::sync::Once::new();
    PULLED.take();
    ONCE.call_once(|| {
        let class = std::ptr::from_ref(page.class()).cast_mut();
        // SAFETY: both replace a method of NSView with one that takes the same.
        unsafe {
            let picture: Imp = std::mem::transmute::<*const (), Imp>(drags_picture as *const ());
            ffi::class_addMethod(
                class,
                sel!(dragImage:at:offset:event:pasteboard:source:slideBack:),
                picture,
                c"v@:@{CGPoint=dd}{CGSize=dd}@@@B".as_ptr(),
            );
            let items: Imp = std::mem::transmute::<*const (), Imp>(drags_items as *const ());
            ffi::class_addMethod(
                class,
                sel!(beginDraggingSessionWithItems:event:source:),
                items,
                c"@@:@@@".as_ptr(),
            );
        }
    });
}

extern "C-unwind" fn is_front(_: &NSView, _: Sel) -> Bool {
    Bool::YES
}

extern "C-unwind" fn takes_first(_: &NSView, _: Sel, _: *mut AnyObject) -> Bool {
    Bool::YES
}

/// From here on the window of `view` says that it is the one they type in, and
/// a press in it reaches the page as it does there. It never gets a key for
/// that, and no other program loses one.
pub(super) fn feel_front(view: &NSView, page: &NSView) -> Result<()> {
    let window = view.window().context("missing window")?;
    let class = std::ptr::from_ref(window.class()).cast_mut();
    // SAFETY: it answers as NSWindow's own does.
    let added = unsafe {
        let says: Imp = std::mem::transmute::<*const (), Imp>(is_front as *const ());
        let page = std::ptr::from_ref(page.class()).cast_mut();
        let takes: Imp = std::mem::transmute::<*const (), Imp>(takes_first as *const ());
        ffi::class_addMethod(page, sel!(acceptsFirstMouse:), takes, c"B@:@".as_ptr());
        ffi::class_addMethod(class, sel!(isKeyWindow), says, c"B@:".as_ptr())
    };
    anyhow::ensure!(added.as_bool() || window.isKeyWindow(), "it stays behind");
    Ok(())
}

/// What was pulled since, if the page let something go.
pub fn pulled() -> Option<Pulled> {
    PULLED.take()
}

struct Held {
    board: Retained<NSPasteboard>,
    source: Retained<NSView>,
    at: NSPoint,
}

define_class!(
    /// Says of a drag what the system says of one.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ZephiumCheckDrag"]
    #[ivars = Held]
    struct Told;

    impl Told {
        #[unsafe(method_id(draggingPasteboard))]
        fn board(&self) -> Retained<NSPasteboard> {
            self.ivars().board.clone()
        }

        #[unsafe(method_id(draggingSource))]
        fn source(&self) -> Option<Retained<AnyObject>> {
            Some(self.ivars().source.clone().into_super().into_super().into_super())
        }

        #[unsafe(method(draggingLocation))]
        fn at(&self) -> NSPoint {
            self.ivars().at
        }

        #[unsafe(method(draggingSourceOperationMask))]
        fn allows(&self) -> NSDragOperation {
            NSDragOperation::Every
        }
    }
);

impl Pulled {
    /// How often its pasteboard was written anew, and the kinds it holds.
    pub fn kinds(&self) -> (isize, Vec<String>) {
        let kinds = self.board.types();
        let kinds = kinds.iter().flat_map(|kinds| kinds.iter());
        (
            self.board.changeCount(),
            kinds.map(|kind| kind.to_string()).collect(),
        )
    }

    /// Lets it go over the window, as the system would.
    pub fn let_go(self, catch: &Catch, at: Point<Pixels>) -> Result<bool> {
        let mtm = MainThreadMarker::new().context("off AppKit thread")?;
        let hand = Told::alloc(mtm).set_ivars(Held {
            board: self.board,
            source: self.source.clone(),
            at: catch.in_window(at),
        });
        // SAFETY: NSObject's own initializer, on the main thread.
        let hand: Retained<Told> = unsafe { msg_send![super(hand), init] };
        // SAFETY: it answers everything `Catch` asks a drag for.
        let info = unsafe { &*Retained::as_ptr(&hand).cast::<Info>() };
        let taken = catch.takes(info);
        let source = &self.source;
        // SAFETY: a page is told of the end of its own drag with these types.
        unsafe {
            if msg_send![&**source, respondsToSelector: sel!(draggingSession:endedAtPoint:operation:)]
            {
                let _: () = msg_send![&**source, draggingSession: std::ptr::null_mut::<AnyObject>(),
                    endedAtPoint: NSPoint::ZERO, operation: NSDragOperation::Copy];
            } else if msg_send![&**source, respondsToSelector: sel!(draggedImage:endedAt:operation:)]
            {
                let _: () = msg_send![&**source, draggedImage: std::ptr::null_mut::<AnyObject>(),
                    endedAt: NSPoint::ZERO, operation: NSDragOperation::Copy];
            }
        }
        Ok(taken)
    }
}

/// What a hand does with the button.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hand {
    Press,
    Move,
    Release,
}

/// The fingers on the pad: they begin, go on and leave.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fingers {
    Begin,
    Go(i32),
    Leave,
}

/// One event of the wheel, sent as the app gets it from the system.
pub struct Turned(Retained<NSEvent>);

impl Turned {
    pub fn send(self) {
        if let Some(mtm) = MainThreadMarker::new() {
            NSApplication::sharedApplication(mtm).sendEvent(&self.0);
        }
    }
}

#[repr(C)]
struct CGEvent {
    _own: [u8; 0],
}

// SAFETY: this is how CoreGraphics names its event.
unsafe impl objc2::RefEncode for CGEvent {
    const ENCODING_REF: objc2::Encoding =
        objc2::Encoding::Pointer(&objc2::Encoding::Struct("__CGEvent", &[]));
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGEventCreateScrollWheelEvent2(
        source: *const c_void,
        units: u32,
        wheels: u32,
        down: i32,
        along: i32,
        third: i32,
    ) -> *mut CGEvent;
    fn CGEventSetLocation(event: *mut CGEvent, at: NSPoint);
    fn CGEventSetTimestamp(event: *mut CGEvent, nanoseconds: u64);
    fn CGEventSetWindowLocation(event: *mut CGEvent, at: NSPoint);
    fn CGEventSetIntegerValueField(event: *mut CGEvent, field: u32, value: i64);
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(what: *const c_void);
}

impl Host {
    /// A point of the window, given from its top left, as its events have it.
    fn window_point(&self, at: Point<Pixels>) -> Result<NSPoint> {
        let window = self.scaler.window().context("missing window")?;
        let content = window.contentView().context("missing content")?;
        let (x, y) = (f32::from(at.x).into(), f64::from(f32::from(at.y)));
        let y = match content.isFlipped() {
            true => y,
            false => content.bounds().size.height - y,
        };
        Ok(content.convertPoint_toView(NSPoint::new(x, y), None))
    }

    /// WebKit lets a page rest whose window is out of sight, and the one of
    /// the check always is.
    pub(crate) fn awake(&self) -> Result<()> {
        let window = self.scaler.window().context("missing window")?;
        let page = super::page_in(&self.root).context("missing page")?;
        let seen = window.occlusionState();
        println!(
            "SEEN page awake, window seen={} key={}",
            seen.contains(NSWindowOcclusionState::Visible),
            window.isKeyWindow()
        );
        // SAFETY: WebKit's own switch for this takes a BOOL, and the notice is
        // the one it looks again for.
        unsafe {
            if msg_send![&page, respondsToSelector: sel!(_setWindowOcclusionDetectionEnabled:)] {
                let _: () = msg_send![&page, _setWindowOcclusionDetectionEnabled: false];
            }
            let turns: Imp = std::mem::transmute::<*const (), Imp>(turns as *const ());
            let class = std::ptr::from_ref(page.class()).cast_mut();
            ffi::class_addMethod(class, sel!(scrollWheel:), turns, c"v@:@".as_ptr());
            NSNotificationCenter::defaultCenter().postNotificationName_object(
                NSWindowDidChangeOcclusionStateNotification,
                Some(&window),
            );
        }
        Ok(())
    }

    pub(crate) fn feel_front(&self) -> Result<()> {
        let page = super::page_in(&self.root).context("missing page")?;
        feel_front(&self.root, &page)
    }

    pub(crate) fn hand(&self, hand: Hand, at: Point<Pixels>) -> Result<Sent> {
        let window = self.scaler.window().context("missing window")?;
        let page = super::page_in(&self.root).context("missing page")?;
        if hand == Hand::Press {
            listen(&page);
        }
        let (kind, held) = match hand {
            Hand::Press => (NSEventType::LeftMouseDown, 1.),
            Hand::Move => (NSEventType::LeftMouseDragged, 1.),
            Hand::Release => (NSEventType::LeftMouseUp, 0.),
        };
        let event = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
            kind, self.window_point(at)?, NSEventModifierFlags::empty(),
            NSProcessInfo::processInfo().systemUptime(), window.windowNumber(), None, 0, 1, held,
        );
        Ok(Sent {
            events: vec![event.context("missing event")?],
            frame: self.root.clone(),
            // AppKit keeps a press from a page while the window is not the
            // one they type in, and this one never is.
            page: (!window.isKeyWindow()).then_some(page),
            window,
        })
    }

    pub(crate) fn wheel(&self, fingers: Fingers, at: Point<Pixels>) -> Result<Turned> {
        let mtm = MainThreadMarker::new().context("off AppKit thread")?;
        let window = self.scaler.window().context("missing window")?;
        let within = self.window_point(at)?;
        let screen = window.convertPointToScreen(within);
        let within = NSPoint::new(within.x, window.frame().size.height - within.y);
        // CoreGraphics counts from the top of the first screen.
        let first = NSScreen::screens(mtm).firstObject().context("no screen")?;
        let screen = NSPoint::new(screen.x, first.frame().size.height - screen.y);
        let (phase, by) = match fingers {
            Fingers::Begin => (1, 0),
            Fingers::Go(by) => (2, by),
            Fingers::Leave => (4, 0),
        };
        // CGEventTypes.h: kCGScrollWheelEventIsContinuous, its ScrollPhase, and
        // the number of the window that AppKit finds by.
        let fields = [(88, 1), (99, phase), (51, window.windowNumber() as i64)];
        // SAFETY: the event is made here, never posted, and released once.
        let event = unsafe {
            let made = CGEventCreateScrollWheelEvent2(std::ptr::null(), 0, 1, by, 0, 0);
            anyhow::ensure!(!made.is_null(), "no event of the wheel");
            CGEventSetLocation(made, screen);
            let now = NSProcessInfo::processInfo().systemUptime();
            CGEventSetTimestamp(made, (now * 1e9) as u64);
            CGEventSetWindowLocation(made, within);
            for (field, value) in fields {
                CGEventSetIntegerValueField(made, field, value);
            }
            let event: Option<Retained<NSEvent>> =
                msg_send![objc2::class!(NSEvent), eventWithCGEvent: made];
            CFRelease(made.cast());
            event.context("no event of the wheel")?
        };
        if fingers == Fingers::Begin {
            println!(
                "SEEN wheel window={} at={:?} wanted={:?}",
                event.window(mtm).is_some(),
                event.locationInWindow(),
                self.window_point(at)?
            );
        }
        Ok(Turned(event))
    }
}
