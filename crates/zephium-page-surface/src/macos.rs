#[path = "macos/accessibility.rs"]
mod accessibility;
#[path = "macos/catch.rs"]
mod catch;
#[path = "macos/hold.rs"]
mod hold;
#[path = "macos/pressed.rs"]
mod pressed;
#[cfg(all(debug_assertions, feature = "check-app"))]
#[path = "macos/pull.rs"]
mod pull;
#[path = "macos/veil.rs"]
mod veil;
use super::*;
use anyhow::Context;
pub use catch::{catch_drags, Catch};
use gpui::{rgb, Focusable, FutureExt as _, NativeView};
use objc2::{
    define_class, msg_send,
    rc::{Retained, Weak},
    runtime::AnyClass,
    DefinedClass as _, MainThreadMarker, MainThreadOnly,
};
use objc2_app_kit::{
    NSColor, NSEvent, NSEventMask, NSEventType, NSPasteboard, NSPasteboardNameDrag, NSResponder,
    NSView, NSWindow,
};
use objc2_foundation::{NSObjectProtocol as _, NSPoint, NSRect, NSSize};
use objc2_quartz_core::{CACornerMask, CALayer, CATransaction};
#[cfg(all(debug_assertions, feature = "check-app"))]
pub use pull::{pulled, Fingers, Hand, Pulled, Turned};
use raw_window_handle::{AppKitWindowHandle, RawWindowHandle};
use std::{
    cell::{Cell, RefCell},
    ptr::NonNull,
    rc::Rc,
    time::Duration,
};
use tokio::sync::oneshot;
pub use veil::{Hung, Piece, Veil};
use zephium_engine::Still;

/// The longest a page has to show its new layout before it is seen anyway.
const PRESENTS: Duration = Duration::from_millis(400);
/// From being told so until it is on the screen.
const FRAME: Duration = Duration::from_millis(16);
/// How long the page takes to turn sharp.
const SHARPENS: Duration = Duration::from_millis(90);
/// How long it takes to turn into its new layout.
const TURNS: Duration = Duration::from_millis(140);

/// A picture on its way.
pub(super) struct Rest {
    answer: Rc<Cell<Option<Option<Still>>>>,
    _wait: gpui::Task<()>,
}

impl Rest {
    /// The picture, or that there is none, once it is known.
    pub fn answer(&self) -> Option<Option<Still>> {
        self.answer.take()
    }
}

define_class!(
    /// The outer frame of a page. GPUI gives it the keyboard when the page has
    /// its focus, and it has no use for keys itself.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "ZephiumPageFrame"]
    #[ivars = Framed]
    struct Frame;

    impl Frame {
        #[cfg(all(debug_assertions, feature = "check-app"))]
        #[unsafe(method_id(hitTest:))]
        fn hit_test(&self, point: NSPoint) -> Option<Retained<NSView>> {
            // SAFETY: NSView's unmodified hit test, with its own coordinates.
            let hit: Option<Retained<NSView>> = unsafe { msg_send![super(self), hitTest: point] };
            if let Some(target) = PRESS_TARGET.get() {
                let matches = hit.as_ref().zip(page_in(self)).is_some_and(|(v, p)| v.isDescendantOf(&p));
                println!("SEEN press native frame={} hit={:?} page_in={matches}",
                    target == std::ptr::from_ref(self), hit.as_ref().map(|view| view.class().name()));
            }
            hit
        }

        /// A page that leaves a pinch be sends it here, and it is the
        /// window's: on the canvas it moves the canvas.
        #[unsafe(method(magnifyWithEvent:))]
        fn magnify(&self, event: &NSEvent) {
            if let Some(window) = self.ivars().window.load() {
                window.magnifyWithEvent(event);
            }
        }

        /// The keyboard waits here for a page that is not there yet. Refused
        /// once, it is never offered again.
        #[unsafe(method(acceptsFirstResponder))]
        fn accepts_first_responder(&self) -> bool {
            true
        }

        #[unsafe(method(becomeFirstResponder))]
        fn become_first_responder(&self) -> bool {
            self.hand_over();
            true
        }
    }
);

/// What a page's frame knows.
struct Framed {
    /// The view the window draws in.
    window: Weak<NSView>,
    /// As bytes, because a class can't hold a number this large.
    item: [u8; 16],
    /// The wheel is the page's without the window hearing of it.
    alone: Cell<bool>,
}

impl Frame {
    fn new(mtm: MainThreadMarker, window: Weak<NSView>, item: ItemId) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(Framed {
            window,
            item: item.bytes(),
            alone: Cell::new(true),
        });
        // SAFETY: NSView's own initializer, on the main thread.
        unsafe { msg_send![super(this), init] }
    }

    /// Gives the keyboard to the page inside, if there is one yet.
    fn hand_over(&self) {
        // Hidden with all it lies in it would refuse, and is never asked again.
        let page = page_in(self).filter(|page| !page.isHiddenOrHasHiddenAncestor());
        if let Some((window, page)) = self.window().zip(page) {
            window.makeFirstResponder(Some(&page));
        }
    }

    /// A page can arrive after the keyboard did.
    fn settle(&self) {
        if self.holder().is_some_and(|holder| same(&holder, self)) {
            self.hand_over();
        }
    }

    /// The keyboard is meant for this page. It lies with the window while the
    /// page cannot be seen.
    fn take(&self) {
        let nobody = self.holder().is_none_or(|holder| {
            let view = self.ivars().window.load();
            same(&holder, self)
                || self.window().is_some_and(|window| same(&holder, &window))
                || view.is_some_and(|view| same(&holder, &view))
        });
        if nobody {
            self.hand_over();
        }
    }

    fn holder(&self) -> Option<Retained<NSResponder>> {
        self.window()?.firstResponder()
    }
}

/// The frame `view` lies in, if it is one of a page or within one.
fn frame_of(view: &NSView) -> Option<Retained<Frame>> {
    let mut at: Option<Retained<NSView>> = Some(view.into());
    while let Some(view) = at {
        if let Some(frame) = view.downcast_ref::<Frame>() {
            return Some(frame.into());
        }
        // SAFETY: on the main thread, and the view is only read.
        at = unsafe { view.superview() };
    }
    None
}

/// The page that is shown in `view` or around it.
fn page_of(view: &NSView) -> Option<ItemId> {
    Some(u128::from_be_bytes(frame_of(view)?.ivars().item).into())
}

thread_local! {
    static HEARS: RefCell<Option<Retained<objc2::runtime::AnyObject>>> = const { RefCell::new(None) };
    /// The window has no use for the wheel that is on its way.
    static PASSES: Cell<bool> = const { Cell::new(false) };
}

/// The wheel that is on its way to the window is for the page under it.
pub fn pass_wheel() {
    PASSES.set(true);
}

/// AppKit gives the wheel to the page under the pointer, and the window never
/// hears of it. Over a page that has it not for itself the window hears of it
/// first, and the page gets what it has no use for.
fn hear_first() {
    HEARS.with_borrow_mut(|hears| {
        if hears.is_some() {
            return;
        }
        let hear = block2::RcBlock::new(|event: NonNull<NSEvent>| -> *mut NSEvent {
            // SAFETY: AppKit lends the event during the local callback.
            let heard = unsafe { event.as_ref() };
            let window = MainThreadMarker::new().and_then(|mtm| heard.window(mtm));
            let Some(window) = window else {
                return event.as_ptr();
            };
            if heard.r#type() != NSEventType::ScrollWheel {
                let frame = frame_under(&window, heard);
                let page = frame.as_ref().and_then(|frame| page_in(frame));
                // Out of a page that fills the window nothing is taken.
                if let (Some(frame), Some(page)) = (&frame, &page)
                    && !frame.ivars().alone.get()
                {
                    pressed::ask(page, heard);
                }
                forget_picture(page);
            } else if window_takes(&window, heard) {
                return std::ptr::null_mut();
            }
            event.as_ptr()
        });
        let mask = NSEventMask::ScrollWheel | NSEventMask::LeftMouseDown;
        // SAFETY: the block takes an event and gives back that or none.
        *hears = unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(mask, &hear) };
    });
}

/// The frame of the page under the pointer.
fn frame_under(window: &NSWindow, event: &NSEvent) -> Option<Retained<Frame>> {
    let content = window.contentView()?;
    // SAFETY: on the main thread, and the view is only read.
    let root = unsafe { content.superview() }.unwrap_or(content);
    let under = root.hitTest(event.locationInWindow())?;
    frame_of(&under)
}

/// WebKit keeps the last picture that was dragged out of a page, and hands it
/// over again with the link or the words that are dragged out of it next. What
/// it does where the drag is no longer its own lets go of it.
fn forget_picture(page: Option<Retained<NSView>>) {
    let forget = objc2::sel!(pasteboardChangedOwner:);
    if let Some(page) = page.filter(|page| page.respondsToSelector(forget)) {
        // SAFETY: AppKit's own notice to whoever wrote to a pasteboard. The
        // name is the system's.
        unsafe {
            let board = NSPasteboard::pasteboardWithName(NSPasteboardNameDrag);
            let _: () = msg_send![&page, pasteboardChangedOwner: &*board];
        }
    }
}

/// Gives the wheel to the view the window draws in, where a page under it has
/// it not for itself.
fn window_takes(window: &NSWindow, wheel: &NSEvent) -> bool {
    let first = frame_under(window, wheel).filter(|frame| !frame.ivars().alone.get());
    let Some(view) = first.and_then(|frame| frame.ivars().window.load()) else {
        return false;
    };
    PASSES.set(false);
    view.scrollWheel(wheel);
    !PASSES.replace(false)
}

fn same(a: &NSResponder, b: &NSResponder) -> bool {
    std::ptr::eq(a, b)
}

/// The page shown inside `view`.
fn page_in(view: &NSView) -> Option<Retained<NSView>> {
    let page = AnyClass::get(c"WKWebView")?;
    view.subviews().iter().find_map(|inner| {
        if inner.isHidden() {
            None
        } else if inner.isKindOfClass(page) {
            Some(inner)
        } else {
            page_in(&inner)
        }
    })
}

/// A layer put straight into another fades in and out unless told not to.
fn at_once(change: impl FnOnce()) {
    CATransaction::begin();
    CATransaction::setDisableActions(true);
    change();
    CATransaction::commit();
}

/// A layer over a page. It goes when this is dropped.
struct Over(Retained<CALayer>);

impl Drop for Over {
    fn drop(&mut self) {
        at_once(|| self.0.removeFromSuperlayer());
    }
}

/// Draws only the view the page lies in: the whole window takes a frame.
fn again(view: Option<gpui::EntityId>, cx: &mut gpui::AsyncWindowContext) {
    let _ = cx.update(|window, cx| match view {
        Some(view) => cx.notify(view),
        None => window.refresh(),
    });
}

/// Takes the picture over a page away again.
struct Lift {
    gone: Rc<Cell<bool>>,
    _task: gpui::Task<()>,
}

pub(super) struct Host {
    window: gpui::AsyncWindowContext,
    /// The view that places the page, drawn again when a picture came or went.
    drawn_by: Cell<Option<gpui::EntityId>>,
    over: RefCell<Option<Lift>>,
    /// The page is on its way with a side of the window.
    on_way: Rc<Cell<bool>>,
    native: NativeView,
    accessibility: std::rc::Rc<accessibility::Page>,
    scaler: Retained<NSView>,
    /// Draws what is in it at another size; see [`hold::hold`].
    shrink: Retained<NSView>,
    /// Cuts the page off.
    root: Retained<Frame>,
    ground: RefCell<Option<Over>>,
    previous: Cell<Option<Placement>>,
}

impl Host {
    pub fn new(
        engine: &WebviewEngine,
        stage: WindowId,
        item: ItemId,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Self> {
        let mtm = MainThreadMarker::new().context("off AppKit thread")?;
        let root = Frame::new(mtm, window_view(window), item);
        let shrink = hold::holder(mtm);
        let scaler = NSView::new(mtm);
        root.setWantsLayer(true);
        scaler.setWantsLayer(true);
        shrink.addSubview(&scaler);
        root.addSubview(&shrink);
        // GPUI owns the outer frame. The inner view clips in window points.
        let native = unsafe { NativeView::new(NonNull::from(&*root).cast(), window, cx)? };
        native.set_background(rgb(0xf4f5f8), cx);
        let accessibility = accessibility::Page::attach(&scaler, window)?;
        let handle = AppKitWindowHandle::new(NonNull::from(&*scaler).cast());
        ensure!(
            engine.attach_window(stage, RawWindowHandle::AppKit(handle)),
            "stage refused"
        );
        Ok(Self {
            previous: Cell::new(None),
            window: window.to_async(cx),
            drawn_by: Cell::new(None),
            over: RefCell::default(),
            on_way: Rc::default(),
            ground: RefCell::default(),
            native,
            scaler,
            shrink,
            root,
            accessibility,
        })
    }

    pub fn drawn_by(&self, view: gpui::EntityId) {
        self.drawn_by.set(Some(view));
    }

    pub fn place(&self, p: Placement, v: Rect, _: &mut Window) -> Result<()> {
        let previous = self.previous.get();
        if previous != Some(p) {
            self.accessibility.place(p);
        }
        // Both begin at the foot, the page hangs from its top.
        let (stretch, foot) = (p.stretch(), p.bounds.height - v.height * p.stretch());
        let along = p.bounds.x - p.frame().x;
        let seen = NSRect::new(
            NSPoint::new(along, if p.laid.is_some() { foot } else { 0. }),
            NSSize::new(v.width * stretch, v.height * stretch),
        );
        let laid = NSSize::new(v.width, v.height);
        hold::hold(&self.shrink, &self.scaler, seen, laid);
        let layer = self.root.layer().context("missing page layer")?;
        if previous.is_none() {
            layer.setMasksToBounds(true);
        }
        if previous.is_some_and(|old| old.room.is_some()) != p.room.is_some() {
            let ground = p.room.and_then(|_| self.own_ground());
            let ground = ground.map(|ground| ground.CGColor());
            at_once(|| layer.setBackgroundColor(ground.as_deref()));
        }
        if previous.is_none_or(|old| old.radius != p.radius) {
            layer.setCornerRadius(p.radius);
        }
        if previous.is_none_or(|old| old.round != p.round) {
            let foot = CACornerMask::LayerMinXMinYCorner | CACornerMask::LayerMaxXMinYCorner;
            let top = CACornerMask::LayerMinXMaxYCorner | CACornerMask::LayerMaxXMaxYCorner;
            layer.setMaskedCorners(match p.round {
                Round::All => foot | top,
                Round::Foot => foot,
            });
        }
        if previous.is_none_or(|old| {
            old.under != p.under
                || p.under.is_some()
                    && (old.bounds.width != p.bounds.width || old.bounds.height != p.bounds.height)
        }) {
            self.ground(&layer, p);
        }
        if previous.is_none_or(|old| old.cut() != p.cut()) {
            self.cut(p.cut());
        }
        self.previous.set(Some(p));
        self.root.settle();
        Ok(())
    }

    /// Gives the page the keyboard that is meant for it.
    pub fn take_keyboard(&self) {
        self.root.take();
    }

    /// Rounds what is seen of the page. The view around it ends where that
    /// does.
    fn cut(&self, [a, b, c, d]: [f64; 4]) {
        // SAFETY: on the main thread, and the view is only read.
        let around = unsafe { self.root.superview() };
        let Some(layer) = around.and_then(|around| around.layer()) else {
            return;
        };
        let corners = [
            (a, CACornerMask::LayerMinXMaxYCorner),
            (b, CACornerMask::LayerMaxXMaxYCorner),
            (c, CACornerMask::LayerMaxXMinYCorner),
            (d, CACornerMask::LayerMinXMinYCorner),
        ];
        let mut mask = CACornerMask::empty();
        for (_, corner) in corners.into_iter().filter(|(round, _)| *round > 0.) {
            mask |= corner;
        }
        at_once(|| {
            layer.setCornerRadius(a.max(b).max(c).max(d));
            layer.setMaskedCorners(mask);
        });
    }

    /// Covers the page from where another one begins to move over it.
    fn ground(&self, root: &CALayer, p: Placement) {
        let mut ground = self.ground.borrow_mut();
        let Some(under) = p.under else {
            ground.take();
            return;
        };
        let Over(layer) = ground.get_or_insert_with(|| {
            let layer = CALayer::new();
            at_once(|| {
                layer.setZPosition(1.);
                root.addSublayer(&layer);
            });
            Over(layer)
        });
        let gpui::Rgba { r, g, b, a } = under.ground;
        let [r, g, b, a] = [r, g, b, a].map(f64::from);
        let color = NSColor::colorWithSRGBRed_green_blue_alpha(r, g, b, a);
        at_once(|| {
            layer.setBackgroundColor(Some(&color.CGColor()));
            layer.setFrame(NSRect::new(
                NSPoint::new(under.from, 0.),
                NSSize::new((p.bounds.width - under.from).max(0.), p.bounds.height),
            ));
        });
    }

    /// Takes a picture of the page and asks for a frame once it is there.
    pub fn rest(&self, engine: &WebviewEngine, item: ItemId) -> Rest {
        let (tell, told) = oneshot::channel();
        engine.still(
            item,
            Box::new(move |still| {
                let _ = tell.send(still);
            }),
        );
        let answer = Rc::new(Cell::new(None));
        let slot = answer.clone();
        let view = self.drawn_by.get();
        let wait = self.window.spawn(async move |cx| {
            slot.set(Some(told.await.ok().flatten()));
            again(view, cx);
        });
        Rest {
            answer,
            _wait: wait,
        }
    }

    /// Whether the page has the pinch and the wheel for itself, or the canvas
    /// hears of them first.
    pub fn alone(&self, alone: bool) {
        self.root.ivars().alone.set(alone);
        if !alone {
            hear_first();
        }
        if let Some(page) = page_in(&self.scaler) {
            // SAFETY: page_in found a live WKWebView on the main thread.
            unsafe {
                let now: bool = msg_send![&*page, allowsMagnification];
                if now != alone {
                    let _: () = msg_send![&*page, setAllowsMagnification: alone];
                }
            }
        }
    }

    /// Whether a side of the window is moving over or beside the page.
    pub fn goes(&self, on_way: bool) {
        self.on_way.set(on_way);
    }

    /// Whether a picture lies over the page.
    pub fn covered(&self) -> bool {
        self.over
            .borrow()
            .as_ref()
            .is_some_and(|lift| !lift.gone.get())
    }

    /// What the page stands on.
    fn own_ground(&self) -> Option<Retained<NSColor>> {
        let page = page_in(&self.scaler)?;
        // SAFETY: page_in found a live WKWebView, and this only reads it.
        Some(unsafe { msg_send![&*page, underPageBackgroundColor] })
    }

    /// Lays a picture over the page, where and as wide as the page was drawn,
    /// until it shows what was asked of it.
    pub fn cover(
        &self,
        engine: &WebviewEngine,
        item: ItemId,
        still: &Still,
        (p, was): (Placement, Rect),
    ) {
        let Some(root) = self.root.layer() else {
            return;
        };
        let layer = CALayer::new();
        let (contents, size) = (still.contents(), still.size());
        let (wide, room) = (was.width, p.frame());
        let high = wide * size.1 / size.0.max(1.);
        // SAFETY: a picture is what a layer's contents may be.
        unsafe { layer.setContents(contents) };
        let along = p.room.map_or(0., |room| was.x - room.x);
        layer.setFrame(NSRect::new(
            NSPoint::new(along, p.bounds.height - high),
            NSSize::new(wide, high),
        ));
        // Beside the picture lies what the page stands on.
        let (layer, turns) = if p.room.is_some() {
            let around = CALayer::new();
            around.setFrame(NSRect::new(
                NSPoint::ZERO,
                NSSize::new(room.width, room.height),
            ));
            let ground = self.own_ground().map(|ground| ground.CGColor());
            around.setBackgroundColor(ground.as_deref());
            around.addSublayer(&layer);
            (around, TURNS)
        } else {
            (layer, SHARPENS)
        };
        at_once(|| {
            layer.setZPosition(1.);
            root.addSublayer(&layer);
        });
        let over = Over(layer);
        let (tell, told) = oneshot::channel();
        engine.after_presented(
            item,
            Box::new(move || {
                let _ = tell.send(());
            }),
        );
        let gone = Rc::new(Cell::new(false));
        let done = gone.clone();
        let on_way = self.on_way.clone();
        let view = self.drawn_by.get();
        let lift = self.window.spawn(async move |cx| {
            let clock = cx.background_executor().clone();
            let _ = told.with_timeout(PRESENTS, &clock).await;
            clock.timer(FRAME).await;
            // One thing after the other: the side comes to rest, then the
            // page turns over, and two pages side by side do it together.
            let until = clock.now() + PRESENTS;
            while on_way.get() && clock.now() < until {
                clock.timer(FRAME).await;
            }
            // Letters are set a little wider at a small size, so the sharp
            // ones come in softly.
            CATransaction::begin();
            CATransaction::setAnimationDuration(turns.as_secs_f64());
            over.0.setOpacity(0.);
            CATransaction::commit();
            clock.timer(turns).await;
            drop(over);
            done.set(true);
            again(view, cx);
        });
        self.over.replace(Some(Lift { gone, _task: lift }));
    }

    pub fn visible(&self, shown: bool) -> Result<()> {
        self.accessibility.show(shown);
        Ok(())
    }
    pub fn overlays(&self, regions: &[Rect]) {
        self.accessibility.overlays(regions)
    }
    pub fn region(&self, p: Placement) -> Result<Rect> {
        Ok(p.native_frame())
    }
    pub fn element(&self) -> NativeView {
        self.native.clone()
    }
    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        self.native.focus_handle(cx).focus(window, cx);
    }
    pub fn has_keyboard(&self, window: &Window, cx: &App) -> bool {
        self.native.focus_handle(cx).is_focused(window)
    }
    pub fn blur(&self, _: &mut Window) {}
    pub fn reserve<A: gpui::Action>(&self) {
        self.native.reserve_action::<A>();
    }
}

/// The view the window draws in, which takes what a page passes up.
fn window_view(window: &Window) -> Weak<NSView> {
    use raw_window_handle::HasWindowHandle;
    let view = match HasWindowHandle::window_handle(window).map(|handle| handle.as_raw()) {
        // SAFETY: the window's own view is alive while the window is.
        Ok(RawWindowHandle::AppKit(handle)) => {
            Some(unsafe { handle.ns_view.cast::<NSView>().as_ref() })
        }
        _ => None,
    };
    view.map_or_else(Weak::default, Weak::from)
}

pub fn configure_frame(window: &Window) -> Result<()> {
    use objc2_app_kit::{NSAppearance, NSAppearanceCustomization, NSAppearanceNameAqua};
    use raw_window_handle::HasWindowHandle;
    let RawWindowHandle::AppKit(handle) = HasWindowHandle::window_handle(window)?.as_raw() else {
        anyhow::bail!("AppKit window required")
    };
    // GPUI's content view is alive for the duration of this window update.
    let view = unsafe { handle.ns_view.cast::<NSView>().as_ref() };
    let frame = view.window().context("missing frame")?;
    let light = NSAppearance::appearanceNamed(unsafe { NSAppearanceNameAqua });
    frame.setAppearance(light.as_deref());
    Ok(())
}

#[cfg(all(debug_assertions, feature = "check-app"))]
thread_local! {
    static PRESS_TARGET: Cell<Option<*const Frame>> = const { Cell::new(None) };
}

/// Observe capture and the end of bubbling only for the check's synthetic press.
#[cfg(all(debug_assertions, feature = "check-app"))]
pub fn trace_press(window: &mut Window) {
    window.on_mouse_event::<gpui::MouseDownEvent>(|_, phase, window, _| {
        if PRESS_TARGET.get().is_some() {
            println!(
                "SEEN press GPUI {phase:?} captured={} prevented={}",
                window.captured_hitbox().is_some(),
                window.default_prevented()
            );
        }
    });
}

/// Events may draw the window at once, so send them outside any page borrow.
#[cfg(all(debug_assertions, feature = "check-app"))]
pub struct Sent {
    window: Retained<objc2_app_kit::NSWindow>,
    events: Vec<Retained<objc2_app_kit::NSEvent>>,
    frame: Retained<Frame>,
    /// The page itself gets them, too, where the window keeps them from it.
    page: Option<Retained<NSView>>,
}
#[cfg(all(debug_assertions, feature = "check-app"))]
impl Sent {
    pub fn send(self) {
        use objc2_app_kit::NSApplication;
        for event in self.events {
            let press = event.r#type() == NSEventType::LeftMouseDown;
            if press && let Some(content) = self.window.contentView() {
                // Same frame and window coordinates as native_view_under_press.
                // SAFETY: retain the live parent on the main thread.
                let root = unsafe { content.superview() }.unwrap_or(content);
                let hit = root.hitTest(event.locationInWindow());
                let page = page_in(&self.frame);
                let matches = hit
                    .as_ref()
                    .zip(page.as_ref())
                    .is_some_and(|(v, p)| v.isDescendantOf(p));
                println!(
                    "SEEN press window hit={:?} page_in={matches}",
                    hit.map(|v| v.class().name())
                );
                PRESS_TARGET.set(Some(Retained::as_ptr(&self.frame)));
            }
            if matches!(event.r#type(), NSEventType::KeyDown | NSEventType::KeyUp)
                && std::env::var("ZEPHIUM_CHECK_ONLY").as_deref() == Ok("documents")
            {
                if self.window.isKeyWindow() {
                    NSApplication::sharedApplication(self.window.mtm()).sendEvent(&event);
                }
                continue;
            }
            // The way the system sends a hand, past whoever hears first. In a
            // window behind others it would end before the page.
            let hand = matches!(
                event.r#type(),
                NSEventType::LeftMouseDown
                    | NSEventType::LeftMouseDragged
                    | NSEventType::LeftMouseUp
            );
            if self.page.is_some() || (hand && self.window.isKeyWindow()) {
                NSApplication::sharedApplication(self.window.mtm()).sendEvent(&event);
            } else {
                self.window.sendEvent(&event);
            }
            if let Some(page) = &self.page {
                match event.r#type() {
                    NSEventType::LeftMouseDown => page.mouseDown(&event),
                    NSEventType::LeftMouseDragged => page.mouseDragged(&event),
                    NSEventType::LeftMouseUp => page.mouseUp(&event),
                    _ => {}
                }
            }
            if press {
                PRESS_TARGET.set(None);
                let holder = self.window.firstResponder();
                let page = page_in(&self.frame);
                let focused = holder
                    .as_ref()
                    .and_then(|r| r.downcast_ref::<NSView>())
                    .zip(page.as_ref())
                    .is_some_and(|(v, p)| v.isDescendantOf(p));
                println!(
                    "SEEN press responder={:?} page_in={focused}",
                    holder.map(|r| r.class().name())
                );
            }
        }
    }
}

/// A press on a page and its release, ready to be sent.
pub struct Tap {
    hit: Retained<NSView>,
    events: [Retained<objc2_app_kit::NSEvent>; 2],
}

impl Tap {
    pub fn send(self) {
        let [down, up] = self.events;
        self.hit.mouseDown(&down);
        self.hit.mouseUp(&up);
    }
}

impl Host {
    /// `x` and `y` are from the top left of the page as it is drawn.
    pub(super) fn tap(&self, x: f64, y: f64, p: Placement) -> Option<Tap> {
        let stretch = p.stretch();
        let height = self.scaler.bounds().size.height;
        self.aim(NSPoint::new(x / stretch, height - y / stretch))
            .ok()
    }

    /// Nothing but the page takes it: while something of ours covers the page,
    /// there is no press to send.
    fn aim(&self, local: NSPoint) -> Result<Tap> {
        let hit = self
            .page_hit(local)
            .context("press did not hit the live page")?;
        Ok(Tap {
            hit,
            events: self.mouse(local)?,
        })
    }

    fn page_hit(&self, local: NSPoint) -> Option<Retained<NSView>> {
        let hit = self
            .scaler
            .hitTest(self.scaler.convertPoint_toView(local, Some(&self.shrink)))?;
        let page = page_in(&self.scaler)?;
        hit.isDescendantOf(&page).then_some(hit)
    }

    fn mouse(&self, local: NSPoint) -> Result<[Retained<objc2_app_kit::NSEvent>; 2]> {
        use objc2_app_kit::{NSEvent, NSEventType};
        use objc2_foundation::NSProcessInfo;
        let window = self.scaler.window().context("missing window")?;
        let point = self.scaler.convertPoint_toView(local, None);
        // Each press has its own number, as a mouse gives them.
        static PRESS: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(1);
        let press = PRESS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let event = |kind| {
            NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
                kind, point, objc2_app_kit::NSEventModifierFlags::empty(), NSProcessInfo::processInfo().systemUptime(),
                window.windowNumber(), None, press, 1, 1.,
            ).context("missing event")
        };
        Ok([
            event(NSEventType::LeftMouseDown)?,
            event(NSEventType::LeftMouseUp)?,
        ])
    }
}

#[cfg(any(feature = "measure", all(debug_assertions, feature = "check-app")))]
impl Host {
    #[cfg(feature = "measure")]
    pub(super) fn renderer(&self) -> Option<i32> {
        let page = page_in(&self.scaler)?;
        // SAFETY: page_in found a live WKWebView on the main thread.
        // Match the optional process query used by the engine's page probe.
        let supported: bool =
            unsafe { msg_send![&*page, respondsToSelector: objc2::sel!(_webProcessIdentifier)] };
        if !supported {
            return None;
        }
        // SAFETY: the selector above returns pid_t on macOS.
        let pid: i32 = unsafe { msg_send![&*page, _webProcessIdentifier] };
        (pid > 0).then_some(pid)
    }

    #[cfg(feature = "measure")]
    pub(super) fn measure_click(&self, x: f64, y: f64) -> Result<()> {
        self.send_click(x, y)
    }
}

#[cfg(all(debug_assertions, feature = "check-app"))]
impl Host {
    pub(super) fn click(&self, x: f64, y: f64) -> Result<()> {
        ensure!(self.scaler.window().is_some_and(|w| w.isKeyWindow()));
        self.send_click(x, y)
    }

    // A background check can inspect its own first responder without
    // activating the app. Sending a key still requires the key window.
    pub(super) fn native_keyboard(&self) -> bool {
        self.scaler
            .window()
            .and_then(|w| w.firstResponder())
            .as_ref()
            .and_then(|r| r.downcast_ref::<NSView>())
            .zip(page_in(&self.root))
            .is_some_and(|(v, page)| v.isDescendantOf(&page))
    }

    pub(super) fn ready_for_input(&self) -> bool {
        let size = self.scaler.bounds().size;
        self.page_hit(NSPoint::new(size.width / 2., size.height / 2.))
            .is_some()
    }
}
#[cfg(any(feature = "measure", all(debug_assertions, feature = "check-app")))]
impl Host {
    /// Straight to the page, even if another window is in front.
    fn send_click(&self, x: f64, y: f64) -> Result<()> {
        let local = NSPoint::new(x, self.scaler.bounds().size.height - y);
        self.aim(local)?.send();
        Ok(())
    }
}
#[cfg(all(debug_assertions, feature = "check-app"))]
impl Host {
    /// A point of the window, from its top left, as the page is laid out.
    pub(super) fn page_point(&self, x: f64, y: f64) -> Result<(f64, f64)> {
        let window = self.scaler.window().context("missing window")?;
        let content = window.contentView().context("missing content")?;
        let y = if content.isFlipped() {
            y
        } else {
            content.bounds().size.height - y
        };
        let at = content.convertPoint_toView(NSPoint::new(x, y), None);
        let at = self.scaler.convertPoint_fromView(at, None);
        Ok((at.x, self.scaler.bounds().size.height - at.y))
    }

    /// What the window is sent when a person presses there.
    pub(super) fn press(&self, x: f64, y: f64) -> Result<Option<Sent>> {
        let local = NSPoint::new(x, self.scaler.bounds().size.height - y);
        let window = self.scaler.window().context("missing window")?;
        let hit = self
            .scaler
            .hitTest(self.scaler.convertPoint_toView(local, Some(&self.shrink)));
        // A commit and even a scroll event can precede the first paint.
        // Never send a press through the stage's input-eating cover.
        if hit
            .as_ref()
            .is_some_and(|v| v.class().name() == c"ZephiumNavigationPaintCover")
        {
            return Ok(None);
        }
        if !window.isKeyWindow() {
            println!("SEEN press the window has lost the front, someone may be using the computer");
            anyhow::bail!("page window is not key");
        }
        println!(
            "SEEN press local hit={:?} exposed={} hidden={} ground={}",
            hit.map(|v| v.class().name()),
            self.accessibility.exposed(x, y),
            self.root.isHiddenOrHasHiddenAncestor(),
            self.ground.borrow().is_some()
        );
        Ok(Some(Sent {
            window,
            events: self.mouse(local)?.into(),
            frame: self.root.clone(),
            page: None,
        }))
    }

    pub(super) fn letter(&self, letter: char) -> Result<Sent> {
        use objc2_app_kit::{NSEvent, NSEventType};
        use objc2_foundation::{NSProcessInfo, NSString};
        let window = self.scaler.window().context("missing window")?;
        ensure!(window.isKeyWindow(), "page window is not key");
        // Escape is struck as from a keyboard, wherever that is just now.
        ensure!(
            letter == '\u{1b}' || self.native_keyboard(),
            "page does not have the keyboard"
        );
        // HIToolbox Events.h, kVK_ANSI_* for the fixture's keys.
        let code = match letter {
            'a' => 0x00,
            's' => 0x01,
            'b' => 0x0b,
            'r' => 0x0f,
            't' => 0x11,
            'o' => 0x1f,
            'p' => 0x23,
            '\u{1b}' => 0x35,
            _ => anyhow::bail!("unknown fixture key"),
        };
        let text = NSString::from_str(&letter.to_string());
        let event = |kind| {
            NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
                kind, NSPoint::new(0., 0.), objc2_app_kit::NSEventModifierFlags::empty(),
                NSProcessInfo::processInfo().systemUptime(), window.windowNumber(), None,
                &text, &text, false, code,
            )
            .context("missing event")
        };
        let events = vec![event(NSEventType::KeyDown)?, event(NSEventType::KeyUp)?];
        Ok(Sent {
            window,
            events,
            frame: self.root.clone(),
            page: None,
        })
    }
}

pub(super) struct PdfWatch {
    pub input: std::sync::Weak<zephium_engine::PdfInput>,
    monitor: Retained<objc2::runtime::AnyObject>,
}

impl Drop for PdfWatch {
    fn drop(&mut self) {
        // SAFETY: this is the token of our local monitor, removed exactly once.
        unsafe {
            NSEvent::removeMonitor(&self.monitor);
        }
    }
}

impl Host {
    pub fn watch_pdf(&self, input: std::sync::Weak<zephium_engine::PdfInput>) -> Option<PdfWatch> {
        use objc2_app_kit::{NSEventMask, NSEventModifierFlags as Flags};
        let root = Weak::from_retained(&self.root);
        let target = input.clone();
        let observe = block2::RcBlock::new(move |event: NonNull<NSEvent>| -> *mut NSEvent {
            // SAFETY: AppKit lends the event during the local callback.
            let key = unsafe { event.as_ref() };
            if let Some(view) = root.load()
                && let Some(window) = view.window().filter(|w| w.isKeyWindow())
                && let Some(responder) = window.firstResponder()
                && let Some(focus) = responder.downcast_ref::<NSView>()
                && focus.isDescendantOf(&view)
                && let Some(input) = target.upgrade()
            {
                let flags = key.modifierFlags();
                let command = flags.contains(Flags::Command);
                let text = if command {
                    key.charactersIgnoringModifiers()
                } else {
                    key.characters()
                };
                if !flags.contains(Flags::Control)
                    && text.is_some_and(|s| {
                        s.length() > 0 && document_edit(u32::from(s.characterAtIndex(0)), command)
                    })
                {
                    input.edit();
                }
            }
            event.as_ptr()
        });
        // SAFETY: main-thread local observation only. The block owns two weak references.
        let monitor = unsafe {
            NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::KeyDown, &observe)
        }?;
        Some(PdfWatch { input, monitor })
    }
}
