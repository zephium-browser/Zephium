//! The launcher's window. It is made when the key is pressed and gone when
//! the person is done, so a launcher nobody looks at draws nothing and holds
//! no drawing memory. What it knows of the computer outlives it.
//!
//! It has one size from the first frame to the last. What lies under its two
//! pieces follows the lower edge of the second one.

use std::cell::RefCell;
use std::rc::Rc;

use futures_util::future::BoxFuture;
use gpui::{
    point, px, size, AnyWindowHandle, App, AppContext as _, AsyncApp, Bounds, DisplayId, Pixels,
    Styled as _, Subscription, Task, WeakEntity, Window, WindowBounds, WindowKind, WindowOptions,
};
use gpui_component::Root;
use zephium_system::Front;
use zephium_ui::parts::inline::Rope;
#[cfg(target_os = "macos")]
use zephium_ui::parts::launcher::outlines;
use zephium_ui::parts::launcher::{whole, with_air};
use zephium_ui::tokens::size as sizes;
#[cfg(target_os = "macos")]
use zephium_ui::tokens::ActiveLook as _;

use super::{Around, Asked, Computer, Launcher, To};
#[cfg(target_os = "macos")]
use crate::material::Material;

/// How far down the free part of the screen it begins.
const DOWN: f32 = 0.2;

/// The one launcher of the program.
#[derive(Clone)]
pub struct Panel(Rc<State>);

struct State {
    around: Rc<dyn Around>,
    computer: Rc<Computer>,
    shown: RefCell<Option<Shown>>,
    /// A run nobody should notice: it takes no keyboard and can't be seen.
    unseen: bool,
}

struct Shown {
    window: Option<AnyWindowHandle>,
    launcher: WeakEntity<Launcher>,
    front: Front,
    #[cfg(target_os = "macos")]
    material: Option<Material>,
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

    /// Puts any window on screen like that, where no other comes to cover it.
    #[cfg(any(feature = "measure", all(debug_assertions, feature = "check-app")))]
    pub fn lay_unseen(window: AnyWindowHandle, cx: &mut AsyncApp) {
        let laid = window.update(cx, |_, window, _| {
            float(window, true);
            #[cfg(target_os = "macos")]
            if let Some(window) = native(window) {
                window.setLevel(objc2_app_kit::NSFloatingWindowLevel);
            }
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
            self.open(To::Start, cx);
        }
    }

    /// Opens it right at this place. From another one it only turns to it,
    /// and there the same key sends it away.
    pub fn go(&self, to: To, cx: &mut App) {
        if to == To::Start {
            return self.toggle(cx);
        }
        let shown = self.0.shown.borrow();
        let there = shown.as_ref().map(|s| (s.launcher.clone(), s.window));
        drop(shown);
        let Some((launcher, window)) = there else {
            return self.open(to, cx);
        };
        let turned = window.and_then(|window| {
            let turned = window.update(cx, |_, window, cx| {
                launcher
                    .update(cx, |launcher, cx| launcher.go_to(&to, window, cx))
                    .ok()
            });
            turned.ok().flatten()
        });
        if turned != Some(true) {
            self.close(true, cx);
        }
    }

    /// Puts the person where they were, for something else they asked for.
    pub fn put_away(&self, cx: &mut App) {
        self.close(true, cx);
    }

    /// Opens an app, or brings it forward. Nothing when it isn't there.
    pub fn open_app(&self, id: &str) -> Option<()> {
        let installed = self.0.computer.installed.borrow();
        crate::outside::open_app(installed.iter().find(|app| app.id == id)?);
        Some(())
    }

    /// Whether this app is there, once the apps were read.
    pub fn has_app(&self, id: &str) -> Option<bool> {
        let installed = self.0.computer.installed.borrow();
        (!installed.is_empty()).then(|| installed.iter().any(|app| app.id == id))
    }

    /// The same, after they were read again.
    pub fn look_for_app(&self, id: &str, cx: &mut App) -> Task<Option<bool>> {
        let read = self.0.computer.read_again(cx);
        let (this, id) = (self.clone(), id.to_owned());
        cx.spawn(async move |_| {
            read.await;
            this.has_app(&id)
        })
    }

    /// Everything stops now. What was written here and isn't kept yet comes
    /// back, each as a wait that ends in the words when they couldn't be kept.
    pub fn finish(&self, cx: &mut App) -> Vec<BoxFuture<'static, Option<Rope>>> {
        let shown = self.0.shown.borrow();
        let launcher = shown.as_ref().map(|s| s.launcher.clone());
        drop(shown);
        if let Some(launcher) = launcher.filter(|_| !self.0.around.private()) {
            let _ = launcher.update(cx, |launcher, cx| launcher.put_away(false, cx));
        }
        self.0.computer.owed()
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

    /// A download is further, or another one came.
    pub fn came(&self, cx: &mut App) {
        let shown = self.0.shown.borrow();
        let launcher = shown.as_ref().map(|s| s.launcher.clone());
        drop(shown);
        if let Some(launcher) = launcher {
            let _ = launcher.update(cx, |launcher, cx| launcher.shelf_came(cx));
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
            let all = launcher.rows.iter().chain(&launcher.late);
            all.map(named).collect()
        })
    }

    /// The note that is open here, for the same run.
    #[cfg(feature = "measure")]
    pub fn note(&self, cx: &App) -> Option<String> {
        let shown = self.0.shown.borrow();
        let launcher = shown.as_ref().and_then(|s| s.launcher.upgrade())?;
        let note = &launcher.read(cx).notes.note;
        note.list().map(|_| note.words().to_string())
    }

    /// Whether the system has accepted a non-empty ground.
    #[cfg(all(windows, feature = "measure"))]
    pub fn material(&self, cx: &App) -> Option<bool> {
        let launcher = self.0.shown.borrow().as_ref()?.launcher.upgrade()?;
        let backdrop = launcher.read(cx).backdrop.as_ref();
        Some(backdrop.is_some_and(super::backdrop::Backdrop::committed))
    }

    #[cfg(test)]
    pub fn launcher(&self) -> Option<gpui::Entity<Launcher>> {
        self.0.shown.borrow().as_ref()?.launcher.upgrade()
    }

    /// The window, while there is one.
    pub fn window(&self) -> Option<AnyWindowHandle> {
        self.0.shown.borrow().as_ref()?.window
    }

    fn open(&self, to: To, cx: &mut App) {
        #[cfg(windows)]
        if zephium_host::cards::ViewConstruction::current().stopping() {
            return;
        }
        #[cfg(windows)]
        zephium_ui::theme::set_platform(crate::system::read(), cx);
        self.private_clipboard(true, cx);
        let over_own = cx.active_window().is_some();
        let front = Front::now();
        let screen = front.screen().map(DisplayId::new);
        let this = self.clone();
        let mut options = options(screen, cx);
        if self.0.unseen {
            // It is never the active one, and has to be as quick as if it were.
            options.inactive_frame_interval = None;
        }
        let opening = cx.open_window(options, move |window, cx| {
            let state = &this.0;
            #[cfg(target_os = "macos")]
            let material = clear(window);
            #[cfg(target_os = "macos")]
            if let Some(material) = &material {
                material.appearance(cx.look().is_dark());
            }
            float(window, state.unseen);
            let launcher = cx.new(|cx| {
                let mut launcher =
                    Launcher::new(state.around.clone(), state.computer.clone(), window, cx);
                #[cfg(target_os = "macos")]
                {
                    launcher.material = material.is_some();
                }
                #[cfg(windows)]
                {
                    launcher.backdrop = super::backdrop::Backdrop::new(window, cx);
                }
                launcher.over_own = over_own;
                launcher.come(window, cx);
                launcher.go_to(&to, window, cx);
                launcher
            });
            let asked = this.clone();
            let done = cx.subscribe(
                &launcher,
                move |_, asked_for: &Asked, cx| match *asked_for {
                    Asked::Back => asked.close(true, cx),
                    Asked::Away => asked.close(false, cx),
                    #[cfg(target_os = "macos")]
                    Asked::Look(dark) => asked.on_material(|material| material.appearance(dark)),
                    #[cfg(target_os = "macos")]
                    Asked::Stands(high) => {
                        asked.on_material(|material| material.lay(&outlines(high)));
                    }
                },
            );
            let left = this.clone();
            let here = launcher.downgrade();
            let ground = gpui::transparent_black();
            let root = cx.new(|cx| Root::new(launcher.clone(), window, cx).bg(ground));
            // A press anywhere else is where the person goes on.
            // Windows can already have activated the popup before we subscribe.
            let was = std::cell::Cell::new(cfg!(windows) && window.is_window_active());
            let leaves = root.update(cx, |_, cx| {
                cx.observe_window_activation(window, move |_, window, cx| {
                    let active = window.is_window_active();
                    if was.replace(active) && !active {
                        let left = left.clone();
                        let here = here.clone();
                        cx.defer(move |cx| {
                            if !cfg!(windows) || left.shows(&here) {
                                left.close(false, cx);
                            }
                        });
                    }
                })
            });
            #[cfg(windows)]
            {
                // Alt+F4 and the system menu must put the note away before
                // the native window releases its last reference to the editor.
                let closing = this.clone();
                let here = launcher.downgrade();
                window.on_window_should_close(cx, move |_, cx| {
                    if closing.shows(&here) {
                        let _ = closing.dismiss(cx);
                    }
                    true
                });
            }
            if let Some(shown) = state.shown.borrow_mut().as_mut() {
                shown.launcher = launcher.downgrade();
                #[cfg(target_os = "macos")]
                {
                    shown.material = material;
                }
                shown._subs = vec![done, leaves];
            }
            root
        });
        self.0.shown.replace(Some(Shown {
            window: None,
            launcher: WeakEntity::new_invalid(),
            front,
            #[cfg(target_os = "macos")]
            material: None,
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
                #[cfg(windows)]
                if zephium_host::cards::ViewConstruction::current().stopping() {
                    drop(shown);
                    let _ = this.dismiss(cx);
                    let _ = window.update(cx, |_, window, _| window.remove_window());
                    return None;
                }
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

    #[cfg(target_os = "macos")]
    fn on_material(&self, does: impl FnOnce(&Material)) {
        let shown = self.0.shown.borrow();
        if let Some(material) = shown.as_ref().and_then(|s| s.material.as_ref()) {
            does(material);
        }
    }

    fn shows(&self, launcher: &WeakEntity<Launcher>) -> bool {
        self.0
            .shown
            .borrow()
            .as_ref()
            .is_some_and(|s| s.launcher == *launcher)
    }

    fn dismiss(&self, cx: &mut App) -> Option<Shown> {
        let shown = self.0.shown.take()?;
        self.private_clipboard(false, cx);
        if !self.0.around.private() {
            let _ = shown.launcher.update(cx, |launcher, cx| launcher.leave(cx));
        }
        Some(shown)
    }

    /// `back` puts the person where they were. Without it they already are
    /// somewhere else.
    fn close(&self, back: bool, cx: &mut App) {
        let Some(shown) = self.dismiss(cx) else {
            return;
        };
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

fn options(screen: Option<DisplayId>, cx: &App) -> WindowOptions {
    let displays = cx.displays();
    let display = displays
        .into_iter()
        .find(|d| Some(d.id()) == screen)
        .or_else(|| cx.primary_display());
    let whole = whole();
    let bounds = display.as_ref().map_or_else(
        || Bounds::centered(None, whole, cx),
        |display| place(display.visible_bounds(), whole),
    );
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: None,
        kind: WindowKind::PopUp,
        #[cfg(windows)]
        windows_underlay: true,
        #[cfg(windows)]
        window_background: gpui::WindowBackgroundAppearance::Transparent,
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

/// In the middle, a little above it, and whole on a small screen. The room
/// for its shadow lies around that, and may go beyond the screen.
fn place(area: Bounds<Pixels>, wanted: gpui::Size<Pixels>) -> Bounds<Pixels> {
    let edge = px(12.);
    let wide = wanted.width.min(area.size.width - edge * 2.);
    let high = wanted.height.min(area.size.height - edge * 2.);
    let down = (area.size.height * DOWN).min(area.size.height - high - edge);
    let (sides, above, _) = sizes::launcher_air();
    Bounds::new(
        point(
            area.origin.x + (area.size.width - wide) / 2. - sides,
            area.origin.y + down - above,
        ),
        with_air(size(wide, high)),
    )
}

/// The window is clear, and only its two pieces lie on something.
#[cfg(target_os = "macos")]
fn clear(window: &mut Window) -> Option<Material> {
    Material::under(window, &outlines(px(0.)))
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
    // Each of its pieces casts its own.
    window.setHasShadow(false);
    if unseen {
        window.setAlphaValue(0.01);
        window.setIgnoresMouseEvents(true);
    }
}

#[cfg(target_os = "windows")]
fn float(_: &Window, _: bool) {}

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
        let (sides, above, below) = sizes::launcher_air();
        for (x, y, wide, high) in [
            (0., 25., 1512., 944.),
            (-1920., 0., 1920., 1080.),
            (0., 0., 640., 400.),
            (100., 0., 1024., 500.),
        ] {
            let area = Bounds::new(point(px(x), px(y)), size(px(wide), px(high)));
            let at = place(area, whole());
            let from = at.origin + point(sides, above);
            let to = at.bottom_right() - point(sides, below);
            assert!(area.contains(&from), "{area:?} {at:?}");
            assert!(area.contains(&to), "{area:?} {at:?}");
        }
    }
}
