//! Takes what is dragged out of a page and let go over the canvas.

use crate::dragged::{
    choose, Carried, Drag, Dragged, Listener, MAX_HTML, MAX_PICTURE, MAX_TEXT, MAX_URL,
};
use anyhow::{Context, Result};
use gpui::{point, px, App, Pixels, Point, Window};
use objc2::{
    define_class, msg_send,
    rc::Retained,
    runtime::{Bool, ProtocolObject},
    sel, DefinedClass as _, MainThreadMarker, MainThreadOnly,
};
use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSBitmapImageFileType, NSBitmapImageRep, NSDragOperation,
    NSDraggingInfo, NSPasteboard, NSView, NSWindow, NSWindowOrderingMode,
};
use objc2_foundation::{
    NSArray, NSData, NSDictionary, NSObjectProtocol as _, NSPoint, NSRect, NSString,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{cell::Cell, rc::Rc};
use zephium_core::geometry::Rect;

pub(super) type Info = ProtocolObject<dyn NSDraggingInfo>;

/// The kinds a picture comes as, the smallest first.
const PICTURES: [&str; 4] = [
    "public.png",
    "public.jpeg",
    "com.compuserve.gif",
    "org.webmproject.webp",
];
/// As the system itself draws it. Nobody else keeps one like that.
const DRAWN: &str = "public.tiff";
const MAX_SIDE: isize = 8192;
const URL: &str = "public.url";
const HTML: &str = "public.html";
const TEXT: &str = "public.utf8-plain-text";

struct Ivars {
    listener: Rc<Listener>,
    /// The drag now over it is one of files, which are the window's.
    files: Cell<bool>,
    over: Cell<bool>,
}

define_class!(
    /// Lies behind the pages and behind what GPUI draws, and draws nothing.
    /// AppKit gives a drag to the frontmost view at its point that asked for
    /// such a thing, so a page keeps what is dragged over it and this has the
    /// rest. It never has the pointer or the keyboard.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "ZephiumDragCatch"]
    #[ivars = Ivars]
    struct View;

    impl View {
        #[unsafe(method_id(hitTest:))]
        fn hit_test(&self, _: NSPoint) -> Option<Retained<NSView>> {
            None
        }

        /// GPUI counts from the upper left.
        #[unsafe(method(isFlipped))]
        fn flipped(&self) -> bool {
            true
        }

        #[unsafe(method(draggingEntered:))]
        fn entered(&self, info: &Info) -> NSDragOperation {
            let files = carries_files(&info.draggingPasteboard());
            self.ivars().files.set(files);
            if !files {
                return self.over(info);
            }
            let window = self.takes_files();
            // SAFETY: GPUI's window declares this with these types.
            window.map_or(NSDragOperation::None, |window| unsafe {
                msg_send![&*window, draggingEntered: info]
            })
        }

        #[unsafe(method(draggingUpdated:))]
        fn updated(&self, info: &Info) -> NSDragOperation {
            if !self.ivars().files.get() {
                return self.over(info);
            }
            let window = self.takes_files();
            // SAFETY: GPUI's window declares this with these types.
            window.map_or(NSDragOperation::None, |window| unsafe {
                msg_send![&*window, draggingUpdated: info]
            })
        }

        #[unsafe(method(draggingExited:))]
        fn exited(&self, info: Option<&Info>) {
            if !self.ivars().files.replace(false) {
                self.left();
            } else if let Some(window) = self.takes_files() {
                // SAFETY: GPUI's window declares this with these types.
                let _: () = unsafe { msg_send![&*window, draggingExited: info] };
            }
        }

        #[unsafe(method(draggingEnded:))]
        fn ended(&self, _: &Info) {
            self.left();
        }

        #[unsafe(method(prepareForDragOperation:))]
        fn prepare(&self, _: &Info) -> bool {
            true
        }

        #[unsafe(method(performDragOperation:))]
        fn perform(&self, info: &Info) -> bool {
            if !self.ivars().files.get() {
                self.dropped(info)
            } else {
                self.takes_files().is_some_and(|window| {
                    // SAFETY: GPUI's window declares this with these types.
                    let taken: Bool = unsafe { msg_send![&*window, performDragOperation: info] };
                    taken.as_bool()
                })
            }
        }

        #[unsafe(method(concludeDragOperation:))]
        fn conclude(&self, info: Option<&Info>) {
            if self.ivars().files.replace(false)
                && let Some(window) = self.takes_files()
                && window.respondsToSelector(sel!(concludeDragOperation:))
            {
                // SAFETY: GPUI's window declares this with these types.
                let _: () = unsafe { msg_send![&*window, concludeDragOperation: info] };
            }
        }
    }
);

impl View {
    fn takes_files(&self) -> Option<Retained<NSWindow>> {
        self.window()
            .filter(|window| window.respondsToSelector(sel!(draggingEntered:)))
    }

    fn at(&self, info: &Info) -> Point<Pixels> {
        let at = self.convertPoint_fromView(info.draggingLocation(), None);
        point(px(at.x as f32), px(at.y as f32))
    }

    fn over(&self, info: &Info) -> NSDragOperation {
        // Never a move, which would take the words out of where they are.
        let allowed = info.draggingSourceOperationMask();
        let operation = [
            NSDragOperation::Copy,
            NSDragOperation::Link,
            NSDragOperation::Generic,
        ]
        .into_iter()
        .find(|operation| allowed.contains(*operation));
        let at = self.at(info);
        let listener = &self.ivars().listener;
        match operation.filter(|_| listener.takes(at)) {
            Some(operation) => {
                self.ivars().over.set(true);
                listener.tell(Drag::Over(at));
                operation
            }
            None => {
                self.left();
                NSDragOperation::None
            }
        }
    }

    fn dropped(&self, info: &Info) -> bool {
        let at = self.at(info);
        let listener = &self.ivars().listener;
        let source = info.draggingSource();
        let source = source.as_ref().and_then(|s| s.downcast_ref::<NSView>());
        let what = listener
            .takes(at)
            .then(|| Carried {
                on_picture: source.and_then(super::pressed::on_picture),
                ..carried(&info.draggingPasteboard())
            })
            .and_then(choose);
        let Some(what) = what else {
            self.left();
            return false;
        };
        self.ivars().over.set(false);
        let from = source.and_then(super::page_of);
        listener.tell(Drag::Dropped(Dragged { what, from, at }));
        true
    }

    fn left(&self) {
        if self.ivars().over.replace(false) {
            self.ivars().listener.tell(Drag::Left);
        }
    }
}

/// A file's name comes along as text, so files reach this view too.
fn carries_files(board: &NSPasteboard) -> bool {
    let names = board.propertyListForType(&NSString::from_str("NSFilenamesPboardType"));
    names
        .and_then(|names| names.downcast::<NSArray>().ok())
        .is_some_and(|names| names.count() > 0)
        || board
            .stringForType(&NSString::from_str("public.file-url"))
            .is_some()
}

/// What the system draws, as the picture everybody can read.
fn as_png(data: &NSData) -> Option<Vec<u8>> {
    let drawn = NSBitmapImageRep::imageRepWithData(data)?;
    let (wide, high) = (drawn.pixelsWide(), drawn.pixelsHigh());
    if !(1..=MAX_SIDE).contains(&wide) || !(1..=MAX_SIDE).contains(&high) {
        return None;
    }
    // SAFETY: no property is given, so none has a value of a wrong type.
    let png = unsafe {
        drawn.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new())
    }?;
    (png.length() <= MAX_PICTURE).then(|| png.to_vec())
}

/// Reads the drag's own pasteboard, and never the clipboard.
fn carried(board: &NSPasteboard) -> Carried {
    let string = |kind: &str, limit: usize| {
        let string = board.stringForType(&NSString::from_str(kind))?;
        // Its length in UTF-16 is never more than its length in bytes.
        (string.length() <= limit)
            .then(|| string.to_string())
            .filter(|string| string.len() <= limit)
    };
    let mut pictured = false;
    let mut bytes = PICTURES.iter().find_map(|kind| {
        let data = board.dataForType(&NSString::from_str(kind))?;
        pictured = true;
        (data.length() <= MAX_PICTURE).then(|| data.to_vec())
    });
    let drawn = board.dataForType(&NSString::from_str(DRAWN));
    if let (None, Some(data)) = (&bytes, drawn) {
        pictured = true;
        bytes = (data.length() <= MAX_PICTURE)
            .then(|| as_png(&data))
            .flatten();
    }
    Carried {
        url: string(URL, MAX_URL),
        title: string("public.url-name", MAX_URL),
        text: string(TEXT, MAX_TEXT),
        html: string(HTML, MAX_HTML),
        bytes,
        pictured,
        on_picture: None,
    }
}

/// Takes the drags over one window until it is dropped.
pub struct Catch(Retained<View>);

impl Catch {
    /// Where in the window a drop is taken, from its top left. All of it until
    /// this is called. A live page keeps what is dragged over it either way.
    pub fn canvas(&self, rects: &[Rect]) {
        self.0.ivars().listener.set_canvas(rects);
    }
}

#[cfg(all(debug_assertions, feature = "check-app"))]
impl Catch {
    pub(super) fn takes(&self, info: &Info) -> bool {
        self.0.over(info) != NSDragOperation::None && self.0.dropped(info)
    }

    pub(super) fn in_window(&self, at: Point<Pixels>) -> NSPoint {
        let at = NSPoint::new(f32::from(at.x).into(), f32::from(at.y).into());
        self.0.convertPoint_toView(at, None)
    }
}

impl Drop for Catch {
    fn drop(&mut self) {
        self.0.removeFromSuperview();
    }
}

/// Tells `on` about links, pictures and text dragged over the window. Files
/// stay GPUI's.
pub fn catch_drags(
    window: &mut Window,
    cx: &mut App,
    on: impl FnMut(Drag, &mut Window, &mut App) + 'static,
) -> Result<Catch> {
    let mtm = MainThreadMarker::new().context("off AppKit thread")?;
    let RawWindowHandle::AppKit(handle) = HasWindowHandle::window_handle(window)?.as_raw() else {
        anyhow::bail!("AppKit window required")
    };
    // SAFETY: the window's own view is alive while the window is.
    let drawn = unsafe { handle.ns_view.cast::<NSView>().as_ref() };
    // SAFETY: on the main thread, and the view is only added to.
    let content = unsafe { drawn.superview() }.context("missing content view")?;
    let view = View::alloc(mtm).set_ivars(Ivars {
        listener: Listener::new(window, cx, on),
        files: Cell::new(false),
        over: Cell::new(false),
    });
    let frame: NSRect = content.bounds();
    // SAFETY: NSView's designated initializer, on the main thread.
    let view: Retained<View> = unsafe { msg_send![super(view), initWithFrame: frame] };
    view.setAutoresizingMask(
        NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable,
    );
    let kinds: Vec<Retained<NSString>> = [URL, HTML, TEXT, "public.image"]
        .iter()
        .chain(&PICTURES)
        .chain(&[DRAWN])
        .map(|kind| NSString::from_str(kind))
        .collect();
    view.registerForDraggedTypes(&NSArray::from_retained_slice(&kinds));
    content.addSubview_positioned_relativeTo(&view, NSWindowOrderingMode::Below, None);
    Ok(Catch(view))
}
