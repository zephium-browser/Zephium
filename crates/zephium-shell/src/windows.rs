//! One launch listener, dispatcher and quit deadline across all profile windows.
use super::*;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

mod clipboard;
#[cfg(all(debug_assertions, feature = "check-app", feature = "measure"))]
mod day;
mod launch;
mod links;
#[cfg(windows)]
mod ready;
#[cfg(windows)]
mod region;
#[cfg(windows)]
mod tray;
pub(super) use clipboard::Kept;
use futures_util::future::{FutureExt as _, LocalBoxFuture, Shared};
use gpui::{AnyWindowHandle, AsyncApp, WeakEntity};
use zephium_core::ids::ProfileId;
use zephium_host::cards::{ShutdownProgress, ShutdownStep, SHUTDOWN_WORK};
use zephium_host::launch::Target;

#[derive(Clone)]
pub(super) struct Desktop(Rc<RefCell<State>>);
struct State {
    #[cfg(windows)]
    shutdown: Option<(Instant, ShutdownProgress)>,
    #[cfg(windows)]
    saving: Option<Closing>,
    session: Option<Session>,
    closing: Option<Closing>,
    requests: async_channel::Receiver<Request>,
    opening: Option<Task<()>>,
    #[cfg(windows)]
    link_ready: Rc<tokio::sync::Notify>,
    pending: std::collections::VecDeque<links::Delivery>,
    /// What the launcher was asked for while no window was open.
    deeds: Vec<zephium_shell::launcher::Deed>,
    launcher: Option<zephium_shell::launcher::Panel>,
}
type Draft = zephium_ui::parts::inline::Rope;

struct Rescue {
    #[cfg(windows)]
    window: isize,
    text: Draft,
}
impl Rescue {
    fn offer_all(items: Vec<Self>, stopping: &AtomicBool) {
        let count = items.len();
        for (i, item) in items.into_iter().enumerate() {
            let message = if count == 1 {
                "The disk may be full. Copy your text before closing, then paste it somewhere safe."
                    .to_owned()
            } else if i == 0 {
                format!("The disk may be full. Copy the first of {count} notes, then paste it somewhere safe.")
            } else {
                format!("Note {} of {count}. Paste the previous text somewhere safe before replacing it on the clipboard.", i+1)
            };
            item.offer(&message, stopping);
        }
    }
    fn offer(self, mut message: &str, stopping: &AtomicBool) {
        while !stopping.load(Ordering::Acquire) {
            if host::platform::rescue_question(message, false) {
                #[cfg(windows)]
                let copied =
                    zephium_host::passwords::clipboard::rescue(&self.text.to_string(), self.window);
                #[cfg(target_os = "macos")]
                let copied =
                    zephium_host::passwords::clipboard::write(&self.text.to_string()).is_some();
                if copied {
                    return;
                }
                message = "The clipboard didn’t accept the text. Try copying again.";
            } else if stopping.load(Ordering::Acquire)
                || !host::platform::rescue_question(
                    "Closing without a copy will lose your changes.",
                    true,
                )
            {
                return;
            }
        }
    }
}

type Rescues = Rc<RefCell<Vec<Rescue>>>;
type WindowRecord = Rc<RefCell<SavedWindow>>;

struct Session {
    #[cfg(windows)]
    private_stop: Arc<PrivateStop>,
    #[cfg(windows)]
    ready: Option<ready::Ready>,
    #[cfg(windows)]
    _region: Task<()>,
    rescues: Rescues,
    stopping: std::sync::Arc<AtomicBool>,
    profiles: Vec<OpenProfile>,
    windows: Vec<Link>,
    retiring: Vec<Closing>,
    saves: Vec<Closing>,
    restoring: Vec<SavedWindow>,
    last_regular: ProfileId,
    last_closed: Option<WindowRecord>,
    cleanup_notice: Option<&'static str>,
    missed_positions: MissedPositions,
    clean: bool,
    check: bool,
    dispatcher: Dispatcher,
    updates: Option<zephium_host::updates::Session>,
    listener: Option<tokio::task::JoinHandle<()>>,
    temp: Option<tempfile::TempDir>,
}
struct OpenProfile {
    core: Rc<CardHost>,
    marker: Option<SessionMarker>,
    temp: Option<zephium_host::cards::PrivateDirectory>,
}
#[derive(Clone)]
struct Link {
    #[cfg(windows)]
    hwnd: isize,
    handle: AnyWindowHandle,
    app: WeakEntity<App>,
    host: Rc<RefCell<Host>>,
    pages: Rc<RefCell<Surfaces>>,
    profile: ProfileId,
    owner: ProfileId,
    private: bool,
    frame: Frame,
}
#[derive(Default, Clone)]
pub(super) struct Frame {
    screen: String,
    bounds: [f32; 4],
    maximized: bool,
}

fn fit([x, y, w, h]: [f32; 4], area: [f32; 4], same: bool) -> [f32; 4] {
    let [left, top, width, height] = area;
    let w = w.max(720.).min(width);
    let h = h.max(480.).min(height);
    let x = if same && x.is_finite() {
        x.clamp(0., width - w)
    } else {
        (width - w) / 2.
    };
    let y = if same && y.is_finite() {
        y.clamp(0., height - h)
    } else {
        (height - h) / 2.
    };
    [left + x, top + y, w, h]
}

/// A run that tries the launcher in the whole app while somebody works on this
/// computer. Its windows can't be seen and never get the keyboard.
pub(super) fn walking() -> bool {
    cfg!(feature = "measure") && flags().any(|a| a == "--walk-launcher")
}

/// The same for a part of the app check that has no use for the front.
pub(super) fn unseen() -> bool {
    walking()
        || cfg!(all(debug_assertions, feature = "check-app"))
            && flags().any(|a| a == "--check-unseen")
}

/// Brings this window before every other.
fn front(window: &mut Window, cx: &mut gpui::App) {
    // A deferred launcher action can finish after the quit hide pass.
    #[cfg(windows)]
    if zephium_host::cards::ViewConstruction::current().stopping() {
        return;
    }
    if !unseen() {
        cx.activate(true);
        window.activate_window();
    }
}

/// How far a window stands down and to the right of the one it would cover.
const STEP: f32 = 28.;

/// Moves a new window off those it would lie on, so each can be seen and
/// taken hold of. At the edge it gets smaller, then starts over at the top.
fn clear_of(mut at: [f32; 4], area: [f32; 4], others: &[[f32; 4]]) -> [f32; 4] {
    let [left, top, width, height] = area;
    let covers = |at: &[f32; 4]| {
        others
            .iter()
            .any(|o| (o[0] - at[0]).abs() < STEP / 2. && (o[1] - at[1]).abs() < STEP / 2.)
    };
    for _ in 0..others.len() {
        if !covers(&at) {
            break;
        }
        for (i, start, long, least) in [(0, left, width, 720.), (1, top, height, 480.)] {
            at[i] += STEP;
            let room = start + long - at[i];
            if at[i + 2] > room && room >= least {
                at[i + 2] = room;
            } else if room < least {
                at[i] = start;
            }
        }
    }
    at
}

fn maximized(saved: Option<bool>, beside: Option<&Frame>, empty: bool) -> bool {
    if cfg!(windows)
        && empty
        && let Some(last) = beside
    {
        return last.maximized;
    }
    saved.unwrap_or_default()
}

/// `beside` is the window a new one comes from, `open` all that stand.
pub(super) fn options(
    saved: Option<&SavedWindow>,
    beside: Option<&Frame>,
    open: &[Frame],
    probe: bool,
    cx: &gpui::App,
) -> WindowOptions {
    let on = |screen: &str| {
        cx.displays()
            .into_iter()
            .find(|d| d.uuid().is_ok_and(|id| id.to_string() == screen))
    };
    let (display, frame) = match (saved, beside) {
        #[cfg(windows)]
        (_, Some(last)) if open.is_empty() => (on(&last.screen), last.bounds),
        (Some(v), _) => (on(&v.screen), v.frame),
        (None, Some(v)) => (on(&v.screen), v.bounds),
        _ => (None, [0., 0., 1280., 820.]),
    };
    let same = display.is_some();
    let display = display.or_else(|| cx.primary_display());
    let bounds = if let Some(display) = display.as_ref() {
        let a = display.visible_bounds();
        let area = [
            a.origin.x.into(),
            a.origin.y.into(),
            a.size.width.into(),
            a.size.height.into(),
        ];
        let mut at = fit(frame, area, same);
        // Put back where it stood, it may lie on others as it did.
        if saved.is_none() || !same {
            let screen = display.uuid().map(|id| id.to_string()).unwrap_or_default();
            let others: Vec<_> = open
                .iter()
                .filter(|o| o.screen == screen)
                .map(|o| {
                    [
                        area[0] + o.bounds[0],
                        area[1] + o.bounds[1],
                        o.bounds[2],
                        o.bounds[3],
                    ]
                })
                .collect();
            at = clear_of(at, area, &others);
        }
        let [x, y, w, h] = at;
        Bounds::new(gpui::point(px(x), px(y)), size(px(w), px(h)))
    } else {
        Bounds::centered(None, size(px(1280.), px(820.)), cx)
    };
    WindowOptions {
        show: !probe,
        focus: !probe,
        display_id: display.map(|d| d.id()),
        window_bounds: Some(
            if maximized(saved.map(|s| s.maximized), beside, open.is_empty()) {
                WindowBounds::Maximized(bounds)
            } else {
                WindowBounds::Windowed(bounds)
            },
        ),
        window_min_size: Some(size(px(720.), px(480.))),
        titlebar: Some(TitlebarOptions {
            title: Some("Zephium".into()),
            appears_transparent: true,
            traffic_light_position: Some(zephium_ui::parts::ground::window_buttons()),
        }),
        ..Default::default()
    }
}

impl Desktop {
    pub(super) fn start(
        start: Startup,
        advisories: RuntimeSecurityAdvisories,
        window: &mut Window,
        cx: &mut gpui::App,
    ) -> Result<()> {
        let Startup {
            mut storage,
            requests,
            updates,
            listener,
            check,
            marker,
            interrupted,
            temp,
            clipboard,
            profile,
            product,
            writer,
            saved,
        } = start;
        let keys = clipboard.takes_keys();
        #[cfg(all(windows, debug_assertions, feature = "check-app"))]
        let keys = keys || (profile.temporary() && ready::checking().is_some());
        let (dispatcher, dispatch) = Dispatcher::new(cx);
        #[cfg(windows)]
        let region = region::watch(cx);
        let (save, requested) = async_channel::bounded(1);
        let stopping = Arc::new(AtomicBool::new(false));
        let private_stop = Arc::new(PrivateStop {
            once: std::sync::Once::new(),
            stopping: stopping.clone(),
            save,
            #[cfg(windows)]
            runtime: tokio::runtime::Handle::current(),
            #[cfg(windows)]
            layout_claimed: Default::default(),
        });
        let emergency = private_stop.clone();
        let cleanup_notice = storage.take_cleanup_notice();
        let (core, events) = CardHost::start(
            profile,
            window,
            dispatch,
            advisories,
            storage,
            Arc::new(move || emergency.stop(None)),
        )?;
        let core = Rc::new(core);
        let desktop = Self(Rc::new(RefCell::new(State {
            #[cfg(windows)]
            shutdown: None,
            #[cfg(windows)]
            saving: None,
            session: Some(Session {
                #[cfg(windows)]
                private_stop,
                #[cfg(windows)]
                ready: None,
                #[cfg(windows)]
                _region: region,
                rescues: Default::default(),
                stopping,
                profiles: vec![OpenProfile {
                    core: core.clone(),
                    marker: Some(marker),
                    temp: None,
                }],
                windows: Vec::new(),
                retiring: Vec::new(),
                saves: Vec::new(),
                restoring: saved.clone(),
                last_closed: None,
                cleanup_notice,
                missed_positions: MissedPositions::default(),
                last_regular: core.profile().id(),
                clean: true,
                check,
                dispatcher,
                updates,
                listener,
                temp,
            }),
            closing: None,
            requests: requests.clone(),
            opening: None,
            #[cfg(windows)]
            link_ready: Default::default(),
            pending: Default::default(),
            deeds: Vec::new(),
            launcher: None,
        })));
        desktop.share_clipboard(clipboard, cx);
        let left = core.clear_left(interrupted);
        // The fresh run keeps its directory and the warm run owns it. Use
        // the measurement flag for both, without taking personal shortcuts.
        let measure = cfg!(all(windows, feature = "measure")) && flags().any(|a| a == "--measure");
        if keys || measure {
            desktop.install_launcher(&core, window.window_handle(), keys, cx);
        }
        #[cfg(feature = "measure")]
        if walking() {
            desktop.walk_launcher(&core, cx);
        }
        #[cfg(windows)]
        if keys && !check {
            desktop.install_ready(&core, cx);
        }
        cx.spawn(async move |_| left.await).detach();
        #[cfg(all(debug_assertions, feature = "check-app", feature = "measure"))]
        if day::asked() {
            day::start(&desktop, &product, cx)?;
        }
        desktop.mount(&core, product, &mut Some(writer), interrupted, window, cx)?;
        let owner = desktop.clone();
        cx.spawn(async move |cx| {
            if let Ok(request) = requested.recv().await {
                if request.claimed.swap(true, Ordering::AcqRel) {
                    return;
                }
                let deadline = request.deadline;
                let closing = cx.update(|cx| owner.save_before_stop(cx, deadline));
                let saved = tokio::time::timeout_at(deadline.into(), closing.wait())
                    .await
                    .unwrap_or(false);
                let _ = request.reply.send(saved);
            }
        })
        .detach();
        // The workspace can accept input before native page protection settles.
        // Keep the separate protected-frame measurement in App::ready.
        #[cfg(feature = "measure")]
        window.on_next_frame(|w, _| {
            w.on_next_frame(|_, _| println!("MEASURE workspace"));
        });
        let owner = desktop.clone();
        cx.spawn(async move |cx| {
            while let Ok(event) = events.recv().await {
                cx.update(|cx| owner.route(event, cx));
            }
            if owner.0.borrow().session.is_some() {
                cx.update(zephium_shell::request_quit);
            }
        })
        .detach();
        let owner = desktop.clone();
        desktop.0.borrow_mut().opening = Some(cx.spawn(async move |cx| {
            for row in saved {
                owner.request(Request::NewWindow, Some(row), cx).await;
            }
            while let Ok(request) = requests.recv().await {
                owner.request(request, None, cx).await;
            }
        }));
        #[cfg(target_os = "macos")]
        {
            let (tx, rx) = async_channel::bounded(1);
            host::platform::defer_quit(tx)?;
            let owner = desktop.clone();
            cx.spawn(async move |cx| {
                while rx.recv().await.is_ok() {
                    if !owner.confirm_pdfs(None, cx).await {
                        host::platform::cancel_quit();
                        continue;
                    }
                    zephium_host::cards::ViewConstruction::current().stop();
                    if let Some(closing) = cx.update(|cx| owner.quit(cx)) {
                        closing.exit().await;
                    }
                    host::platform::finish_quit(cx);
                    break;
                }
            })
            .detach();
        }
        let owner = desktop.clone();
        cx.on_action(move |_: &zephium_shell::actions::CloseWindow, cx| {
            let Some(front) = cx.active_window() else {
                return;
            };
            if owner.request_close(front, cx) {
                #[cfg(target_os = "macos")]
                let _ = front.update(cx, |_, window, _| host::platform::hide_on_close(window));
            }
        });
        #[cfg(windows)]
        desktop.install_quit(
            cx,
            |owner, cx| owner.leave_question(None, cx),
            host::platform::hide_on_quit,
        );
        #[cfg(all(windows, debug_assertions, feature = "check-app"))]
        let owner_for_check = desktop.clone();
        // GPUI starts its 200 ms timer *after* collecting these callbacks.
        // WM_ENDSESSION may terminate us immediately on return.
        cx.on_app_quit(move |cx| {
            #[cfg(windows)]
            desktop.end_session(cx);
            #[cfg(not(windows))]
            if let Some(closing) = desktop.quit(cx) {
                cx.foreground_executor().block_on(closing.exit());
            }
            std::future::ready(())
        })
        .detach();
        #[cfg(all(debug_assertions, feature = "check-app"))]
        if zephium_shell::check::windows::asked() {
            #[cfg(feature = "measure")]
            if day::asked() {
                return Ok(());
            }
            #[cfg(windows)]
            if let Some(part) = ready::checking() {
                if part != "ready-probe" {
                    let owner = owner_for_check;
                    cx.spawn(async move |cx| {
                        zephium_shell::check::windows::walk(cx).await;
                        if part == "ready" {
                            owner.check_icon_quit();
                        }
                    })
                    .detach();
                }
                return Ok(());
            }
            cx.spawn(async move |cx| zephium_shell::check::windows::walk(cx).await)
                .detach();
        }
        Ok(())
    }

    fn mount(
        &self,
        core: &CardHost,
        product: Product,
        writer: &mut Option<Writer>,
        interrupted: bool,
        window: &mut Window,
        cx: &mut gpui::App,
    ) -> Result<Entity<App>> {
        anyhow::ensure!(!core.failed());
        let app = App::bind(self.clone(), core, product, writer, interrupted, window, cx)?;
        self.bounds(window.window_handle(), window, cx);
        app.update(cx, |app, cx| app.ready(window, cx));
        window.replace_root(cx, |window, cx| {
            gpui_component::Root::new(app.clone(), window, cx)
        });
        #[cfg(windows)]
        if !core.private() {
            let notices = self
                .0
                .borrow_mut()
                .session
                .as_mut()
                .and_then(|s| s.ready.as_mut())
                .and_then(|ready| ready.notices.remove(&core.profile().id()));
            if let Some(ids) = notices {
                app.update(cx, |app, cx| {
                    app.shell
                        .update(cx, |shell, cx| shell.resume_downloads(ids, cx));
                });
            }
        }
        let notice = self
            .0
            .borrow_mut()
            .session
            .as_mut()
            .and_then(|s| s.cleanup_notice.take());
        if let Some(message) = notice {
            app.update(cx, |app, cx| {
                app.shell
                    .update(cx, |shell, cx| shell.window_failed(message, cx));
            });
        }
        Ok(app)
    }

    pub(super) fn register(
        &self,
        core: &CardHost,
        host: Rc<RefCell<Host>>,
        pages: &Rc<RefCell<Surfaces>>,
        window: &Window,
        app: WeakEntity<App>,
    ) {
        let mut state = self.0.borrow_mut();
        let Some(s) = state.session.as_mut() else {
            return;
        };
        let profile = core.profile().id();
        Surfaces::join(
            pages,
            s.windows
                .iter()
                .filter(|w| w.profile == profile)
                .map(|w| w.pages.clone()),
            window,
        );
        if !core.private() {
            s.last_closed = None;
        }
        #[cfg(windows)]
        if let Some(ready) = &mut s.ready {
            ready.hide();
            ready.retained.remove(&profile);
        } else if let Ok(hwnd) = host::platform::hwnd(window) {
            region::listen(hwnd);
        }
        s.windows.push(Link {
            #[cfg(windows)]
            hwnd: host::platform::hwnd(window).unwrap_or_default(),
            handle: window.window_handle(),
            app,
            host,
            pages: pages.clone(),
            profile,
            owner: core.profile().owner_id(),
            private: core.private(),
            frame: Frame::default(),
        });
    }
    pub(super) fn bounds(&self, id: AnyWindowHandle, window: &Window, cx: &gpui::App) {
        let Some(d) = window.display(cx) else { return };
        let origin = d.visible_bounds().origin;
        let frame = window.window_bounds();
        let b = frame.get_bounds();
        if let Some(link) = self
            .0
            .borrow_mut()
            .session
            .as_mut()
            .and_then(|s| s.windows.iter_mut().find(|v| v.handle == id))
        {
            link.frame = Frame {
                screen: d.uuid().map(|u| u.to_string()).unwrap_or_default(),
                bounds: [
                    (b.origin.x - origin.x).into(),
                    (b.origin.y - origin.y).into(),
                    b.size.width.into(),
                    b.size.height.into(),
                ],
                maximized: matches!(frame, WindowBounds::Maximized(_)),
            };
        }
    }

    pub(super) fn focus(&self, id: AnyWindowHandle) {
        let mut state = self.0.borrow_mut();
        let Some(s) = state.session.as_mut() else {
            return;
        };
        if let Some(i) = s.windows.iter().position(|v| v.handle == id) {
            let link = s.windows.remove(i);
            if let Some(p) = s
                .profiles
                .iter()
                .find(|p| p.core.profile().id() == link.profile)
            {
                p.core.activate();
            }
            if !link.private {
                s.last_regular = link.profile;
            }
            s.windows.push(link);
        }
    }

    async fn request(&self, request: Request, saved: Option<SavedWindow>, cx: &mut AsyncApp) {
        // Quit cancels this task. Keep an already acknowledged launch in
        // the desktop before the first await so the quit drain can take it.
        let request = self.0.borrow_mut().collect_links(request);
        let incoming = request.is_none();
        let request = request.unwrap_or_else(|| Request::Show(vec![]));
        #[cfg(windows)]
        if self.0.borrow().shutdown.is_some() {
            return;
        }
        let source = match request {
            Request::NewWindowFrom(id) => Some(id),
            Request::Private(id)
            | Request::OtherProfile(id)
            | Request::Profile(id, _)
            | Request::CloseProfile(id, _) => id,
            _ => None,
        };
        let origin = {
            let state = self.0.borrow();
            let Some(s) = &state.session else { return };
            let link = source.map_or_else(
                // A launcher request has no source window. Do not retain a
                // private link across the open or inherit its owner's profile.
                || s.windows.iter().rev().find(|w| !w.private),
                |id| {
                    s.windows
                        .iter()
                        .find(|w| w.handle.window_id().as_u64() == id)
                },
            );
            if source.is_some() && link.is_none() {
                return;
            }
            link.cloned()
        };
        if let Request::CloseProfile(_, id) = request {
            let done = self.close_profile(id, origin.as_ref(), cx).await;
            if let Some(origin) = origin {
                let _ = origin.app.update(cx, |app, cx| {
                    app.shell
                        .update(cx, |shell, cx| shell.profile_closed(id, done, cx))
                });
            }
            return;
        }
        let saved = saved.or_else(|| {
            let state = self.0.borrow();
            let s = state.session.as_ref()?;
            (s.windows.is_empty() && matches!(request, Request::NewWindow | Request::Show(_)))
                .then(|| s.last_closed.as_ref().map(|row| row.borrow().clone()))
                .flatten()
        });
        #[cfg(windows)]
        if let Some(ready) = self
            .0
            .borrow_mut()
            .session
            .as_mut()
            .and_then(|s| s.ready.as_mut())
        {
            ready.opening = true;
        }
        let result = if incoming {
            self.open_links(cx).await
        } else {
            self.open(request, saved, origin.as_ref(), cx).await
        };
        #[cfg(windows)]
        {
            if let Some(ready) = self
                .0
                .borrow_mut()
                .session
                .as_mut()
                .and_then(|s| s.ready.as_mut())
            {
                ready.opening = false;
            }
            cx.update(|cx| self.downloads_changed(cx));
        }
        if let Err(error) = result {
            let message = if error.to_string() == zephium_host::settings::PROXY_ERROR {
                zephium_host::settings::PROXY_ERROR
            } else {
                "Couldn’t open the window. Try again."
            };
            let target = self.0.borrow().session.as_ref().and_then(|s| {
                s.windows
                    .iter()
                    .find(|w| origin.as_ref().is_some_and(|o| o.handle == w.handle))
                    .or_else(|| s.windows.last())
                    .cloned()
            });
            if let Some(target) = target {
                let _ = target.app.update(cx, |app, cx| {
                    app.shell
                        .update(cx, |shell, cx| shell.window_failed(message, cx))
                });
            } else {
                eprintln!("{message}");
            }
        }
    }

    async fn open(
        &self,
        request: Request,
        saved: Option<SavedWindow>,
        origin: Option<&Link>,
        cx: &mut AsyncApp,
    ) -> Result<()> {
        let (primary, last, count) = {
            let state = self.0.borrow();
            let Some(s) = &state.session else {
                return Ok(());
            };
            (
                s.profiles[0].core.clone(),
                s.windows.iter().rev().find(|w| !w.private).cloned(),
                s.windows.len() + s.retiring.len(),
            )
        };
        let chosen = match &request {
            Request::Profile(_, id) => Some(*id),
            _ => None,
        };
        if let Some(id) = chosen {
            let there = self.0.borrow().session.as_ref().and_then(|s| {
                let mut windows = s.windows.iter().rev();
                windows
                    .find(|w| !w.private && w.profile == id)
                    .map(|w| w.handle)
            });
            if let Some(handle) = there {
                return handle.update(cx, |_, window, cx| {
                    front(window, cx);
                });
            }
        }
        let private = matches!(request, Request::Private(_));
        let other = matches!(request, Request::OtherProfile(_));
        if let Request::Show(_) = request {
            if let Some(link) = last {
                link.handle.update(cx, |_, window, cx| {
                    front(window, cx);
                    self.deliver_pending(cx);
                })?;
                return Ok(());
            }
        } else if matches!(request, Request::QuitCheck) {
            if let Some(link) = last {
                link.app.update(cx, |app, cx| {
                    if app.host.borrow().core.ready() {
                        zephium_shell::request_quit(cx)
                    } else {
                        app.quit_when_ready = true;
                    }
                })?;
            } else {
                cx.update(zephium_shell::request_quit);
            }
            return Ok(());
        }
        let mut id = saved
            .as_ref()
            .map(|v| v.scope.profile)
            .or_else(|| origin.map(|v| v.owner))
            .or_else(|| last.as_ref().map(|v| v.profile))
            .unwrap_or(primary.profile().id());
        if other {
            let owner = &primary.profile().profiles;
            owner
                .ask(zephium_host::profiles::ProfileAsk::Refresh)
                .map_err(anyhow::Error::msg)?
                .await?
                .map_err(anyhow::Error::msg)?;
            let rows = owner.latest();
            let list = &rows.value.profiles;
            anyhow::ensure!(!list.is_empty());
            if list.len() == 1
                && let Some(link) = origin
            {
                link.handle.update(cx, |_, window, cx| {
                    window.dispatch_action(Box::new(zephium_shell::actions::ShowPersonMenu), cx);
                })?;
                return Ok(());
            }
            let index = list.iter().position(|p| p.id == id).unwrap_or_default();
            id = list[(index + 1) % list.len()].id;
        }
        if let Some(chosen) = chosen {
            id = chosen;
        }
        anyhow::ensure!(count < 32);
        let beside = origin.map(|o| o.handle);
        let (beside, open) = {
            let state = self.0.borrow();
            let windows = state.session.as_ref().map(|s| s.windows.as_slice());
            let windows = windows.unwrap_or_default();
            let beside = windows
                .iter()
                .find(|w| Some(w.handle) == beside)
                .or(windows.last());
            let open = windows.iter().map(|w| w.frame.clone());
            (beside.map(|w| w.frame.clone()), open.collect::<Vec<_>>())
        };
        #[cfg(windows)]
        let beside = beside.or_else(|| {
            let state = self.0.borrow();
            state.session.as_ref()?.ready.as_ref()?.last.clone()
        });
        let options = cx.update(|cx| options(saved.as_ref(), beside.as_ref(), &open, unseen(), cx));
        // Show the same quiet first frame as launch, before any store or policy work.
        let handle = cx
            .open_window(options, |_, cx| cx.new(|_| Opening::default()))
            .await?;
        handle.update(cx, |_, window, cx| {
            front(window, cx);
            #[cfg(windows)]
            if let Some(clips) = zephium_shell::clips::Clips::of(cx) {
                clips.windowless(None);
            }
        })?;
        #[cfg(any(feature = "measure", all(debug_assertions, feature = "check-app")))]
        if unseen() {
            zephium_shell::launcher::Panel::lay_unseen(handle.into(), cx);
        }
        #[cfg(windows)]
        if let Some(ready) = self
            .0
            .borrow()
            .session
            .as_ref()
            .and_then(|s| s.ready.as_ref())
        {
            ready.hide();
        }
        let result = self.open_profile(id, private, saved, handle, cx).await;
        #[cfg(windows)]
        if result.is_err() {
            // Binding a workspace can replace the owner before restore fails.
            if let Some(s) = &self.0.borrow().session
                && s.windows.is_empty()
                && let Some(ready) = &s.ready
                && !s.profiles[0].core.parent(ready)
            {
                cx.update(zephium_shell::request_quit);
            }
            cx.update(|cx| self.show_if_empty(cx));
        }
        #[cfg(windows)]
        if result.is_err() && !wait_for_views(cx).await {
            return result;
        }
        if result.is_err()
            && handle
                .update(cx, |_, window, _| window.remove_window())
                .is_err()
        {
            // The person closed it during restore.
            return Ok(());
        }
        result
    }

    async fn open_profile(
        &self,
        id: ProfileId,
        private: bool,
        saved: Option<SavedWindow>,
        handle: gpui::WindowHandle<Opening>,
        cx: &mut AsyncApp,
    ) -> Result<()> {
        // An immediate reopen must not race the previous writer's slot or
        // the named profile's registration and product lock.
        let retiring = self
            .0
            .borrow()
            .session
            .as_ref()
            .map(|s| s.retiring.clone())
            .unwrap_or_default();
        for closing in retiring {
            closing.wait().await;
        }
        let primary = {
            let state = self.0.borrow();
            let Some(session) = &state.session else {
                return Ok(());
            };
            session.profiles[0].core.clone()
        };
        let existing = self
            .0
            .borrow()
            .session
            .as_ref()
            .and_then(|s| s.profiles.iter().find(|p| p.core.profile().id() == id))
            .map(|p| p.core.clone());
        let fresh = private || existing.is_none();
        let (core, interrupted) = if !private && let Some(core) = existing.as_ref() {
            #[cfg(windows)]
            if self
                .0
                .borrow()
                .session
                .as_ref()
                .and_then(|s| s.ready.as_ref())
                .is_some_and(|ready| ready.resume(id))
            {
                anyhow::ensure!(handle.update(cx, |_, window, _| core.parent(window))?);
                core.restore_extensions().await?;
            }
            (core.clone(), false)
        } else {
            let (profile, temp, marker, interrupted) = if private {
                let (dir, temp) = primary.private_directory().await?;
                (
                    existing
                        .as_ref()
                        .ok_or_else(|| anyhow::anyhow!("source closed"))?
                        .profile()
                        .private(dir)
                        .await?,
                    Some(temp),
                    None,
                    false,
                )
            } else {
                let profile = primary.profile().named(id).await?;
                let (marker, interrupted) = match profile.begin_session().await {
                    Ok(session) => session,
                    Err(error) => {
                        profile.close().await;
                        return Err(error);
                    }
                };
                (profile, None, Some(marker), interrupted)
            };
            let core = match primary.join(profile) {
                Ok(core) => Rc::new(core),
                Err(error) => {
                    if !interrupted && let Some(marker) = marker {
                        marker.finish().await;
                    }
                    return Err(error);
                }
            };
            let mut state = self.0.borrow_mut();
            let Some(s) = &mut state.session else {
                return Ok(());
            };
            s.profiles.push(OpenProfile {
                core: core.clone(),
                marker,
                temp,
            });
            cx.spawn({
                let left = core.clear_left(interrupted);
                async move |_| left.await
            })
            .detach();
            (core, interrupted)
        };
        let result = self
            .mount_window(&core, saved, handle, interrupted, cx)
            .await;
        if result.is_err() && fresh {
            let unused = self.0.borrow_mut().session.as_mut().and_then(|s| {
                let i = s.profiles.iter().position(|p| Rc::ptr_eq(&p.core, &core))?;
                Some(s.profiles.remove(i))
            });
            drop(core);
            if let Some(mut profile) = unused {
                if interrupted {
                    profile.marker.take();
                }
                profile.core.begin_shutdown();
                if !profile
                    .finish(Instant::now() + Duration::from_secs(8))
                    .await
                {
                    eprintln!("Couldn’t finish closing the profile");
                }
            }
        }
        result
    }

    /// Closes all a profile has open before it is removed: its windows, the
    /// private ones that came from them, and the profile itself.
    async fn close_profile(
        &self,
        id: ProfileId,
        origin: Option<&Link>,
        cx: &mut AsyncApp,
    ) -> Result<(), &'static str> {
        const LATER: &str =
            "Zephium was opened with this profile. Quit, open Zephium again, then remove it.";
        let handles = {
            let state = self.0.borrow();
            let Some(s) = &state.session else {
                return Err("Zephium is closing. Nothing was changed.");
            };
            if s.profiles[0].core.profile().id() == id || origin.is_none_or(|o| o.owner == id) {
                return Err(LATER);
            }
            let its = s.windows.iter().filter(|w| w.owner == id);
            its.map(|w| w.handle).collect::<Vec<_>>()
        };
        for handle in handles {
            cx.update(|cx| self.close(handle, cx));
        }
        let (closing, profile) = {
            let mut state = self.0.borrow_mut();
            let Some(s) = &mut state.session else {
                return Err("Zephium is closing. Nothing was changed.");
            };
            let at = s.profiles.iter().position(|p| p.core.profile().id() == id);
            (s.retiring.clone(), at.map(|at| s.profiles.remove(at)))
        };
        let mut clean = true;
        for closing in closing {
            clean &= closing.wait().await;
        }
        if let Some(profile) = profile {
            clean &= profile
                .finish(Instant::now() + Duration::from_secs(8))
                .await;
        }
        if clean {
            Ok(())
        } else {
            Err("The profile didn’t close properly. Quit, open Zephium again, then remove it.")
        }
    }

    async fn mount_window(
        &self,
        core: &CardHost,
        saved: Option<SavedWindow>,
        handle: gpui::WindowHandle<Opening>,
        interrupted: bool,
        cx: &mut AsyncApp,
    ) -> Result<()> {
        let (mut product, writer) = Product::restore(
            core.profile(),
            saved.as_ref().map(|s| s.slot),
            saved.as_ref().map(|s| s.scope),
            saved.as_ref().map(|s| s.camera),
        )
        .await
        .map_err(|_| anyhow::anyhow!("workspace unavailable"))?;
        product.restore = Some(saved.as_ref().and_then(|s| s.front));
        let mut writer = Some(writer);
        let result = handle.update(cx, |_, window, cx| {
            self.mount(core, product, &mut writer, interrupted, window, cx)?;
            if let Some(row) = &saved
                && let Some(s) = self.0.borrow_mut().session.as_mut()
            {
                s.restoring
                    .retain(|v| v.scope.profile != row.scope.profile || v.slot != row.slot);
            }
            if !core.private() {
                self.deliver_pending(cx);
            }
            Ok(())
        });
        if let Some(writer) = writer {
            writer.finish().await;
        }
        result?
    }
    fn deliver_pending(&self, cx: &mut gpui::App) {
        let state = self.0.borrow();
        #[cfg(windows)]
        state.link_ready.notify_one();
        if state.deeds.is_empty() {
            return;
        }
        let link = state
            .session
            .as_ref()
            .and_then(|s| s.windows.iter().rev().find(|v| !v.private))
            .cloned();
        if let Some(link) = link {
            // A launch can arrive while the restored window is still waiting
            // for native receipts. Keep its targets until that window can
            // actually present them, or the quit writer takes ownership.
            #[cfg(windows)]
            if state.shutdown.is_none() && !link.host.borrow().core.ready() {
                return;
            }
            drop(state);
            self.deliver_deeds(&link, cx);
        }
    }

    fn route(&self, event: Event, cx: &mut gpui::App) {
        #[cfg(windows)]
        if matches!(&event, Event::Downloads(..)) {
            self.downloads_changed(cx);
        }
        let state = self.0.borrow();
        #[cfg(windows)]
        if state.shutdown.is_some() {
            return;
        }
        let Some(s) = &state.session else { return };
        #[cfg(windows)]
        if let Event::Pressure(level) = &event {
            // The shared engine outlives the last window in the tray. It
            // must also hear recovery there, or it can never warm a spare.
            let primary = s.profiles[0].core.clone();
            let open = cx.windows();
            let windows = s
                .windows
                .iter()
                .filter(|w| {
                    open.iter().any(|h| h.window_id() == w.handle.window_id())
                        && w.app.read_with(cx, |app, _| app.live).unwrap_or(false)
                })
                .map(|w| w.host.clone())
                .collect::<Vec<_>>();
            drop(state);
            primary.set_memory_pressure(*level);
            Host::pressure(&windows, *level);
            return;
        }
        let item = match &event {
            Event::Page(e) => Host::event_item(e),
            Event::Panel(id) | Event::SignIn(id) => Some(*id),
            _ => None,
        };
        let mut links = Vec::new();
        if let Event::Page(EngineEvent::ContentRulesSettled {
            profile,
            requested,
            settlement,
        }) = &event
        {
            let Some((id, ok)) = s.profiles.iter().find_map(|p| {
                p.core
                    .policy(*profile, *requested, *settlement)
                    .map(|ok| (p.core.profile().id(), ok))
            }) else {
                return;
            };
            if !ok {
                drop(state);
                self.profile_failed(id, cx);
                return;
            }
            links.extend(s.windows.iter().filter(|v| v.profile == id));
            #[cfg(windows)]
            s.release_if_idle();
        } else if let Event::Page(e) = &event
            && let Some(profile) = Host::extension_profile(e)
        {
            let mut matching = s
                .windows
                .iter()
                .rev()
                .filter(|w| !w.private && w.profile == profile);
            if matches!(e, EngineEvent::WebExtensionSettled { .. }) {
                links.extend(matching);
            } else {
                links.extend(
                    matching
                        .clone()
                        .find(|w| w.host.borrow().owns_extension_request(e))
                        .or_else(|| {
                            matching
                                .clone()
                                .find(|w| w.host.borrow().core.active_for_extensions())
                        })
                        .or_else(|| matching.next()),
                );
            }
        } else if let Some(item) = item {
            if let Some(w) = s.windows.iter().find(|w| w.host.borrow().owns_item(item)) {
                links.push(w);
            } else if matches!(event, Event::Panel(_)) {
                s.profiles[0].core.reject_panel();
                return;
            } else {
                // A late event must never run a shortcut in a different window.
                if let Event::Page(event) = event {
                    s.profiles[0].core.reject_unowned(&event);
                }
                return;
            }
        } else {
            match &event {
                Event::Expire
                | Event::Pressure(_)
                | Event::Page(EngineEvent::ProfileProcessExited { .. }) => links.extend(&s.windows),
                Event::Downloads(id, _) => {
                    links.extend(s.windows.iter().rev().find(|w| w.profile == *id))
                }
                Event::Outside(p) => {
                    let mut group = s
                        .windows
                        .iter()
                        .rev()
                        .filter(|w| w.profile == p.scope.profile);
                    if let Some(w) = group
                        .clone()
                        .find(|w| w.host.borrow().scope() == p.scope)
                        .or_else(|| group.next())
                    {
                        links.push(w);
                    }
                }
                Event::ProfileFailed(id)
                | Event::Page(EngineEvent::ProfileRestartRequired { profile: id }) => {
                    let id = *id;
                    drop(state);
                    self.profile_failed(id, cx);
                    return;
                }
                Event::Failed => {
                    zephium_shell::request_quit(cx);
                    return;
                }
                _ => links.extend(s.windows.last()),
            }
        }
        let mut links = links.into_iter().cloned().collect::<Vec<_>>();
        drop(state);
        #[cfg(windows)]
        if matches!(&event, Event::Page(EngineEvent::ContentRulesSettled { .. })) {
            self.deliver_pending(cx);
        }
        let Some(last) = links.pop() else { return };
        for link in links {
            let copy = match &event {
                Event::Expire => Event::Expire,
                Event::Pressure(level) => Event::Pressure(*level),
                Event::Page(e) => Event::Page(e.clone()),
                _ => break,
            };
            link.deliver(copy, cx);
        }
        last.deliver(event, cx);
    }
    fn profile_failed(&self, partition: ProfileId, cx: &mut gpui::App) {
        let (handles, other) = {
            let state = self.0.borrow();
            let Some(s) = &state.session else { return };
            let Some(profile) = s.profiles.iter().find(|p| p.core.fail_partition(partition)) else {
                return;
            };
            let id = profile.core.profile().id();
            let handles = s
                .windows
                .iter()
                .filter(|w| w.profile == id)
                .map(|w| w.handle)
                .collect::<Vec<_>>();
            (
                handles,
                s.windows.iter().rev().find(|w| w.profile != id).cloned(),
            )
        };
        // A pending open has its own refusal path and remembers the requester.
        if handles.is_empty() {
            return;
        }
        let Some(other) = other else {
            zephium_shell::request_quit(cx);
            return;
        };
        for handle in handles {
            self.close(handle, cx);
        }
        let _ = other.app.update(cx, |app, cx| {
            app.shell.update(cx, |shell, cx| {
                shell.window_failed(
                    "A window closed because its page protection stopped working.",
                    cx,
                )
            })
        });
    }

    fn pdf_edits(
        &self,
        only: Option<AnyWindowHandle>,
        cx: &gpui::App,
    ) -> Vec<(Link, zephium_core::ids::CardId, u64)> {
        if !zephium_host::documents::PdfInput::any_edited() {
            return vec![];
        }
        let state = self.0.borrow();
        let Some(session) = state.session.as_ref() else {
            return vec![];
        };
        let mut edits = vec![];
        for link in session
            .windows
            .iter()
            .rev()
            .filter(|l| only.is_none_or(|id| l.handle == id))
        {
            if let Ok(pages) = link
                .app
                .read_with(cx, |app, cx| app.shell.read(cx).edited_pdfs())
            {
                edits.extend(
                    pages
                        .into_iter()
                        .map(|(card, rev)| (link.clone(), card, rev)),
                );
            }
        }
        edits
    }

    async fn confirm_pdfs(&self, only: Option<AnyWindowHandle>, cx: &mut AsyncApp) -> bool {
        let edits = cx.update(|cx| self.pdf_edits(only, cx));
        if edits.is_empty() {
            return true;
        }
        for (link, id, rev) in &edits {
            let Ok(Some(choice)) = link.handle.update(cx, |_, w, cx| {
                front(w, cx);
                link.app
                    .update(cx, |app, cx| {
                        app.shell.update(cx, |s, cx| s.ask_pdf(*id, *rev, w, cx))
                    })
                    .ok()
                    .flatten()
            }) else {
                return false;
            };
            if choice.await != Ok(true) {
                return false;
            }
        }
        cx.update(|cx| {
            self.pdf_edits(only, cx)
                .iter()
                .all(|(_, _, r)| edits.iter().any(|(_, _, old)| r == old))
        })
    }

    pub(super) fn request_close(&self, id: AnyWindowHandle, cx: &mut gpui::App) -> bool {
        #[cfg(windows)]
        if self.0.borrow().shutdown.is_some() || self.leave_question(Some(id), cx) {
            return false;
        }
        let owner = self.clone();
        let ask = !self.pdf_edits(Some(id), cx).is_empty();
        #[cfg(windows)]
        let ask = ask
            && self
                .0
                .borrow()
                .session
                .as_ref()
                .is_some_and(|session| !session.quits_on_close(cx));
        if !ask {
            self.close(id, cx);
            return true;
        }
        // Release the native close callback before opening the edited page.
        cx.spawn(async move |cx| {
            if !owner.confirm_pdfs(Some(id), cx).await {
                return;
            }
            #[cfg(target_os = "macos")]
            let _ = id.update(cx, |_, window, _| {
                zephium_host::extensions::extension_window(window, false);
                host::platform::hide_on_close(window);
            });
            cx.update(|cx| owner.close(id, cx));
        })
        .detach();
        false
    }

    fn close(&self, id: AnyWindowHandle, cx: &mut gpui::App) {
        let mut state = self.0.borrow_mut();
        #[cfg(windows)]
        state.link_ready.notify_one();
        let Some(s) = state.session.as_mut() else {
            return;
        };
        let Some(i) = s.windows.iter().position(|w| w.handle == id) else {
            if let Some(opening) = id.downcast::<Opening>() {
                #[cfg(windows)]
                if zephium_host::cards::ViewConstruction::current().busy() {
                    cx.spawn(async move |cx| {
                        if wait_for_views(cx).await {
                            let _ = opening.update(cx, |_, window, _| window.remove_window());
                        }
                    })
                    .detach();
                    return;
                }
                let _ = opening.update(cx, |_, window, _| window.remove_window());
            }
            return;
        };
        #[cfg(windows)]
        if !s.check
            && s.ready.is_none()
            && s.windows.len() == 1
            && s.running_downloads().is_none_or(|rows| !rows.is_empty())
        {
            let app = s.windows[i].app.clone();
            drop(state);
            let _ = app.update(cx, |app, cx| {
                app.shell.update(cx, |shell, cx| shell.window_failed(
                    "Zephium couldn’t run in the background. Keep this window open until downloads finish.", cx));
            });
            return;
        }
        #[cfg(windows)]
        let quit = s.quits_on_close(cx);
        #[cfg(not(windows))]
        let quit = s.check && s.windows.len() == 1;
        if quit {
            zephium_shell::request_quit(cx);
            return;
        }
        #[cfg(windows)]
        if s.windows[i].private {
            s.watch_private_close(Some(s.windows[i].profile), cx);
        }
        let link = s.windows.remove(i);
        #[cfg(windows)]
        if s.windows.is_empty()
            && let Some(ready) = &mut s.ready
        {
            ready.last = Some(link.frame.clone());
            // Never leave the engine with a destroyed (and reusable) HWND.
            if !s.profiles[0].core.parent(ready) {
                s.windows.insert(i, link);
                if s.running_downloads().is_some_and(|rows| rows.is_empty()) {
                    zephium_shell::request_quit(cx);
                }
                return;
            }
        }
        // The last clipboard change can predate the final activation callback.
        if link.private
            && let Some(clips) = zephium_shell::clips::Clips::of(cx)
        {
            clips.private_window(cx);
        }
        if let Some(next) = s.windows.last() {
            let _ = next
                .handle
                .update(cx, |_, window, _| s.profiles[0].core.parent(window));
        }
        let private = if link.private {
            s.profiles
                .iter()
                .position(|p| p.core.profile().id() == link.profile)
                .map(|i| s.profiles.remove(i))
        } else {
            None
        };
        #[cfg(windows)]
        let running = s.running_downloads();
        #[cfg(windows)]
        if !link.private
            && !s.windows.iter().any(|w| w.profile == link.profile)
            && let Some(ready) = &mut s.ready
        {
            let mut ids = link
                .app
                .read_with(cx, |app, cx| app.shell.read(cx).download_notices())
                .unwrap_or_default();
            for (_, id) in running
                .iter()
                .flatten()
                .filter(|(owner, _)| *owner == link.profile)
            {
                let id = id.to_string();
                if !ids.contains(&id) {
                    ids.push(id);
                }
            }
            if !ids.is_empty() {
                ready.notices.insert(link.profile, ids);
            }
        }
        link.host
            .borrow_mut()
            .final_positions(Instant::now() + POSITION_WAIT);
        let (writer, saved, save) = link.save(cx, Some(s.rescues.clone()));
        #[cfg(windows)]
        let reopen_downloads = s
            .ready
            .as_ref()
            .is_some_and(|ready| ready.notices.contains_key(&link.profile));
        #[cfg(not(windows))]
        let reopen_downloads = false;
        if s.windows.is_empty()
            && (link.profile == s.profiles[0].core.profile().id() || reopen_downloads)
        {
            s.last_closed = saved;
        }
        // Keep the shared store owner and any named owner still serving
        // private windows. A window being opened also holds its owner's Rc.
        let named = s
            .profiles
            .iter()
            .enumerate()
            .skip(1)
            .find(|(_, p)| {
                p.core.profile().id() == link.owner
                    && Rc::strong_count(&p.core) == 1
                    && !s.windows.iter().any(|w| w.owner == link.owner)
            })
            .map(|(i, _)| i);
        #[cfg(windows)]
        let named = named.filter(|_| {
            if running
                .as_ref()
                .is_none_or(|rows| rows.iter().any(|(id, _)| *id == link.owner))
                && let Some(ready) = &mut s.ready
            {
                ready.retained.insert(link.owner);
                return false;
            }
            true
        });
        let named = named.map(|i| s.profiles.remove(i));
        let prior = if named.is_some() {
            s.retiring.clone()
        } else {
            Vec::new()
        };
        s.saves.retain(|save| save.0.peek().is_none());
        s.saves.push(save.clone());
        let was_private = link.private;
        let drain = link.finish(writer, s.missed_positions.clone());

        let closing = Closing::new(async move {
            let saved = save.wait().await;
            let mut clean = drain.await && saved;
            for profile in private.into_iter().chain(named) {
                // Only the named owner depends on the earlier closes.
                // Start private erasure without waiting for unrelated windows.
                if !profile.core.private() {
                    for closing in &prior {
                        clean &= closing.wait().await;
                    }
                }
                profile.core.begin_shutdown();
                clean &= profile
                    .finish(Instant::now() + Duration::from_secs(8))
                    .await;
            }
            clean
        });
        s.retiring.push(closing.clone());
        #[cfg(windows)]
        if s.windows.is_empty() {
            let desktop = self.clone();
            cx.defer(move |cx| desktop.show_if_empty(cx));
        }
        let owner = self.clone();
        cx.spawn(async move |cx| {
            let clean = closing.wait().await;
            let (unsaved, stopping) = {
                let mut state = owner.0.borrow_mut();
                // Quit owns the remaining rescues and their hidden clipboard windows.
                let Some(s) = state.session.as_mut() else {
                    return;
                };
                s.clean &= clean;
                s.retiring.retain(|v| !v.0.ptr_eq(&closing.0));
                #[cfg(windows)]
                s.release_if_idle();
                let unsaved = std::mem::take(&mut *s.rescues.borrow_mut());
                (unsaved, s.stopping.clone())
            };
            #[cfg(windows)]
            cx.update(|cx| owner.downloads_changed(cx));
            if was_private && !clean {
                let message = "The private window didn’t close cleanly. Some data may remain.";
                let target = owner
                    .0
                    .borrow()
                    .session
                    .as_ref()
                    .and_then(|s| s.windows.last()?.app.upgrade());
                if let Some(target) = target {
                    target.update(cx, |app, cx| {
                        app.shell
                            .update(cx, |shell, cx| shell.window_failed(message, cx));
                    });
                } else if let Some(s) = &mut owner.0.borrow_mut().session {
                    // The launcher can outlive every window.
                    s.cleanup_notice = Some(message);
                }
            }
            Rescue::offer_all(unsaved, &stopping);
            #[cfg(windows)]
            if !wait_for_views(cx).await {
                return;
            }
            let _ = id.update(cx, |_, w, _| w.remove_window());
        })
        .detach();
    }

    #[cfg(windows)]
    fn leave_question(&self, only: Option<AnyWindowHandle>, cx: &mut gpui::App) -> bool {
        let waiting = self.0.borrow().session.as_ref().and_then(|session| {
            session.windows.iter().rev().find_map(|link| {
                (only.is_none_or(|id| id == link.handle)
                    && link
                        .app
                        .read_with(cx, |app, cx| app.shell.read(cx).leave_question_open())
                        .unwrap_or(false))
                .then_some(link.handle)
            })
        });
        let Some(window) = waiting else { return false };
        // A close callback still holds its own window. Release it before activation.
        cx.defer(move |cx| {
            let _ = window.update(cx, |_, window, cx| {
                front(window, cx);
            });
        });
        true
    }

    #[cfg(windows)]
    fn install_quit(
        &self,
        cx: &mut gpui::App,
        blocked: impl Fn(&Desktop, &mut gpui::App) -> bool + 'static,
        hide: impl Fn(AnyWindowHandle, &mut AsyncApp) + Clone + 'static,
    ) {
        let owner = self.clone();
        let confirmed = Rc::new(std::cell::Cell::new(false));
        cx.on_action(move |_: &zephium_shell::actions::Quit, cx| {
            if owner.0.borrow().shutdown.is_some() || blocked(&owner, cx) {
                return;
            }
            if !confirmed.replace(false) && !owner.pdf_edits(None, cx).is_empty() {
                let confirmed = confirmed.clone();
                let owner = owner.clone();
                cx.spawn(async move |cx| {
                    if owner.confirm_pdfs(None, cx).await {
                        confirmed.set(true);
                        cx.update(zephium_shell::request_quit);
                    }
                })
                .detach();
                return;
            }
            if let Some(session) = &owner.0.borrow().session {
                session.watch_private_close(None, cx);
            }
            let (deadline, _) = owner.begin_shutdown();
            if let Some(session) = &owner.0.borrow().session {
                session.ask_positions();
                for link in &session.windows {
                    // SW_HIDE would otherwise abandon starting surfaces via
                    // the visibility observer while their constructors pump.
                    let _ = link.app.update(cx, |app, _| app.live = false);
                }
            }
            let owner = owner.clone();
            let hide = hide.clone();
            // ShowWindow can synchronously re-enter the app. Run outside its
            // borrow, before the first await, with native parents still alive.
            cx.spawn(async move |cx| {
                for window in cx.update(|cx| cx.windows()) {
                    hide(window, cx);
                }
                #[cfg(all(debug_assertions, feature = "check-app"))]
                if flags().any(|a| a == "--check-app")
                    && std::env::var("ZEPHIUM_CHECK_REOPEN").as_deref() == Ok("first")
                {
                    println!("PASS quit hidden");
                    if tokio::time::timeout(
                        Duration::from_secs(4),
                        zephium_host::launch::CHECK_WAITING.notified(),
                    )
                    .await
                    .is_ok()
                    {
                        println!("PASS launch waiting");
                    } else {
                        println!("FAIL launch did not reach closing owner");
                    }
                }
                // Reserve half the shared work budget for saving and teardown.
                let settled = wait_until_idle(cx, deadline - SHUTDOWN_WORK / 2).await;
                if let Some(closing) = cx.update(|cx| owner.drain(cx, settled)) {
                    closing.exit().await;
                    cx.update(|cx| cx.quit());
                }
            })
            .detach();
        });
    }

    fn begin_shutdown(&self) -> (Instant, ShutdownProgress) {
        let mut state = self.0.borrow_mut();
        #[cfg(windows)]
        if let Some(started) = &state.shutdown {
            return started.clone();
        }
        let deadline = Instant::now() + SHUTDOWN_WORK;
        let progress = ShutdownProgress::watch();
        #[cfg(windows)]
        {
            state.shutdown = Some((deadline, progress.clone()));
            if let Some(ready) = state.session.as_ref().and_then(|s| s.ready.as_ref()) {
                ready.hide();
            }
            // Close admission before SW_HIDE can pump a second launch.
            // Even a peer already past READY will get CLOSING on send.
            state.requests.close();
        }
        zephium_host::cards::ViewConstruction::current().stop();
        if state.session.is_some() {
            Self::watch_shutdown(deadline, &progress);
        }
        state.opening.take();
        #[cfg(not(windows))]
        state.requests.close();
        (deadline, progress)
    }

    fn watch_shutdown(deadline: Instant, progress: &ShutdownProgress) {
        let watch = progress.clone();
        std::thread::spawn(move || {
            watch.wait_for_timeout(deadline);
            // All shutdown work has finished. The person owns the last copy.
            if matches!(watch.steps(), Some((ShutdownStep::Recovery, _))) {
                return;
            }
            zephium_host::diagnostics::shutdown_timing(&watch, false, show_shutdown_timing());
            match watch.steps() {
                Some((step, Some(first))) => eprintln!(
                    "Browser shutdown timed out during {} (first failure in {})",
                    step.label(),
                    first.label()
                ),
                Some((step, None)) => {
                    eprintln!("Browser shutdown timed out during {}", step.label())
                }
                None => eprintln!("Browser shutdown timed out"),
            }
            std::process::exit(1)
        });
    }

    fn save_before_stop(&self, cx: &mut gpui::App, deadline: Instant) -> Closing {
        zephium_shell::Shell::clear_copied_password(cx);
        if let Some(closing) = self.0.borrow().closing.clone() {
            return closing;
        }
        self.begin_shutdown();
        self.collect_pending(cx);
        let written = self.finish_launcher(cx);
        let mut state = self.0.borrow_mut();
        let pending = std::mem::take(&mut state.pending);
        let Some(session) = state.session.as_mut() else {
            return Closing::new(std::future::ready(false));
        };
        let mut saves = session.saves.clone();
        saves.extend(written);
        let mut rows = Vec::new();
        for link in session.windows.iter().filter(|link| !link.private) {
            let (writer, row, save) = link.save(cx, None);
            rows.extend(row);
            // Release each slot before save_links restores a writer for it.
            saves.push(Closing::new(async move {
                let saved = save.wait().await;
                match writer {
                    Some(writer) => writer.finish().await && saved,
                    None => false,
                }
            }));
        }
        let progress = ShutdownProgress::default();
        let record = session.save_layout(rows, pending, deadline, progress.clone(), false);
        #[cfg(target_os = "macos")]
        cx.hide();
        let closing = Closing::new(Closing::after_saves(saves, record, progress, |saved, _| {
            std::future::ready(saved)
        }));
        state.closing = Some(closing.clone());
        closing
    }

    fn collect_pending(&self, cx: &mut gpui::App) {
        {
            let mut state = self.0.borrow_mut();
            while let Ok(request) = state.requests.try_recv() {
                state.collect_links(request);
            }
        }
        self.deliver_pending(cx);
    }

    #[cfg(not(windows))]
    fn quit(&self, cx: &mut gpui::App) -> Option<Closing> {
        self.drain(cx, true)
    }

    fn drain(&self, cx: &mut gpui::App, settled: bool) -> Option<Closing> {
        zephium_shell::Shell::clear_copied_password(cx);
        if let Some(closing) = self.0.borrow().closing.clone() {
            return Some(closing);
        }
        let (deadline, progress) = self.begin_shutdown();
        #[cfg(all(debug_assertions, feature = "check-app"))]
        if zephium_shell::check::windows::asked() {
            println!("DRAIN");
        }
        self.collect_pending(cx);
        let written = self.finish_launcher(cx);
        let mut state = self.0.borrow_mut();
        let mut session = state.session.take()?;
        #[cfg(not(windows))]
        session.ask_positions();
        session.saves.extend(written);
        session.clean &= progress.check(settled);
        let pending = std::mem::take(&mut state.pending);
        for p in &session.profiles {
            p.core.begin_shutdown();
        }
        #[cfg(windows)]
        zephium_host::cards::stop_previews();
        let mut saved = Vec::new();
        let mut private = Vec::new();
        for link in session.windows.drain(..) {
            let (writer, row, save) = link.save(cx, Some(session.rescues.clone()));
            if let Some(row) = row {
                saved.push(row)
            }
            let retiring = if link.private {
                session
                    .profiles
                    .iter()
                    .position(|p| p.core.private() && p.core.profile().id() == link.profile)
                    .map(|index| session.profiles.remove(index))
            } else {
                None
            };
            let finish = link.finish(writer, session.missed_positions.clone());
            if let Some(profile) = retiring {
                // Both partitions have their own close clock. A slow normal
                // writer or another private window must not consume it.
                private.push(Closing::new(async move {
                    let mut clean = save.wait().await;
                    clean &= finish.await;
                    clean &= profile.finish(deadline).await;
                    clean
                }));
            } else {
                session.saves.push(save);
                session.retiring.push(Closing::new(finish));
            }
        }
        let record = session.save_layout(saved, pending, deadline, progress.clone(), true);
        // Sign-out can arrive during an ordinary Quit. Share the actual writes
        // with that observer, without handing it the engine teardown future.
        #[cfg(windows)]
        let record = {
            let record = Closing::new(async move { record.await.unwrap_or(false) });
            let write = record.clone();
            let saves = session.saves.clone();
            state.saving = Some(Closing::new(async move {
                let clean = Closing::drain_all(saves).await;
                write.wait().await && clean
            }));
            async move { Ok(record.wait().await) }
        };
        #[cfg(target_os = "macos")]
        cx.hide();
        let closing = Closing::new(session.shutdown(private, record, deadline, progress));
        state.closing = Some(closing.clone());
        Some(closing)
    }
}
#[cfg(windows)]
async fn wait_for_views(cx: &AsyncApp) -> bool {
    wait_until_idle(cx, Instant::now() + SHUTDOWN_WORK).await
}

#[cfg(windows)]
async fn wait_until_idle(cx: &AsyncApp, deadline: Instant) -> bool {
    let views = zephium_host::cards::ViewConstruction::current();
    while views.busy() {
        if Instant::now() >= deadline {
            eprintln!("Window close timed out during view construction");
            return false;
        }
        cx.background_executor()
            .timer(Duration::from_millis(10))
            .await;
    }
    true
}

impl Link {
    fn saved_window(&self, shell: &Shell) -> SavedWindow {
        let (slot, scope, camera, front) = shell.window_state();
        SavedWindow {
            slot,
            scope,
            camera,
            front,
            frame: self.frame.bounds,
            screen: self.frame.screen.clone(),
            maximized: self.frame.maximized,
        }
    }

    fn deliver(&self, event: Event, cx: &mut gpui::App) {
        let _ = self.handle.update(cx, |_, window, cx| {
            let _ = self.app.update(cx, |app, cx| app.event(event, window, cx));
        });
    }
    fn save(
        &self,
        cx: &mut gpui::App,
        rescues: Option<Rescues>,
    ) -> (Option<Writer>, Option<WindowRecord>, Closing) {
        let (writer, saved, note, pages) = self
            .app
            .update(cx, |app, cx| {
                #[cfg(windows)]
                if app.live {
                    (app.hide)();
                }
                app.live = false;
                app.host.borrow_mut().set_active(false);
                app.host.borrow_mut().seal_pages();
                let (saved, note, pages) = app.shell.update(cx, |shell, cx| {
                    shell.save_before_quit(cx);
                    let note = shell.finish_note();
                    let pages = shell.seal_pages(cx);
                    let saved = (!self.private).then(|| self.saved_window(shell));
                    #[cfg(all(debug_assertions, feature = "check-app"))]
                    if let Some(SavedWindow { slot, camera, .. }) = &saved
                        && zephium_shell::check::windows::asked()
                    {
                        println!("SEEN view saved slot={slot} zoom={}", camera.zoom_milli);
                    }
                    let saved = saved.map(|row| Rc::new(RefCell::new(row)));
                    (saved, note, pages)
                });
                (app.writer.take(), saved, note, Some(pages))
            })
            .unwrap_or_default();
        #[cfg(windows)]
        let window = self.hwnd;
        let save = writer.as_ref().map(Writer::save_before_close);
        // Private drafts must never outlive their window in the copy queue.
        let rescues = rescues.filter(|_| !self.private);
        let record = saved.clone();
        let closing = Closing::new(async move {
            let (result, failed, opened) = futures_util::join!(
                async {
                    match save {
                        Some(save) => Some(save.await),
                        None => None,
                    }
                },
                async {
                    match note {
                        Some(note) => note.await,
                        None => None,
                    }
                },
                async {
                    match pages {
                        Some(pages) => pages.await,
                        None => Ok(None),
                    }
                }
            );
            if let (Ok(Some((scope, id))), Some(row)) = (&opened, record) {
                let mut row = row.borrow_mut();
                row.scope = *scope;
                row.front = Some(*id);
            }
            let clean =
                result.as_ref().is_some_and(|r| r.clean) && failed.is_none() && opened.is_ok();
            if let Some(rescues) = rescues {
                for text in result.into_iter().flat_map(|r| r.unsaved).chain(failed) {
                    rescues.borrow_mut().push(Rescue {
                        #[cfg(windows)]
                        window,
                        text,
                    });
                }
            }
            clean
        });
        (writer, saved, closing)
    }
    async fn finish(self, writer: Option<Writer>, missed: MissedPositions) -> bool {
        let reads = self.host.borrow_mut().finish_positions();
        missed.drain(reads, self.close_and_finish(writer)).await
    }

    async fn close_and_finish(self, writer: Option<Writer>) -> bool {
        #[cfg(all(windows, debug_assertions, feature = "check-app"))]
        if self.private && zephium_page_surface::erasure_check::suspend() {
            // Let the final position read finish before freezing the browser.
            // The parent sets TMP to world.folder. Report acknowledgement even
            // if a native callback blocks the foreground executor immediately.
            let suspended = tokio::task::spawn_blocking(|| {
                let Some(folder) = std::env::var_os("TMP") else {
                    return false;
                };
                let ready = std::path::PathBuf::from(folder).join("erasure-suspended");
                println!("ERASE suspend");
                let start = Instant::now();
                while !ready.is_file() {
                    if start.elapsed() >= Duration::from_secs(3) {
                        return false;
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
                zephium_page_surface::erasure_check::step("suspension wait returned");
                true
            })
            .await;
            if !matches!(suspended, Ok(true)) {
                println!("FAIL private suspension");
            }
        }
        self.host.borrow_mut().close_all();
        #[cfg(all(windows, debug_assertions, feature = "check-app"))]
        if self.private {
            zephium_page_surface::erasure_check::step("close queued");
        }
        match writer {
            Some(w) => w.finish().await,
            None => false,
        }
    }
}

impl OpenProfile {
    async fn finish(self, deadline: Instant) -> bool {
        self.finish_with_progress(deadline, &ShutdownProgress::default())
            .await
    }

    async fn finish_with_progress(self, deadline: Instant, progress: &ShutdownProgress) -> bool {
        progress.enter(ShutdownStep::Jobs);
        let Ok(core) = Rc::try_unwrap(self.core) else {
            return progress.check(false);
        };
        core.clear_on_quit(deadline).await;
        let mut clean = progress.check(matches!(
            core.shutdown_with_progress(deadline, progress.clone())
                .await,
            ShutdownOutcome::Clean
        ));
        if clean && let Some(marker) = self.marker {
            progress.enter(ShutdownStep::Marker);
            clean = progress.check(marker.finish().await);
        }
        if let Some(temp) = self.temp {
            progress.enter(ShutdownStep::Temporary);
            clean &= matches!(
                tokio::task::spawn_blocking(move || temp.close()).await,
                Ok(Ok(()))
            );
        }
        progress.check(clean)
    }
}

const PRIVATE_SAVE: Duration = Duration::from_secs(2);

type Fallback = std::sync::Mutex<Option<futures_util::future::BoxFuture<'static, bool>>>;

struct SaveRequest {
    reply: std::sync::mpsc::Sender<bool>,
    deadline: Instant,
    claimed: Arc<AtomicBool>,
}

struct PrivateStop {
    once: std::sync::Once,
    stopping: Arc<AtomicBool>,
    save: async_channel::Sender<SaveRequest>,
    #[cfg(windows)]
    runtime: tokio::runtime::Handle,
    #[cfg(windows)]
    layout_claimed: Arc<AtomicBool>,
}

impl PrivateStop {
    fn stop(&self, fallback: Option<&Fallback>) {
        self.stopping.store(true, Ordering::Release);
        save_then_stop(
            &self.once,
            |reply, deadline| {
                #[cfg(all(windows, debug_assertions, feature = "check-app"))]
                {
                    use zephium_page_surface::erasure_check::{fault, step, Fault};
                    step("save asked");
                    match fault() {
                        Some(Fault::SaveHangs) => {
                            println!("PASS private save stalled");
                            return true;
                        }
                        Some(Fault::SaveFails) => {
                            println!("PASS private save failed");
                            let _ = reply.send(false);
                            return true;
                        }
                        _ => {}
                    }
                }
                self.request_save(reply, deadline, fallback)
            },
            PRIVATE_SAVE,
            || {
                #[cfg(all(windows, debug_assertions, feature = "check-app"))]
                if zephium_page_surface::erasure_check::fault().is_some() {
                    println!("PASS private watchdog stop");
                    zephium_page_surface::erasure_check::step("stop");
                }
                #[cfg(windows)]
                host::platform::stop_after_private_timeout();
                #[cfg(not(windows))]
                {
                    unsafe extern "C" {
                        fn _exit(status: i32) -> !;
                    }
                    // SAFETY: terminal stop, without crash reporting or exit handlers.
                    unsafe { _exit(1) }
                }
            },
        );
    }

    fn request_save(
        &self,
        reply: std::sync::mpsc::Sender<bool>,
        deadline: Instant,
        fallback: Option<&Fallback>,
    ) -> bool {
        let claimed = Arc::new(AtomicBool::new(false));
        let sent = self
            .save
            .try_send(SaveRequest {
                reply: reply.clone(),
                deadline,
                claimed: claimed.clone(),
            })
            .is_ok();
        #[cfg(not(windows))]
        let _ = fallback;
        #[cfg(windows)]
        if let Some(save) = fallback.and_then(|slot| slot.lock().ok()?.take()) {
            // Give the live desktop first choice so it can also collect drafts
            // and pending launches. Only one path may drain the writers.
            self.runtime.spawn(async move {
                if sent {
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
                if !claimed.swap(true, Ordering::AcqRel) {
                    let saved = tokio::time::timeout_at(deadline.into(), save)
                        .await
                        .unwrap_or(false);
                    let _ = reply.send(saved);
                }
            });
            return true;
        }
        sent
    }
}

fn save_then_stop(
    once: &std::sync::Once,
    request: impl FnOnce(std::sync::mpsc::Sender<bool>, Instant) -> bool,
    bound: Duration,
    stop: impl FnOnce(),
) {
    once.call_once(|| {
        let deadline = Instant::now() + bound;
        let (reply, result) = std::sync::mpsc::channel();
        // Keep the channel open even if the selected executor drops the job.
        if request(reply.clone(), deadline) {
            let saved = result.recv_timeout(deadline.saturating_duration_since(Instant::now()));
            #[cfg(all(windows, debug_assertions, feature = "check-app"))]
            if matches!(saved, Ok(true)) && zephium_page_surface::erasure_check::fault().is_some() {
                println!("PASS private final save");
            }
            #[cfg(not(all(windows, debug_assertions, feature = "check-app")))]
            let _ = saved;
        }
        stop();
    });
}

#[cfg(windows)]
#[test]
fn blocked_ui_leaves_the_save_to_the_writer_and_cannot_repeat_it_later() {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_time()
        .build()
        .unwrap();
    let (save, ui) = async_channel::bounded(1);
    let stop = PrivateStop {
        once: std::sync::Once::new(),
        stopping: Default::default(),
        save,
        runtime: runtime.handle().clone(),
        layout_claimed: Default::default(),
    };
    let owner = std::thread::current().id();
    let fallback = std::sync::Mutex::new(Some(
        async move { std::thread::current().id() != owner }.boxed(),
    ));
    let (reply, result) = std::sync::mpsc::channel();
    assert!(stop.request_save(reply, Instant::now() + PRIVATE_SAVE, Some(&fallback)));
    // No UI turn until the writer has replied.
    assert!(result.recv_timeout(PRIVATE_SAVE).unwrap());
    assert!(ui.try_recv().unwrap().claimed.swap(true, Ordering::AcqRel));
}

#[cfg(windows)]
#[test]
fn blocked_ui_and_stalled_writer_do_not_extend_the_watchdog_deadline() {
    let (send, ui) = async_channel::bounded(1);
    let (stopped, result) = std::sync::mpsc::channel();
    let watchdog = std::thread::spawn(move || {
        let bound = Duration::from_millis(30);
        let start = Instant::now();
        save_then_stop(
            &std::sync::Once::new(),
            |reply, _| send.try_send(reply).is_ok(),
            bound,
            || stopped.send(start.elapsed()).unwrap(),
        );
    });
    assert!(result.recv_timeout(PRIVATE_SAVE).unwrap() >= Duration::from_millis(30));
    watchdog.join().unwrap();
    assert!(ui.try_recv().unwrap().send(true).is_err());
}

#[test]
fn erasure_stops_once_after_a_save_even_if_it_fails_or_never_replies() {
    for outcome in [Some(true), Some(false), None] {
        let once = std::sync::Once::new();
        let events = RefCell::new(Vec::new());
        let mut stalled = None;
        for _ in 0..2 {
            save_then_stop(
                &once,
                |reply, _| {
                    events.borrow_mut().push("save");
                    if let Some(saved) = outcome {
                        reply.send(saved).unwrap();
                    } else {
                        stalled = Some(reply);
                    }
                    true
                },
                Duration::ZERO,
                || events.borrow_mut().push("stop"),
            );
        }
        assert_eq!(*events.borrow(), ["save", "stop"]);
        if let Some(late) = stalled {
            assert!(late.send(true).is_err());
        }
    }
}

async fn save_pending(profile: &Profile, pending: Vec<Target>, rows: &mut [SavedWindow]) -> bool {
    let Ok((mut product, writer)) = Product::restore(profile, Some(0), None, None).await else {
        return false;
    };
    let accepted = pending
        .into_iter()
        .map(|target| {
            product
                .link
                .ask(zephium_host::contract::Ask::External(target))
        })
        .collect();
    let (saved, front) = tokio::join!(
        writer.save_before_close(),
        product.link.finish_open(accepted, Default::default()),
    );
    let finished = writer.finish().await;
    if let Ok(Some((scope, id))) = front
        && let Some(row) = rows
            .iter_mut()
            .find(|r| r.scope.profile == scope.profile && r.slot == 0)
    {
        row.scope = scope;
        row.front = Some(id);
    }
    saved.clean && finished && front.is_ok()
}

// A blocked writer must not consume the layout's entire two-second budget.
// Only the live path can collect newer edits or replay pending links.
#[cfg(any(windows, test))]
async fn fallback_save(
    claimed: Arc<AtomicBool>,
    edits: impl Future<Output = bool>,
    layout: impl Future<Output = bool>,
) -> bool {
    let (saved, recorded) = futures_util::join!(edits, async {
        if claimed.swap(true, Ordering::AcqRel) {
            // A losing claim is not a save reply. Give the live owner the
            // remaining time before the watchdog's hard stop.
            return std::future::pending().await;
        }
        layout.await
    });
    saved && recorded
}

#[tokio::test]
async fn private_stop_saves_layout_despite_a_stalled_writer_and_never_overwrites_a_live_save() {
    for busy in [false, true] {
        let written = std::cell::Cell::new(false);
        let save = fallback_save(
            Arc::new(AtomicBool::new(busy)),
            async {
                if !busy {
                    std::future::pending::<()>().await;
                }
                true
            },
            async {
                written.set(true);
                true
            },
        );
        assert!(save.now_or_never().is_none());
        assert_eq!(written.get(), !busy);
    }
}

const POSITION_WAIT: Duration = Duration::from_secs(1);

#[derive(Clone, Default)]
struct MissedPositions(Rc<std::cell::Cell<usize>>);

impl MissedPositions {
    async fn drain(
        &self,
        reads: impl Future<Output = usize>,
        close: impl Future<Output = bool>,
    ) -> bool {
        let missed = reads.await;
        self.0.set(self.0.get().saturating_add(missed));
        close.await
    }
}

impl Session {
    fn ask_positions(&self) {
        let until = Instant::now() + POSITION_WAIT;
        for link in &self.windows {
            link.host.borrow_mut().final_positions(until);
        }
    }

    #[cfg(windows)]
    fn watch_private_close(&self, only: Option<ProfileId>, cx: &gpui::App) {
        let mut private = self
            .profiles
            .iter()
            .filter(|p| p.core.private() && only.is_none_or(|id| id == p.core.profile().id()))
            .peekable();
        if private.peek().is_none() {
            return;
        }
        // Capture without draining, sealing or hiding any normal window.
        // Nothing here polls a writer until the timeout actually fires.
        let mut rows = Vec::new();
        let mut saves = Vec::new();
        let mut complete = true;
        for link in self.windows.iter().filter(|link| !link.private) {
            let snapshot = link.app.read_with(cx, |app, cx| {
                let writer = app.writer.as_ref()?;
                let row = link.saved_window(app.shell.read(cx));
                Some((row, writer.save_before_close()))
            });
            if let Ok(Some((row, save))) = snapshot {
                rows.push(row);
                saves.push(save);
            } else {
                complete = false;
            }
        }
        for row in &self.restoring {
            if rows.len() < 32
                && !rows
                    .iter()
                    .any(|r| r.scope.profile == row.scope.profile && r.slot == row.slot)
            {
                rows.push(row.clone());
            }
        }
        let record = self.profiles[0].core.profile().window_save(rows);
        let layout_claimed = self.private_stop.layout_claimed.clone();
        let fallback = fallback_save(
            layout_claimed,
            async move {
                futures_util::future::join_all(saves)
                    .await
                    .iter()
                    .all(|edit| edit.clean)
            },
            async move { complete && record().await.unwrap_or(false) },
        );
        let fallback = std::sync::Mutex::new(Some(fallback.boxed()));
        let stop = self.private_stop.clone();
        let stop: Arc<dyn Fn() + Send + Sync> = Arc::new(move || stop.stop(Some(&fallback)));
        for profile in private {
            profile.core.watch_private_close(stop.clone());
        }
    }

    fn save_layout(
        &mut self,
        mut saved: Vec<WindowRecord>,
        pending: std::collections::VecDeque<links::Delivery>,
        deadline: Instant,
        recording: ShutdownProgress,
        wait_for_pages: bool,
    ) -> impl Future<Output = std::result::Result<bool, tokio::task::JoinError>> + use<> {
        #[cfg(windows)]
        if saved.is_empty() && self.ready.is_some() {
            saved.extend(self.last_closed.take());
        }
        // A quit during startup must keep the windows still waiting their turn.
        for row in self.restoring.drain(..) {
            if saved.len() < 32
                && !saved.iter().any(|w| {
                    let w = w.borrow();
                    w.scope.profile == row.scope.profile && w.slot == row.slot
                })
            {
                saved.push(Rc::new(RefCell::new(row)));
            }
        }
        let primary = self.profiles[0].core.clone();
        let cores = self.profiles.iter().map(|p| p.core.clone()).collect();
        let previous = (!pending.is_empty()).then(|| {
            if wait_for_pages || !cfg!(windows) {
                self.retiring.clone()
            } else {
                Vec::new()
            }
        });
        #[cfg(windows)]
        let layout_claimed = self.private_stop.layout_claimed.clone();
        async move {
            let mut rows: Vec<_> = saved.into_iter().map(|row| row.borrow().clone()).collect();
            let mut clean = true;
            if let Some(previous) = previous {
                // No mounted regular window could receive this launch. Wait
                // for its predecessor to release slot zero. Other slots keep
                // their selection only in their saved window record.
                recording.enter(ShutdownStep::Pending);
                clean &= tokio::time::timeout_at(deadline.into(), async {
                    let retired = Closing::drain_all(previous).await;
                    links::save_links(primary.profile(), cores, pending, &mut rows).await && retired
                })
                .await
                .unwrap_or(false);
                recording.check(clean);
                recording.enter(ShutdownStep::Record);
            }
            #[cfg(windows)]
            if layout_claimed.swap(true, Ordering::AcqRel) {
                return Ok(false);
            }
            tokio::time::timeout_at(deadline.into(), primary.profile().save_windows(rows))
                .await
                .unwrap_or(Ok(false))
                .map(|written| written && clean)
        }
    }

    async fn shutdown(
        mut self,
        private: Vec<Closing>,
        record: impl Future<Output = std::result::Result<bool, tokio::task::JoinError>>,
        deadline: Instant,
        progress: ShutdownProgress,
    ) -> bool {
        let drain = progress.clone();
        let private = Closing::new(Closing::drain_all(private));
        let barrier = private.clone();
        let normal = Closing::after_saves(
            self.saves,
            record,
            drain,
            move |mut clean, drain| async move {
                clean &= self.clean;
                for profile in &self.profiles {
                    drop(
                        profile
                            .core
                            .profile()
                            .migration
                            .ask(zephium_host::migration::MigrationAsk::Cancel),
                    );
                }
                drain.check(clean);
                drain.enter(ShutdownStep::Pages);
                clean &= drain.check(Closing::drain_all(self.retiring).await);
                clean &= drain.check(barrier.wait().await);
                while let Some(mut profile) = self.profiles.pop() {
                    if !clean {
                        profile.marker.take();
                    }
                    clean &= profile.finish_with_progress(deadline, &drain).await;
                }
                clean
            },
        );
        let clean = self
            .dispatcher
            .during_shutdown(async { futures_util::join!(normal, private.wait()).0 })
            .await;
        progress.enter(ShutdownStep::Updates);
        if let Some(updates) = self.updates
            && !updates.finish(clean, progress.deadline(deadline)).await
        {
            eprintln!("Update installation failed");
        }
        progress.enter(ShutdownStep::Temporary);
        let clean = if let Some(dir) = self.temp
            && !matches!(
                tokio::task::spawn_blocking(move || dir.close()).await,
                Ok(Ok(()))
            ) {
            progress.check(false)
        } else {
            clean
        };
        // Both exit paths need the STA and the Windows thread pool here.
        // Never short-circuit release when a previous drain failed.
        #[cfg(windows)]
        let clean = {
            progress.enter(ShutdownStep::Release);
            progress.check(zephium_host::cards::release_main_thread_host()) && clean
        };
        if zephium_host::diagnostics::log_dir().is_some() {
            progress.enter(ShutdownStep::Diagnostics);
            let timing = progress.clone();
            let missed = self.missed_positions.0.get();
            let _ = tokio::task::spawn_blocking(move || {
                zephium_host::diagnostics::finish(clean, missed);
                zephium_host::diagnostics::shutdown_timing(&timing, clean, false);
            })
            .await;
        }
        // Keep ownership through the final profile writes. On failure the
        // process exits with the listener still bound.
        if clean && let Some(listener) = self.listener {
            progress.enter(ShutdownStep::Listener);
            listener.abort();
            let _ = listener.await;
        }
        if show_shutdown_timing() {
            let missed = self.missed_positions.0.get();
            if missed > 0 {
                println!("Browser shutdown missed positions {missed}");
            }
            zephium_host::diagnostics::shutdown_timing(&progress, clean, true);
        }
        if !clean {
            report_incomplete(&progress);
        } else if flags().any(|a| a == "--check-app") {
            println!("PASS clean quit");
        } else if cfg!(feature = "measure") && flags().any(|a| a == "--measure") {
            println!("MEASURE clean");
        }
        let unsaved = std::mem::take(&mut *self.rescues.borrow_mut());
        if !unsaved.is_empty() && !self.stopping.load(Ordering::Acquire) {
            progress.enter(ShutdownStep::Recovery);
            Rescue::offer_all(unsaved, &self.stopping);
        }
        clean
    }
}

fn show_shutdown_timing() -> bool {
    flags().any(|a| {
        a == "--check-app" || cfg!(all(windows, feature = "check-app")) && a == "--temporary"
    })
}

fn report_incomplete(progress: &ShutdownProgress) {
    if let Some((current, failed)) = progress.steps() {
        eprintln!(
            "Browser shutdown incomplete during {}",
            failed.unwrap_or(current).label()
        );
    } else {
        eprintln!("Browser shutdown incomplete");
    }
}

// Both an outstanding close and the system quit observer may drive this drain.
// Each of them is woken when it is done, whoever moved it on last.
#[derive(Clone)]
struct Closing(Shared<LocalBoxFuture<'static, bool>>);
impl Closing {
    fn new(work: impl Future<Output = bool> + 'static) -> Self {
        Self(work.boxed_local().shared())
    }
    async fn wait(&self) -> bool {
        self.0.clone().await
    }
    async fn after_saves<F: Future<Output = bool>>(
        saves: Vec<Self>,
        record: impl Future<Output = std::result::Result<bool, tokio::task::JoinError>>,
        progress: ShutdownProgress,
        teardown: impl FnOnce(bool, ShutdownProgress) -> F,
    ) -> bool {
        progress.enter(ShutdownStep::Writers);
        let mut clean = progress.check(Self::drain_all(saves).await);
        progress.enter(ShutdownStep::Record);
        clean &= progress.check(record.await.unwrap_or(false));
        teardown(clean, progress).await
    }
    // Poll each window as soon as its own position reads settle. Retiring
    // profiles carry their own ordering barriers. Never abandon a writer
    // because another window failed.
    async fn drain_all(windows: Vec<Self>) -> bool {
        futures_util::future::join_all(windows.into_iter().map(|closing| closing.0))
            .await
            .into_iter()
            .all(|clean| clean)
    }
    async fn exit(self) {
        if !self.wait().await {
            std::process::exit(1)
        }
    }
}

#[test]
fn a_new_window_stands_beside_the_others_and_stays_on_the_screen() {
    let area = [0., 25., 1440., 875.];
    let first = [80., 52., 1280., 820.];
    let second = clear_of(first, area, &[first]);
    assert_eq!(second, [108., 80., 1280., 820.]);
    let mut all = vec![first, second];
    for _ in 0..20 {
        let next = clear_of(first, area, &all);
        assert!(all.iter().all(|o| o[..2] != next[..2]), "{next:?}");
        assert!(next[0] >= 0. && next[0] + next[2] <= 1440.);
        assert!(next[1] >= 25. && next[1] + next[3] <= 900.);
        all.push(next);
    }
    let whole = [0., 25., 1440., 875.];
    assert_eq!(clear_of(whole, area, &[whole]), [28., 53., 1412., 847.]);
}

#[test]
fn disconnected_monitor_and_smaller_work_area_keep_the_titlebar_reachable() {
    let area = [-1024., 32., 1024., 720.];
    assert_eq!(
        fit([3000., -1800., 800., 600.], area, false),
        [-912., 92., 800., 600.]
    );
    assert_eq!(
        fit([600., 500., 1800., 880.], area, true),
        [-1024., 32., 1024., 720.]
    );
}

#[tokio::test]
async fn one_missed_position_keeps_the_process_verdict_and_first_failure() {
    for (outcome, expected) in [
        (ShutdownOutcome::Clean, true),
        (ShutdownOutcome::Unclean, false),
    ] {
        let missed = MissedPositions::default();
        let counts = missed.clone();
        let progress = ShutdownProgress::watch();
        let clean = Closing::after_saves(
            vec![Closing::new(async { true })],
            async { Ok(true) },
            progress.clone(),
            |saved, drain| async move {
                let closed = counts
                    .drain(async { 1 }, async {
                        drain.enter(ShutdownStep::EngineProcesses);
                        drain.check(matches!(outcome, ShutdownOutcome::Clean))
                    })
                    .await;
                saved && closed
            },
        )
        .await;
        assert_eq!(missed.0.get(), 1);
        assert_eq!(clean, expected);
        assert!(
            progress.steps().unwrap().1 == (!expected).then_some(ShutdownStep::EngineProcesses)
        );
    }
}

#[tokio::test]
async fn quit_polls_independent_writers_and_drains_even_after_failure() {
    let (release, waiting) = tokio::sync::oneshot::channel();
    let (finished, receipt) = tokio::sync::oneshot::channel();
    let windows = vec![
        Closing::new(async { false }),
        Closing::new(async move {
            waiting.await.unwrap();
            finished.send(()).is_ok()
        }),
        Closing::new(async move { release.send(()).is_ok() }),
    ];
    let clean = tokio::time::timeout(Duration::from_secs(1), Closing::drain_all(windows))
        .await
        .unwrap();
    assert!(!clean);
    receipt.await.unwrap();
}

#[cfg(windows)]
#[test]
fn quit_keeps_the_foreground_executor_available_for_the_browser_reply() {
    use std::cell::Cell;
    let mut app = gpui::HeadlessAppContext::new(gpui_platform::current_text_system());
    let (reply, receive) = async_channel::bounded(1);
    let started = Rc::new(Cell::new(false));
    let finished = Rc::new(Cell::new(false));
    let hidden = Rc::new(Cell::new(0));
    let closing = Closing::new({
        let started = started.clone();
        let finished = finished.clone();
        let hidden = hidden.clone();
        async move {
            assert_eq!(hidden.get(), 2);
            started.set(true);
            receive.recv().await.unwrap();
            finished.set(true);
            true
        }
    });
    let (send, requests) = async_channel::bounded(1);
    let desktop = Desktop(Rc::new(RefCell::new(State {
        shutdown: None,
        saving: None,
        session: None,
        closing: Some(closing),
        requests,
        opening: None,
        #[cfg(windows)]
        link_ready: Default::default(),
        pending: Default::default(),
        deeds: Vec::new(),
        launcher: None,
    })));
    let waiting = Rc::new(Cell::new(true));
    let views = zephium_host::cards::ViewConstruction::current();
    app.update(|cx| {
        let hidden = hidden.clone();
        let waiting = waiting.clone();
        let send = send.clone();
        let views = views.clone();
        desktop.install_quit(
            cx,
            move |_, _| waiting.get(),
            move |window, cx| {
                assert!(send.is_closed() && views.stopping());
                // The close callback must have released its window first.
                window.update(cx, |_, _, _| ()).unwrap();
                hidden.set(hidden.get() + 1);
            },
        )
    });
    let other = app
        .open_window(size(px(800.), px(600.)), |_, cx| {
            cx.new(|_| gpui::EmptyView)
        })
        .unwrap();
    let window = app
        .open_window(size(px(800.), px(600.)), |_, cx| {
            cx.new(|_| gpui::EmptyView)
        })
        .unwrap();
    // WM_CLOSE arrives inside a window update with that window borrowed.
    app.update_window(window.into(), |_, _, cx| zephium_shell::request_quit(cx))
        .unwrap();
    app.run_until_parked();
    assert_eq!(hidden.get(), 0);
    assert!(!started.get() && !send.is_closed() && !views.stopping());
    waiting.set(false);
    app.update(|cx| cx.dispatch_action(&zephium_shell::actions::Quit));
    app.run_until_parked();
    assert!(started.get() && !finished.get());
    app.update_window(other.into(), |_, _, _| ()).unwrap();
    app.update_window(window.into(), |_, _, _| ()).unwrap();
    app.update(|cx| {
        // A second quit must not hide again or start a second wait.
        cx.dispatch_action(&zephium_shell::actions::Quit);
        cx.spawn(async move |_| reply.send(()).await.unwrap())
            .detach();
    });
    app.run_until_parked();
    assert_eq!(hidden.get(), 2);
    assert!(finished.get());
}

#[tokio::test]
async fn launch_without_a_mounted_window_is_restored_from_slot_zero() {
    let (directory, temp) = zephium_host::ProfileDirectory::throwaway().unwrap();
    let profile = Profile::prepare(directory).await.unwrap();
    let page = Target::Page("https://handover.invalid/".parse().unwrap());
    assert!(save_pending(&profile, vec![page], &mut []).await);
    assert!(profile.close().await);
    let directory = zephium_host::ProfileDirectory::temporary(&temp).unwrap();
    let profile = Profile::prepare(directory).await.unwrap();
    let (product, writer) = Product::connect(&profile).await.unwrap();
    let front = product.link.current().canvas.front().unwrap();
    assert_eq!(product.address(front), Some("https://handover.invalid/"));
    assert!(writer.finish().await);
    drop(product);
    assert!(profile.close().await);
}

#[tokio::test]
async fn quit_saves_typing_before_a_slow_page_and_outside_agent() {
    use zephium_core::notes::{NoteCall, NoteResponse};
    use zephium_host::product::Book;
    let (dir, _keep) = zephium_host::ProfileDirectory::throwaway().unwrap();
    let root = _keep.path().to_owned();
    let profile = Profile::prepare(dir).await.unwrap();
    let (product, writer) = Product::connect(&profile).await.unwrap();
    let (release, locked) = std::sync::mpsc::channel();
    let writing = product.link.book(Book::Draft(Box::new(move || {
        locked.recv_timeout(Duration::from_secs(5)).unwrap();
        NoteCall::Create {
            request_id: zephium_core::product::ResourceId::generate().to_string(),
            markdown: "First".into(),
        }
    })));
    let (send, receipt) = tokio::sync::oneshot::channel();
    let save = product.link.finish_note(
        async move {
            let NoteResponse::Applied { summary, .. } = writing.await.unwrap() else {
                panic!()
            };
            send.send(summary.id.clone()).unwrap();
            Some(summary)
        },
        true,
        || "Last line".into(),
    );
    let record = profile.save_windows(Vec::new());
    let progress = ShutdownProgress::watch();
    let (page, slow_page) = tokio::sync::oneshot::channel();
    let (agent, slow_agent) = tokio::sync::oneshot::channel();
    let saving = writer.save_before_close();
    let drain = Closing::after_saves(
        vec![
            Closing::new(async move { saving.await.clean }),
            Closing::new(save),
        ],
        record,
        progress.clone(),
        |saved, progress| async move {
            assert!(saved);
            progress.enter(ShutdownStep::Pages);
            slow_page.await.unwrap();
            progress.enter(ShutdownStep::Jobs);
            slow_agent.await.unwrap();
            writer.finish().await
        },
    );
    let verify = async {
        assert!(matches!(
            progress.steps(),
            Some((ShutdownStep::Writers, None))
        ));
        release.send(()).unwrap();
        let id = receipt.await.unwrap();
        while !matches!(progress.steps(), Some((ShutdownStep::Pages, _))) {
            tokio::task::yield_now().await;
        }
        let NoteResponse::Record { record } = product
            .link
            .book(Book::Call(NoteCall::Get { id }))
            .await
            .unwrap()
        else {
            panic!()
        };
        let path = root
            .join("notes")
            .join(profile.id().to_string())
            .join("Notes")
            .join(record.summary.path);
        assert_eq!(std::fs::read_to_string(path).unwrap(), "Last line");
        page.send(()).unwrap();
        while !matches!(progress.steps(), Some((ShutdownStep::Jobs, _))) {
            tokio::task::yield_now().await;
        }
        agent.send(()).unwrap();
    };
    let (clean, ()) =
        tokio::time::timeout(SHUTDOWN_WORK, async { tokio::join!(biased; drain, verify) })
            .await
            .unwrap();
    assert!(clean && profile.close().await);
}
