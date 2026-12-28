//! The launcher's window. It is made when the key is pressed and gone when
//! the person is done, so a launcher nobody looks at draws nothing and holds
//! no drawing memory. What it knows of the computer outlives it.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui::{
    point, px, size, AnyWindowHandle, App, AppContext as _, AsyncApp, Bounds, DisplayId, Pixels,
    Subscription, WeakEntity, Window, WindowBounds, WindowKind, WindowOptions,
};
use gpui_component::Root;
use zephium_system::Front;
use zephium_ui::tokens::{motion, size as sizes, ActiveLook as _};

use super::{Around, Asked, Computer, Launcher};
use crate::material::Material;

/// Between two steps on the way to another height.
const FRAME: std::time::Duration = std::time::Duration::from_millis(8);
/// How far down the free part of the screen it begins.
const DOWN: f32 = 0.2;

/// The one launcher of the program.
#[derive(Clone)]
pub struct Panel(Rc<State>);

struct State {
    around: Rc<dyn Around>,
    computer: Rc<Computer>,
    shown: RefCell<Option<Shown>>,
    /// How high it was when it opened the last time, before anything was
    /// typed. It mostly is the same again.
    high: Cell<Option<Pixels>>,
    /// A run nobody should notice: it takes no keyboard and can't be seen.
    unseen: bool,
}

struct Shown {
    window: Option<AnyWindowHandle>,
    launcher: WeakEntity<Launcher>,
    front: Front,
    material: Option<Material>,
    /// Its way to another height.
    grows: Option<gpui::Task<()>>,
    _subs: Vec<Subscription>,
}

impl Panel {
    pub fn new(around: Rc<dyn Around>, computer: Computer) -> Self {
        Self::with(around, computer, false)
    }

    /// For measuring a real window while somebody works on this computer.
    #[cfg(feature = "measure")]
    pub fn unseen(around: Rc<dyn Around>, computer: Computer) -> Self {
        Self::with(around, computer, true)
    }

    /// Puts any window on screen like that.
    #[cfg(feature = "measure")]
    pub fn lay_unseen(window: AnyWindowHandle, cx: &mut AsyncApp) {
        let laid = window.update(cx, |_, window, _| {
            float(window, true);
            Laid::of(window)
        });
        if let Ok(laid) = laid {
            laid.show(true, cx);
        }
    }

    fn with(around: Rc<dyn Around>, computer: Computer, unseen: bool) -> Self {
        Self(Rc::new(State {
            around,
            computer: Rc::new(computer),
            shown: RefCell::new(None),
            high: Cell::new(None),
            unseen,
        }))
    }

    /// Reads what the computer has, so the first time is like every other.
    pub fn ready(&self, cx: &mut App) {
        #[cfg(windows)]
        if self.0.computer.apps.borrow().is_some() || self.0.computer.reading.borrow().is_some() {
            // An early opening already started (or finished) the first read.
            return;
        }
        self.0.computer.read_again(cx).detach();
    }

    pub fn is_open(&self) -> bool {
        self.0.shown.borrow().is_some()
    }

    fn private_clipboard(&self, open: bool, cx: &App) {
        if self.0.around.private()
            && let Some(clips) = crate::clips::Clips::of(cx)
        {
            clips.private_panel(open, cx);
        }
    }

    /// The key brings it, and the same key sends it away.
    pub fn toggle(&self, cx: &mut App) {
        if self.0.shown.borrow().is_some() {
            self.close(true, cx);
        } else {
            self.open(false, cx);
        }
    }

    /// The same with what was copied. From something else it only turns to it.
    pub fn toggle_copied(&self, cx: &mut App) {
        let shown = self.0.shown.borrow();
        let there = shown.as_ref().map(|s| (s.launcher.clone(), s.window));
        drop(shown);
        let Some((launcher, window)) = there else {
            return self.open(true, cx);
        };
        let turned = window.and_then(|window| {
            let turned = window.update(cx, |_, window, cx| {
                launcher
                    .update(cx, |launcher, cx| launcher.turn_to_copied(window, cx))
                    .ok()
            });
            turned.ok().flatten()
        });
        if turned != Some(true) {
            self.close(true, cx);
        }
    }

    /// The person's things were read again.
    pub fn news(&self, cx: &mut App) {
        let shown = self.0.shown.borrow();
        let launcher = shown.as_ref().map(|s| s.launcher.clone());
        drop(shown);
        if let Some(launcher) = launcher {
            let _ = launcher.update(cx, |launcher, cx| launcher.news(cx));
        }
    }

    /// The names of what is found, for a run that tries it out.
    #[cfg(feature = "measure")]
    pub fn rows(&self, cx: &App) -> Vec<String> {
        let shown = self.0.shown.borrow();
        let launcher = shown.as_ref().and_then(|s| s.launcher.upgrade());
        launcher.map_or_else(Vec::new, |launcher| {
            use super::commands;
            use zephium_find::What;
            let launcher = launcher.read(cx);
            let named = |row: &zephium_find::Found| match &row.what {
                What::Command(id) | What::Turn(id, _) => {
                    let stands = commands::stand(id, &launcher.here);
                    format!("{} {stands:?}", row.name)
                }
                _ => row.name.clone(),
            };
            launcher.rows.iter().map(named).collect()
        })
    }

    /// The window, while there is one.
    pub fn window(&self) -> Option<AnyWindowHandle> {
        self.0.shown.borrow().as_ref()?.window
    }

    fn open(&self, copied: bool, cx: &mut App) {
        self.private_clipboard(true, cx);
        let front = Front::now();
        let screen = front.screen().map(DisplayId::new);
        let this = self.clone();
        let mut options = options(screen, self.0.high.get(), cx);
        if self.0.unseen {
            // It is never the active one, and has to be as quick as if it were.
            options.inactive_frame_interval = None;
        }
        let opening = cx.open_window(options, move |window, cx| {
            let state = &this.0;
            let material = Material::install(window);
            if let Some(material) = &material {
                material.appearance(cx.look().is_dark());
            }
            float(window, state.unseen);
            let launcher = cx.new(|cx| {
                let mut launcher =
                    Launcher::new(state.around.clone(), state.computer.clone(), window, cx);
                launcher.come(window, cx);
                if copied {
                    launcher.turn_to_copied(window, cx);
                }
                launcher
            });
            let asked = this.clone();
            let done = cx.subscribe(
                &launcher,
                move |_, asked_for: &Asked, cx| match *asked_for {
                    Asked::Back => asked.close(true, cx),
                    Asked::Away => asked.close(false, cx),
                    Asked::High(high, softly) => asked.fit(high, softly, cx),
                    Asked::Look(dark) => {
                        let shown = asked.0.shown.borrow();
                        let material = shown.as_ref().and_then(|s| s.material.as_ref());
                        if let Some(material) = material {
                            material.appearance(dark);
                        }
                    }
                },
            );
            let left = this.clone();
            let root = cx.new(|cx| Root::new(launcher.clone(), window, cx));
            // A press anywhere else is where the person goes on.
            let was = std::cell::Cell::new(false);
            let leaves = root.update(cx, |_, cx| {
                cx.observe_window_activation(window, move |_, window, cx| {
                    let active = window.is_window_active();
                    if was.replace(active) && !active {
                        let left = left.clone();
                        cx.defer(move |cx| left.close(false, cx));
                    }
                })
            });
            if let Some(shown) = state.shown.borrow_mut().as_mut() {
                shown.launcher = launcher.downgrade();
                shown.material = material;
                shown._subs = vec![done, leaves];
            }
            root
        });
        self.0.shown.replace(Some(Shown {
            window: None,
            launcher: WeakEntity::new_invalid(),
            front,
            material: None,
            grows: None,
            _subs: Vec::new(),
        }));
        let this = self.clone();
        cx.spawn(async move |cx| {
            let window = opening.await;
            let laid = cx.update(|cx| {
                let mut shown = this.0.shown.borrow_mut();
                let Ok(window) = window else {
                    if shown.take().is_some() {
                        this.private_clipboard(false, cx);
                    }
                    return None;
                };
                let wanted = shown.as_mut().map(|s| s.window = Some(window.into()));
                drop(shown);
                let laid = window.update(cx, |_, window, _| match wanted {
                    Some(()) => Some(Laid::of(window)),
                    // The key was pressed again before it was there.
                    None => {
                        window.remove_window();
                        None
                    }
                });
                laid.ok().flatten()
            });
            if let Some(laid) = laid {
                laid.show(this.0.unseen, cx);
            }
        })
        .detach();
    }

    /// Takes this height. Its first line stays where it is.
    fn fit(&self, high: Pixels, softly: bool, cx: &mut App) {
        if !softly {
            self.0.high.set(Some(high));
        }
        let softly = softly && !zephium_ui::theme::prefers_reduced_motion(cx);
        let this = self.clone();
        let grows = cx.spawn(async move |cx| {
            // Nothing of the app is held here, so the system can draw it
            // within the same change.
            let window = cx.update(|cx| {
                let window = this.window()?;
                window.update(cx, |_, window, _| Laid::of(window)).ok()
            });
            let Some(window) = window else { return };
            let from = window.high(cx);
            let took = std::time::Instant::now();
            loop {
                let part = took.elapsed().as_secs_f32() / motion::lead().as_secs_f32();
                if !softly || part >= 1. {
                    break;
                }
                let part = zephium_ui::motion::ease_out(part);
                window.fit(from + (high - from) * part, cx);
                cx.background_executor().timer(FRAME).await;
            }
            window.fit(high, cx);
        });
        if let Some(shown) = self.0.shown.borrow_mut().as_mut() {
            shown.grows = Some(grows);
        }
    }

    /// `back` puts the person where they were. Without it they already are
    /// somewhere else.
    fn close(&self, back: bool, cx: &mut App) {
        let Some(shown) = self.0.shown.take() else {
            return;
        };
        self.private_clipboard(false, cx);
        if !self.0.around.private() {
            let _ = shown.launcher.update(cx, |launcher, _| launcher.leave());
        }
        if back {
            shown.front.give_back();
        }
        if let Some(window) = shown.window {
            cx.defer(move |cx| {
                let _ = window.update(cx, |_, window, _| window.remove_window());
            });
        }
    }
}

fn options(screen: Option<DisplayId>, high: Option<Pixels>, cx: &App) -> WindowOptions {
    let displays = cx.displays();
    let display = displays
        .into_iter()
        .find(|d| Some(d.id()) == screen)
        .or_else(|| cx.primary_display());
    let whole = size(sizes::launcher(), sizes::launcher_high());
    let mut bounds = display.as_ref().map_or_else(
        || Bounds::centered(None, whole, cx),
        |display| place(display.visible_bounds(), whole),
    );
    // It lies where all of it has room, however little it shows now.
    if let Some(high) = high {
        bounds.size.height = high.min(bounds.size.height);
    }
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: None,
        kind: WindowKind::PopUp,
        // On a Mac it comes when it is drawn, see [`Laid`].
        show: cfg!(not(target_os = "macos")),
        focus: cfg!(not(target_os = "macos")),
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        display_id: display.map(|d| d.id()),
        ..Default::default()
    }
}

/// In the middle, a little above it, and whole on a small screen.
fn place(area: Bounds<Pixels>, wanted: gpui::Size<Pixels>) -> Bounds<Pixels> {
    let edge = px(12.);
    let wide = wanted.width.min(area.size.width - edge * 2.);
    let high = wanted.height.min(area.size.height - edge * 2.);
    let down = (area.size.height * DOWN).min(area.size.height - high - edge);
    Bounds::new(
        point(
            area.origin.x + (area.size.width - wide) / 2.,
            area.origin.y + down,
        ),
        size(wide, high),
    )
}

#[cfg(target_os = "macos")]
fn native(window: &Window) -> Option<objc2::rc::Retained<objc2_app_kit::NSWindow>> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let RawWindowHandle::AppKit(handle) = HasWindowHandle::window_handle(window).ok()?.as_raw()
    else {
        return None;
    };
    // SAFETY: GPUI keeps the content view alive for this main-thread update.
    let view = unsafe { handle.ns_view.cast::<objc2_app_kit::NSView>().as_ref() };
    view.window()
}

/// A panel over every app, in every space, which is simply there: the app the
/// person works in stays the active one.
#[cfg(target_os = "macos")]
fn float(window: &Window, unseen: bool) {
    use objc2_app_kit::NSWindowAnimationBehavior;
    let Some(window) = native(window) else {
        return;
    };
    window.setAnimationBehavior(NSWindowAnimationBehavior::None);
    window.setHidesOnDeactivate(false);
    window.setHasShadow(true);
    if unseen {
        window.setAlphaValue(0.01);
        window.setIgnoresMouseEvents(true);
        window.setHasShadow(false);
    }
}

#[cfg(target_os = "windows")]
fn float(window: &Window, _: bool) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    if let Ok(handle) = HasWindowHandle::window_handle(window)
        && let RawWindowHandle::Win32(handle) = handle.as_raw()
    {
        zephium_system::round(handle.hwnd.get());
    }
}

/// A window that is drawn and not on screen yet. It is put there while
/// nothing of the app is held, so the system can ask for its first picture in
/// the same moment and never shows an empty panel.
struct Laid {
    #[cfg(target_os = "macos")]
    window: Option<objc2::rc::Retained<objc2_app_kit::NSWindow>>,
    #[cfg(target_os = "windows")]
    window: AnyWindowHandle,
}

impl Laid {
    fn of(window: &Window) -> Self {
        Self {
            #[cfg(target_os = "macos")]
            window: native(window),
            #[cfg(target_os = "windows")]
            window: window.window_handle(),
        }
    }

    #[cfg(target_os = "macos")]
    fn high(&self, _: &mut AsyncApp) -> Pixels {
        let window = self.window.as_ref();
        window.map_or(Pixels::ZERO, |window| px(window.frame().size.height as f32))
    }

    /// The top stays: a window of this system is held at its bottom.
    #[cfg(target_os = "macos")]
    fn fit(&self, high: Pixels, _: &mut AsyncApp) {
        let Some(window) = &self.window else { return };
        let mut frame = window.frame();
        let high = f64::from(f32::from(high.round()));
        if frame.size.height == high {
            return;
        }
        frame.origin.y += frame.size.height - high;
        frame.size.height = high;
        window.setFrame_display(frame, true);
    }

    #[cfg(target_os = "windows")]
    fn high(&self, cx: &mut AsyncApp) -> Pixels {
        let high = self
            .window
            .update(cx, |_, window, _| window.viewport_size().height);
        high.unwrap_or_default()
    }

    #[cfg(target_os = "windows")]
    fn fit(&self, high: Pixels, cx: &mut AsyncApp) {
        let _ = self.window.update(cx, |_, window, _| {
            window.resize(size(window.viewport_size().width, high.round()));
        });
    }

    #[cfg(target_os = "macos")]
    fn show(self, unseen: bool, _: &mut AsyncApp) {
        let Some(window) = self.window else { return };
        if let Some(content) = window.contentView() {
            for view in content.subviews() {
                view.setNeedsDisplay(true);
            }
        }
        if unseen {
            window.orderFrontRegardless();
        } else {
            window.makeKeyAndOrderFront(None);
        }
    }

    #[cfg(target_os = "windows")]
    fn show(self, unseen: bool, cx: &mut AsyncApp) {
        if !unseen {
            let _ = self
                .window
                .update(cx, |_, window, _| window.activate_window());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// It stays whole on the smallest screen and beside a tall dock.
    #[test]
    fn lies_on_the_screen() {
        let wanted = size(px(720.), px(464.));
        for (x, y, wide, high) in [
            (0., 25., 1512., 944.),
            (-1920., 0., 1920., 1080.),
            (0., 0., 640., 400.),
            (100., 0., 1024., 500.),
        ] {
            let area = Bounds::new(point(px(x), px(y)), size(px(wide), px(high)));
            let at = place(area, wanted);
            assert!(area.contains(&at.origin), "{area:?} {at:?}");
            assert!(area.contains(&at.bottom_right()), "{area:?} {at:?}");
        }
    }
}
