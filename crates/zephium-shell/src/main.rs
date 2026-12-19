//! Zephium 2.0's window: the shell over live pages, with platform launch and shutdown.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod host;
#[cfg(feature = "measure")]
mod perf;

use gpui::{ParentElement as _, Styled as _};
use std::cell::RefCell;
use std::pin::Pin;
use std::rc::Rc;
use std::time::{Duration, Instant};

use anyhow::Result;
use gpui::{
    point, px, size, AppContext as _, Bounds, Context, Entity, IntoElement, Render, Subscription,
    Task, TitlebarOptions, Window, WindowAppearance, WindowBounds, WindowOptions,
};
use zephium_core::{ports::engine::EngineEvent, runtime_security::RuntimeSecurityAdvisories};
use zephium_host::{
    cards::{CardHost, Event, Profile, SessionMarker},
    launch::{Instance, Request},
    ShutdownOutcome,
};
use zephium_shell::model::{Product, Writer};
use zephium_shell::pages::PageEvent;
use zephium_shell::{Chrome, Shell};
use zephium_ui::{
    look::{text, ActiveLook},
    style::TextStyled as _,
    Appearance,
};

use host::dispatch::Dispatcher;
use zephium_shell::pages::{MainThread as Host, Surfaces};

fn flags() -> impl Iterator<Item = std::ffi::OsString> {
    std::env::args_os().skip(1).take_while(|a| a != "--")
}

fn main() -> Result<()> {
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == zephium_host::cards::PREPARE_BLOCKER)
    {
        return zephium_host::cards::prepare_blocker_cache();
    }
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == zephium_host::cards::COMPILE_BLOCKER)
    {
        return zephium_host::cards::compile_blocker_catalog();
    }
    #[cfg(target_os = "macos")]
    {
        if std::env::args_os()
            .nth(1)
            .is_some_and(|arg| arg == zephium_host::cards::RULE_HELPER)
        {
            anyhow::ensure!(
                zephium_host::cards::compile_piped_rules(),
                "rule preparation failed"
            );
            return Ok(());
        }
        zephium_host::cards::use_rule_helper();
    }
    #[cfg(feature = "gallery")]
    if flags().any(|a| a == "--gallery") {
        // Fixed data only: no profile, no pages, no network.
        let mut args = std::env::args_os().skip_while(|a| a != "--gallery-out");
        let out = args.nth(1).map(std::path::PathBuf::from);
        return zephium_shell::gallery::run(out);
    }
    #[cfg(feature = "measure")]
    println!("MEASURE main");
    anyhow::ensure!(
        cfg!(debug_assertions) || !flags().any(|a| a == "--agent-replay"),
        "debug build required"
    );
    let checking = flags().any(|a| a == "--check-app");
    anyhow::ensure!(
        !checking || cfg!(all(debug_assertions, feature = "check-app")),
        "check build required"
    );
    let probe = std::env::args_os()
        .nth(1)
        .is_some_and(|a| a == "--temporary")
        && std::env::args_os()
            .nth(2)
            .is_some_and(|a| a == "--verify-start" || a == "--verify-install");
    if probe {
        anyhow::ensure!(
            std::env::args_os()
                .nth(3)
                .is_some_and(|a| a == env!("CARGO_PKG_VERSION")),
            "unexpected application version"
        );
    }
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_stack_size(16 * 1024 * 1024)
        .build()?;
    let _guard = runtime.enter();
    let advisories = host::platform::enforce_runtime_security_floor().map_err(|error| {
        #[cfg(windows)]
        if !flags().any(|a| a == "--temporary") {
            host::platform::runtime_required();
        }
        anyhow::Error::msg(error)
    })?;
    if probe
        && std::env::args_os()
            .nth(2)
            .is_some_and(|a| a == "--verify-install")
    {
        return Ok(());
    }
    let measuring = cfg!(feature = "measure") && flags().any(|a| a == "--measure");
    let private = flags().any(|a| a == zephium_shell::PRIVATE);
    let temporary = checking
        || measuring
        || private
        || flags()
            .any(|arg| arg == "--temporary" || (cfg!(debug_assertions) && arg == "--agent-replay"));
    let Some(Instance {
        profile: dir,
        temp,
        requests,
        send,
        listener,
        root,
        check,
    }) = runtime.block_on(Instance::start(temporary, env!("CARGO_PKG_VERSION")))?
    else {
        return Ok(());
    };
    let updates = (!temporary && !cfg!(debug_assertions) && bundled())
        .then(|| zephium_host::updater::Updates::start(env!("CARGO_PKG_VERSION"), root.clone()));
    let startup = runtime.spawn(async move {
        #[cfg(feature = "measure")]
        let temp = if measuring {
            perf::pair(temp.ok_or_else(|| anyhow::anyhow!("missing temporary directory"))?)?
        } else {
            temp
        };
        if !temporary {
            tokio::task::spawn_blocking(move || {
                zephium_host::diagnostics::install(root, env!("CARGO_PKG_VERSION"))
            })
            .await?;
        }
        #[cfg(feature = "measure")]
        println!("MEASURE directory");
        let profile = Profile::prepare_for_shell(dir).await?;
        #[cfg(feature = "measure")]
        println!("MEASURE profile");
        let (marker, interrupted) = profile.begin_session().await?;
        let (product, writer) = Product::connect(&profile)
            .await
            .map_err(|_| anyhow::anyhow!("workspace unavailable"))?;
        #[cfg(feature = "measure")]
        println!("MEASURE product");
        Ok::<_, anyhow::Error>(Startup {
            requests,
            updates,
            listener,
            check,
            marker,
            interrupted,
            profile,
            temp,
            product,
            writer,
        })
    });

    let application = gpui_platform::application().with_assets(zephium_ui::Assets);
    let links = send.clone();
    application.on_open_urls(move |urls| {
        let _ = links.try_send(zephium_host::launch::open(urls));
    });
    let reopen = send.clone();
    application.on_reopen(move |_| {
        let _ = reopen.try_send(Request::Show(vec![]));
    });
    application.run(move |cx| {
        #[cfg(feature = "measure")]
        println!("MEASURE launched");
        gpui_component::init(cx);
        let appearance = appearance(cx.window_appearance());
        zephium_ui::theme::install(appearance, cx);
        zephium_shell::system::watch(cx);
        zephium_shell::bind_keys(cx);
        #[cfg(target_os = "macos")]
        zephium_shell::install_menus(cx);
        install_actions(cx, send, temporary);
        let options = WindowOptions {
            show: !probe,
            focus: !probe,
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                None,
                size(px(1280.), px(820.)),
                cx,
            ))),
            window_min_size: Some(size(px(720.), px(480.))),
            titlebar: Some(TitlebarOptions {
                title: Some("Zephium".into()),
                appears_transparent: true,
                traffic_light_position: Some(point(px(14.), px(12.))),
            }),
            ..Default::default()
        };
        cx.spawn(async move |cx| {
            let open = cx.open_window(options, move |window, cx| {
                window.set_window_title("Zephium");
                #[cfg(feature = "measure")]
                window.on_next_frame(|window, _| {
                    window.on_next_frame(|_, _| println!("MEASURE frame"));
                    window.refresh();
                });
                window.on_window_should_close(cx, |_, cx| {
                    cx.quit();
                    false
                });
                cx.new(|_| Opening)
            });
            let Ok(handle) = open.await else {
                if probe {
                    std::process::exit(1)
                }
                eprintln!("Cannot open the window");
                cx.update(|cx| cx.quit());
                return;
            };
            if !probe {
                cx.update(|cx| cx.activate(true));
            }
            let Ok(Ok(start)) = startup.await else {
                if probe {
                    std::process::exit(1)
                }
                eprintln!("Could not open the Zephium profile");
                cx.update(|cx| cx.quit());
                return;
            };
            let _ = handle.update(cx, move |_, window, cx| {
                let app = cx.new(|cx| match App::new(start, advisories, window, cx) {
                    Ok(app) => app,
                    Err(_) => {
                        eprintln!("Could not start the native page host");
                        std::process::exit(1)
                    }
                });
                window.replace_root(cx, |window, cx| gpui_component::Root::new(app, window, cx));
            });
        })
        .detach();
    });
    Ok(())
}

fn appearance(a: WindowAppearance) -> Appearance {
    match a {
        WindowAppearance::Dark | WindowAppearance::VibrantDark => Appearance::Dark,
        _ => Appearance::Light,
    }
}

struct Opening;
impl Render for Opening {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.look().palette;
        gpui::div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(p.surface.canvas)
            .font_family(text::family())
            .text_step(text::BODY)
            .text_color(p.text.secondary)
            .child("Opening your workspace…")
    }
}

struct Startup {
    requests: async_channel::Receiver<Request>,
    updates: Option<zephium_host::updater::Updates>,
    listener: Option<tokio::task::JoinHandle<()>>,
    check: bool,
    marker: SessionMarker,
    interrupted: bool,
    profile: Profile,
    temp: Option<tempfile::TempDir>,
    product: Product,
    writer: Writer,
}

struct Session {
    updates: Option<zephium_host::updater::Updates>,
    listener: Option<tokio::task::JoinHandle<()>>,
    marker: SessionMarker,
    core: CardHost,
    writer: Writer,
    dispatcher: Dispatcher,
    temp: Option<tempfile::TempDir>,
}

impl Session {
    async fn shutdown(self, host: Rc<RefCell<Host>>, deadline: Instant) -> bool {
        self.core.begin_shutdown();
        let saved = self
            .dispatcher
            .during_shutdown(async {
                let reads = host.borrow_mut().final_positions();
                // A page that cannot answer reopens where it was last seen.
                // That is not a lost change, so it never makes a quit unclean.
                let _ = tokio::time::timeout(Duration::from_secs(1), async move {
                    for read in reads {
                        let _ = read.await;
                    }
                })
                .await;
                host.borrow_mut().close_all();
                let saved = self.writer.finish().await;
                let stopped = matches!(self.core.shutdown(deadline).await, ShutdownOutcome::Clean);
                saved && stopped
            })
            .await;
        let clean = saved && self.marker.finish().await;
        drop(host);
        if let Some(updates) = self.updates
            && !updates.finish(clean, deadline).await
        {
            eprintln!("Update installation failed");
        }
        if let Some(listener) = self.listener {
            listener.abort();
            let _ = listener.await;
        }
        let _ = tokio::task::spawn_blocking(move || zephium_host::diagnostics::finish(clean)).await;
        if !clean {
            eprintln!("Browser shutdown incomplete")
        }
        if let Some(dir) = self.temp
            && !matches!(
                tokio::task::spawn_blocking(move || dir.close()).await,
                Ok(Ok(()))
            )
        {
            eprintln!("Temporary storage cleanup failed");
            return false;
        } else if clean && flags().any(|a| a == "--check-app") {
            println!("PASS clean quit");
        } else if clean && cfg!(feature = "measure") && flags().any(|a| a == "--measure") {
            println!("MEASURE clean");
        }
        clean
    }
}

// Both the ordinary close task and the synchronous OS end-session boundary
// can drive the same future. Never start a second drain or a second deadline.
#[derive(Clone)]
struct Closing(Rc<RefCell<Pin<Box<dyn Future<Output = bool>>>>>);
impl Closing {
    async fn wait(self) {
        if !std::future::poll_fn(|cx| self.0.borrow_mut().as_mut().poll(cx)).await {
            std::process::exit(1)
        }
    }
}

struct App {
    shell: Entity<Shell>,
    host: Rc<RefCell<Host>>,
    session: Option<Session>,
    #[cfg(debug_assertions)]
    replay: Option<Task<()>>,
    #[cfg(feature = "measure")]
    measure: Option<Task<()>>,
    #[cfg(all(debug_assertions, feature = "check-app"))]
    check_retry: bool,
    _visibility: Subscription,
    _activation: Subscription,
    closing: Option<Closing>,
    _close_task: Option<Task<()>>,
    #[cfg(target_os = "macos")]
    _terminate: Task<()>,
    #[cfg(windows)]
    hide: Box<dyn Fn()>,
    _events: Task<()>,
    quit_when_ready: bool,
    requests: async_channel::Receiver<Request>,
    _requests: Task<()>,
    _update_status: Option<Task<()>>,
    _pictures: Task<()>,
    _quit: Subscription,
    _appearance: Subscription,
    _look: Subscription,
}

impl App {
    fn new(
        startup: Startup,
        advisories: RuntimeSecurityAdvisories,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Self> {
        let Startup {
            requests,
            updates,
            listener,
            check,
            marker,
            interrupted,
            temp,
            profile,
            product,
            writer,
        } = startup;
        #[cfg(windows)]
        let _ = check;
        let update_status = updates.as_ref().map(|updates| {
            use zephium_shell::UpdateStatus;
            let mut state = updates.state();
            cx.set_global(UpdateStatus(*state.borrow_and_update()));
            cx.set_global(zephium_shell::CheckUpdates(updates.again()));
            cx.spawn(async move |_, cx| {
                while state.changed().await.is_ok() {
                    let value = *state.borrow_and_update();
                    cx.update(|cx| cx.set_global(UpdateStatus(value)));
                }
            })
        });
        if let Some(updates) = &updates
            && profile
                .settings
                .latest()
                .value
                .enabled(zephium_core::preferences::Preference::Updates)
        {
            updates.again().notify_one();
        }
        let (dispatcher, dispatch) = Dispatcher::new(cx);
        let (core, pages, rx) = CardHost::start(profile, window, dispatch, advisories)?;
        let (pictures_tx, pictures_rx) = async_channel::bounded(64);
        let host = Rc::new(RefCell::new(product.link.main_thread(
            pages,
            core.search(),
            pictures_tx,
        )?));
        host.borrow_mut()
            .set_active(window.is_window_active() && window.is_visible());
        let pages = Rc::new(RefCell::new(Surfaces::native(host.clone())));
        let shell = cx.new(|cx| Shell::new(product, pages.clone(), Chrome::native(), window, cx));
        if interrupted {
            tokio::task::spawn_blocking(zephium_host::diagnostics::interrupted);
        }
        let material = zephium_shell::material::Material::install(window);
        zephium_ui::theme::set_material(material.active(), cx);
        let look = cx.look();
        shell.update(cx, |s, cx| {
            if interrupted {
                s.interrupted(cx);
            }
            s.set_material(material);
            s.set_look(look, cx);
        });
        if let Some(outside) = core.outside() {
            shell.update(cx, |s, cx| s.connect_outside(outside, cx));
        }
        let visibility =
            cx.observe_window_visibility(window, move |this, visibility, window, cx| {
                if this.session.is_none() {
                    return;
                }
                let visible = visibility.is_visible();
                this.host.borrow_mut().visibility(visible);
                pages.borrow_mut().visibility(visible);
                this.host
                    .borrow_mut()
                    .set_active(visible && window.is_window_active());
                if visible {
                    this.shell.update(cx, |_, cx| cx.notify());
                    window.refresh()
                }
            });
        let activation = cx.observe_window_activation(window, |this, window, _cx| {
            this.host
                .borrow_mut()
                .set_active(window.is_window_active() && window.is_visible());
            if window.is_window_active() && window.is_visible() {
                this.shell.update(_cx, |s, cx| s.work_ready(window, cx));
            }
            #[cfg(debug_assertions)]
            this.try_replay(window, _cx);
        });
        let events = cx.spawn_in(window, async move |this, cx| {
            while let Ok(event) = rx.recv().await {
                if this
                    .update_in(cx, |this, window, cx| this.event(event, window, cx))
                    .is_err()
                {
                    return;
                }
            }
            let _ = this.update(cx, |this, cx| this.close(cx));
        });
        let pictures = cx.spawn_in(window, async move |this, cx| {
            while let Ok(event) = pictures_rx.recv().await {
                if this
                    .update_in(cx, |this, window, cx| this.deliver(vec![event], window, cx))
                    .is_err()
                {
                    return;
                }
            }
        });
        let weak = cx.weak_entity();
        window.on_window_should_close(cx, move |_, cx| {
            // A private window ends when it is closed; the app itself stays.
            #[cfg(target_os = "macos")]
            if !check && !flags().any(|a| a == zephium_shell::PRIVATE) {
                cx.hide();
                return false;
            }
            weak.update(cx, |this, cx| this.close(cx)).is_err()
        });
        let appearance_sub = cx.observe_window_appearance(window, |_, window, cx| {
            let now = zephium_shell::system::appearance(appearance(window.appearance()));
            zephium_ui::theme::install(now, cx);
        });
        // Every change of the look (appearance, system colours, reduced
        // motion or transparency) reaches the shell from here.
        let look_sub = cx.observe_global::<zephium_ui::Look>(|this, cx| {
            let look = cx.look();
            if this.shell.read(cx).look() != look {
                this.shell.update(cx, |s, cx| s.set_look(look, cx));
            }
        });
        Ok(Self {
            shell,
            host,
            _update_status: update_status,
            quit_when_ready: verifying(),
            requests: requests.clone(),
            _requests: cx.spawn_in(window, async move |this, cx| {
                while let Ok(request) = requests.recv().await {
                    if this
                        .update_in(cx, |this, window, cx| {
                            if this.session.is_none() {
                                return;
                            }
                            match request {
                                Request::Show(targets) => {
                                    cx.activate(true);
                                    window.activate_window();
                                    this.shell.update(cx, |shell, cx| {
                                        for target in targets {
                                            shell.external(target, cx)
                                        }
                                    });
                                }
                                Request::QuitCheck => {
                                    if this.host.borrow().core.ready() {
                                        this.close(cx)
                                    } else {
                                        this.quit_when_ready = true;
                                    }
                                }
                            }
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            }),
            session: Some(Session {
                updates,
                listener,
                marker,
                core,
                dispatcher,
                writer,
                temp,
            }),
            #[cfg(debug_assertions)]
            replay: None,
            #[cfg(feature = "measure")]
            measure: None,
            #[cfg(all(debug_assertions, feature = "check-app"))]
            check_retry: false,
            _visibility: visibility,
            _activation: activation,
            closing: None,
            _close_task: None,
            #[cfg(windows)]
            hide: Box::new(host::platform::hide_on_close(window)?),
            #[cfg(target_os = "macos")]
            _terminate: {
                let (tx, rx) = async_channel::bounded(1);
                host::platform::defer_quit(tx)?;
                cx.spawn(async move |this, cx| {
                    while rx.recv().await.is_ok() {
                        let _ = this.update(cx, |this, cx| this.close(cx));
                    }
                })
            },
            _events: events,
            _pictures: pictures,
            _quit: cx.on_app_quit(|this, cx| {
                // Windows may exit as soon as WM_ENDSESSION returns. GPUI
                // gives the returned future just 200 ms, so finish the
                // already bounded drain before returning from this callback.
                if let Some(closing) = this.begin_close(cx) {
                    cx.foreground_executor().block_on(closing.wait());
                }
                std::future::ready(())
            }),
            _appearance: appearance_sub,
            _look: look_sub,
        })
    }

    fn begin_close(&mut self, cx: &mut gpui::App) -> Option<Closing> {
        if self.closing.is_some() {
            return self.closing.clone();
        }
        let session = self.session.take()?;
        let deadline = Instant::now() + Duration::from_secs(8);
        // A wedged native call cannot poll an async timeout. The marker is
        // already durable, so even this exit is visible on the next launch.
        std::thread::spawn(move || {
            std::thread::sleep(deadline.saturating_duration_since(Instant::now()));
            eprintln!("Browser shutdown timed out");
            std::process::exit(1);
        });
        // Drain opens already acknowledged to a second process before closing the writer.
        self.requests.close();
        self.shell.update(cx, |shell, cx| {
            while let Ok(request) = self.requests.try_recv() {
                if let Request::Show(targets) = request {
                    for target in targets {
                        shell.external(target, cx)
                    }
                }
            }
            shell.save_before_quit(cx);
        });
        #[cfg(target_os = "macos")]
        cx.hide();
        #[cfg(windows)]
        (self.hide)();
        let closing = Closing(Rc::new(RefCell::new(Box::pin(
            session.shutdown(self.host.clone(), deadline),
        ))));
        self.closing = Some(closing.clone());
        Some(closing)
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        if self.session.is_none() {
            return;
        }
        let Some(closing) = self.begin_close(cx) else {
            return;
        };
        self._close_task = Some(cx.spawn(async move |this, cx| {
            closing.wait().await;
            let _ = this.update(cx, |this, _| this.closing = None);
            #[cfg(target_os = "macos")]
            host::platform::finish_quit(cx);
            #[cfg(windows)]
            cx.update(|cx| cx.quit());
        }));
    }

    #[cfg(debug_assertions)]
    fn try_replay(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if self.replay.is_some() || self.session.is_none() {
            return;
        }
        #[cfg(feature = "check-app")]
        if flags().any(|a| a == "--check-app") {
            // The check acts in its own window whether or not the system
            // brought it to the front; waiting for focus can wait forever.
            self.host.borrow_mut().hold_active();
            if self.shell.read(cx).runs().is_none() {
                // The canvas binds its run host a moment later; look again.
                if !self.check_retry {
                    self.check_retry = true;
                    cx.spawn_in(_window, async move |this, cx| {
                        cx.background_executor()
                            .timer(std::time::Duration::from_millis(250))
                            .await;
                        let _ = this.update_in(cx, |this, w, cx| {
                            this.check_retry = false;
                            this.try_replay(w, cx)
                        });
                    })
                    .detach();
                }
                return;
            }
            let shell = self.shell.downgrade();
            let host = self.shell.read(cx).capture_host();
            self.replay = Some(cx.spawn_in(_window, async move |this, cx| {
                if zephium_shell::check::run(shell, host, cx).await.is_err() {
                    println!("FAIL incomplete journey");
                }
                let _ = this.update(cx, |this, cx| this.close(cx));
            }));
            return;
        }
        if !flags().any(|arg| arg == "--agent-replay") {
            return;
        }
        let Some(runs) = self.shell.read(cx).runs() else {
            return;
        };
        let job = tokio::spawn(zephium_host::cards::runs::replay::run(runs));
        self.replay = Some(cx.spawn(async move |this, cx| {
            match job.await {
                Ok(Ok(())) => eprintln!("Agent replay passed"),
                Ok(Err(e)) => eprintln!("Agent replay failed ({e:?})"),
                Err(_) => eprintln!("Agent replay interrupted"),
            }
            let _ = this.update(cx, |this, cx| this.close(cx));
        }));
    }

    #[cfg(feature = "measure")]
    fn measure(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.measure.is_some() || !flags().any(|a| a == "--measure") {
            return;
        }
        let shell = self.shell.downgrade();
        let interactive = perf::interactive(window);
        self.measure = Some(cx.spawn_in(window, async move |this, cx| {
            if interactive.await.is_err()
                || (flags().any(|a| a == "--measure-idle") && perf::idle(cx).await.is_err())
                || zephium_shell::measure::run(shell, cx).await.is_err()
            {
                println!("MEASURE failed");
            }
            let _ = this.update(cx, |this, cx| this.close(cx));
        }));
    }

    fn event(&mut self, event: Event, window: &mut Window, cx: &mut Context<Self>) {
        if self.session.is_none() {
            return;
        }
        let event = match event {
            Event::Page(event) => event,
            Event::Outside(permission) => {
                self.shell.update(cx, |s, cx| s.ask_outside(permission, cx));
                return;
            }
            Event::Panel => {
                self.host.borrow_mut().core.panel();
                self.shell.update(cx, |s, cx| s.pull_questions(window, cx));
                return;
            }
            Event::Expire => {
                self.shell.update(cx, |s, cx| s.expire_outside(cx));
                if self.host.borrow_mut().core.expire() {
                    self.shell.update(cx, |s, cx| {
                        s.pull_questions(window, cx);
                        cx.notify()
                    });
                }
                return;
            }
            Event::Pressure(level) => {
                self.host.borrow_mut().save_positions();
                self.host.borrow_mut().core.pressure(level);
                return;
            }
            Event::Downloads(update) => {
                self.shell.update(cx, |_, cx| {
                    cx.emit(zephium_shell::pages::DownloadProgress(update));
                    cx.notify()
                });
                return;
            }
            Event::Failed => {
                if self.quit_when_ready {
                    std::process::exit(1)
                }
                eprintln!("Page policy unavailable");
                self.close(cx);
                return;
            }
        };
        match event {
            EngineEvent::ContentRulesSettled {
                profile,
                requested,
                settlement,
            } => {
                let ready = self
                    .host
                    .borrow_mut()
                    .core
                    .policy(profile, requested, settlement);
                if ready && self.host.borrow().core.ready() {
                    if self.quit_when_ready {
                        self.close(cx);
                        return;
                    }
                    self.shell.update(cx, |s, cx| s.work_ready(window, cx));
                    window.refresh();
                    #[cfg(feature = "measure")]
                    self.measure(window, cx);
                    #[cfg(debug_assertions)]
                    self.try_replay(window, cx);
                } else if !ready {
                    if self.quit_when_ready {
                        std::process::exit(1)
                    }
                    eprintln!("Page policy unavailable");
                    self.close(cx)
                }
            }
            EngineEvent::ProfileRestartRequired { .. } => self.close(cx),
            EngineEvent::ShortcutPressed { command, .. } => {
                self.shell
                    .update(cx, |s, cx| s.page_keys(&command, window, cx));
            }
            event => {
                let notify = matches!(
                    &event,
                    EngineEvent::PermissionRequested { .. }
                        | EngineEvent::DownloadPermissionRequested { .. }
                        | EngineEvent::DownloadPermissionEnded { .. }
                        | EngineEvent::HttpAuthRequested { .. }
                        | EngineEvent::HttpAuthEnded { .. }
                        | EngineEvent::PageResponsiveness { .. }
                );
                let out = self.host.borrow_mut().event(event);
                if self.host.borrow_mut().take_refresh() {
                    window.refresh()
                }
                if notify {
                    self.shell.update(cx, |_, cx| cx.notify())
                }
                self.deliver(out, window, cx);
                self.shell.update(cx, |s, cx| s.pull_questions(window, cx));
            }
        }
    }

    fn deliver(&mut self, events: Vec<PageEvent>, window: &mut Window, cx: &mut Context<Self>) {
        for e in events {
            self.shell.update(cx, |s, cx| s.page_event(e, window, cx));
        }
    }
}

impl Render for App {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.shell.clone()
    }
}

gpui::actions!(application, [ShowWindow, MakeDefault, ShowLogs]);

fn install_actions(cx: &mut gpui::App, send: async_channel::Sender<Request>, temporary: bool) {
    use gpui::MenuItem;
    cx.on_action(move |_: &ShowWindow, _| {
        let _ = send.try_send(Request::Show(vec![]));
    });
    let mut menu = vec![MenuItem::action("Show Zephium", ShowWindow)];
    if !temporary {
        cx.on_action(|_: &MakeDefault, _| {
            tokio::spawn(zephium_host::default_browser::default_browser_request(
                || true,
            ));
        });
        cx.on_action(|_: &ShowLogs, _| {
            zephium_host::diagnostics::reveal();
        });
        menu.extend([
            MenuItem::separator(),
            MenuItem::action("Make Default Browser…", MakeDefault),
            MenuItem::action("Show Local Logs", ShowLogs),
        ]);
    }
    #[cfg(target_os = "macos")]
    cx.set_dock_menu(menu);
    #[cfg(windows)]
    if !temporary {
        cx.bind_keys([
            gpui::KeyBinding::new("ctrl-alt-d", MakeDefault, None),
            gpui::KeyBinding::new("ctrl-alt-l", ShowLogs, None),
        ]);
    }
}

fn verifying() -> bool {
    std::env::args_os()
        .nth(1)
        .is_some_and(|a| a == "--temporary")
        && std::env::args_os()
            .nth(2)
            .is_some_and(|a| a == "--verify-start")
}

fn bundled() -> bool {
    #[cfg(target_os = "macos")]
    return objc2_foundation::NSBundle::mainBundle()
        .bundleIdentifier()
        .is_some_and(|s| s.to_string() == zephium_host::launch::identifier());
    #[cfg(windows)]
    return std::env::current_exe()
        .is_ok_and(|exe| exe.with_file_name("zephium.identity").is_file());
}
