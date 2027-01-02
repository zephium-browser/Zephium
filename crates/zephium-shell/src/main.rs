//! Zephium 2.0's window: the shell over live pages, with platform launch and shutdown.
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod closing_notice;
mod host;
mod windows;
use windows::Desktop;
use zephium_host::cards::SavedWindow;
#[cfg(feature = "measure")]
mod perf;

use gpui::{ParentElement as _, Styled as _};
use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use anyhow::Result;
use gpui::{
    px, size, AppContext as _, Bounds, Context, Entity, IntoElement, Render, Subscription, Task,
    TitlebarOptions, Window, WindowAppearance, WindowBounds, WindowOptions,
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
    // Started once more to look at a picture, it does that and nothing else.
    if zephium_system::helper::run_if_asked() {
        return Ok(());
    }
    zephium_system::helper::use_helper();
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == zephium_host::cards::PREPARE_BLOCKER)
    {
        let bundle = zephium_host::cards::BundledBlocker {
            #[cfg(bundled_blocker)]
            record: Some(include_bytes!(concat!(env!("OUT_DIR"), "/blocker.gz"))),
            #[cfg(not(bundled_blocker))]
            record: None,
            #[cfg(bundled_rule_list)]
            native: Some((
                env!("ZEPHIUM_RULE_BUILD"),
                env!("ZEPHIUM_RULE_FILE"),
                include_bytes!(concat!(env!("OUT_DIR"), "/rule-list.gz")),
            )),
            #[cfg(all(target_os = "macos", not(bundled_rule_list)))]
            native: None,
        };
        return zephium_host::cards::prepare_blocker_cache(bundle);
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
    if checking || flags().any(|a| a == "--measure") {
        // Nothing a check does can start a coding agent of the person's own.
        let stand_ins = std::env::var_os("ZEPHIUM_CHECK_AGENTS").unwrap_or_default();
        let stand_ins = std::env::split_paths(&stand_ins).collect();
        zephium_host::cards::outside::protocol::only_in(stand_ins);
    }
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
    // Nobody looks at a check, and a question would hold it up.
    let seen =
        !checking && !windows::unseen() && !flags().any(|a| a == "--temporary" || a == "--measure");
    let (advisories, behind) =
        host::platform::enforce_runtime_security_floor().map_err(|error| {
            if seen {
                host::platform::startup_error(&error, true);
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
    let unseen = windows::unseen();
    let background = measuring && flags().any(|a| a == "--measure-background");
    let temporary = !lasting(checking)?
        && (checking
            || measuring
            || flags().any(|arg| {
                arg == "--temporary"
                    || unseen
                    || (cfg!(debug_assertions) && arg == "--agent-replay")
            }));
    let instance = runtime.block_on(Instance::start(
        temporary,
        env!("CARGO_PKG_VERSION"),
        #[cfg(windows)]
        &|| Box::pin(closing_notice::show()),
    ));
    if let (true, Err(error)) = (seen && !temporary, &instance) {
        let said = error
            .downcast_ref::<zephium_host::launch::Refused>()
            .map_or("Zephium couldn’t confirm that your window opened. If another window is closing, wait for it to finish, then try again.", |refused| refused.0);
        host::platform::startup_error(said, false);
    }
    let Some(Instance {
        profile: mut dir,
        temp,
        requests,
        send,
        listener,
        root,
        check,
    }) = instance?
    else {
        return Ok(());
    };
    #[cfg(all(windows, debug_assertions, feature = "check-app"))]
    if checking && check && std::env::var("ZEPHIUM_CHECK_REOPEN").as_deref() == Ok("second") {
        // Check before opening even the first database. The old owner
        // removes its marker only after closing the store and all writers.
        for entry in std::fs::read_dir(&root)? {
            anyhow::ensure!(
                !entry?
                    .file_name()
                    .to_string_lossy()
                    .starts_with(".session-"),
                "previous session still open"
            );
        }
        println!("PASS previous session closed");
    }
    // The instance owns the profile now. No window or page may precede
    // recovery, including the opening frame of a temporary launch.
    #[cfg(all(windows, debug_assertions, feature = "check-app"))]
    if checking && std::env::var("ZEPHIUM_CHECK_PART").as_deref() == Ok("erase") {
        anyhow::ensure!(check && zephium_page_surface::erasure_check::arm());
    }
    let storage = zephium_host::cards::EngineStorage::prepare(root.join("web-content"))
        .map_err(|_| anyhow::anyhow!("Could not secure private storage"))?;
    #[cfg(all(windows, debug_assertions, feature = "check-app"))]
    if checking
        && check
        && let Ok(old) = std::env::var("ZEPHIUM_CHECK_LEFTOVER")
    {
        let id = zephium_core::ids::ProfileId::parse(&old)
            .ok_or_else(|| anyhow::anyhow!("invalid check generation"))?;
        let previous = storage.private_root().with_file_name(id.to_string());
        anyhow::ensure!(previous != storage.private_root());
        if previous.try_exists()? {
            println!("PASS leftover retained before first window");
        } else {
            println!("PASS leftover erased before first window");
        }
    }
    let update_root = (!temporary && !cfg!(debug_assertions) && bundled()).then(|| root.clone());
    let clipboard = windows::Kept::of(
        update_root.clone().filter(|_| zephium_system::signed()),
        flags(),
    );
    let (waiting, wait) = async_channel::bounded(1);
    let (retry, again) = async_channel::bounded(1);
    if update_root.is_some() {
        dir.guard_upgrade(send.clone(), waiting, again);
    } else {
        drop(waiting);
    }
    let (layout, initial) = tokio::sync::oneshot::channel();
    let fresh = temp.is_some() && !measuring;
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
        // A made-up life goes only into a profile that is thrown away.
        #[cfg(all(debug_assertions, feature = "check-app"))]
        let life = zephium_host::life::asked().filter(|_| temporary);
        #[cfg(all(debug_assertions, feature = "check-app"))]
        if let Some(size) = life {
            zephium_host::life::furnish(size, &dir).await?;
        }
        let mut profile = Profile::prepare_for_shell(dir, layout).await?;
        // The first download list is requested while mounting the shell.
        // Name the isolated fixture before that read, including on restart.
        #[cfg(all(windows, debug_assertions, feature = "check-app"))]
        if checking && std::env::var_os("ZEPHIUM_CHECK_REOPEN").is_some() {
            anyhow::ensure!(
                check
                    && profile.temporary()
                    && std::env::var("ZEPHIUM_CHECK_ONLY").as_deref() == Ok("quit")
                    && zephium_page_surface::check_fixture(
                        profile.id(),
                        std::env::var("ZEPHIUM_CHECK_PORT")?.parse()?,
                    )
            );
        }
        #[cfg(all(debug_assertions, feature = "check-app"))]
        if (checking
            && matches!(
                std::env::var("ZEPHIUM_CHECK_ONLY").as_deref(),
                Ok("services" | "extensions")
            ))
            || (temporary && flags().any(|a| a == "--check-extensions"))
        {
            anyhow::ensure!(
                profile.temporary() && zephium_page_surface::check_extension_profile(profile.id())
            );
        }
        let updates =
            update_root.map(|root| profile.start_updates(root, env!("CARGO_PKG_VERSION")));
        #[cfg(feature = "measure")]
        println!("MEASURE profile");
        let (marker, interrupted) = profile.begin_session().await?;
        let mut saved = profile.take_windows();
        let first = (!saved.is_empty()).then(|| saved.remove(0));
        let (mut product, writer) = Product::restore(
            &profile,
            first.as_ref().map(|v| v.slot),
            first.as_ref().map(|v| v.scope),
            first.as_ref().map(|v| v.camera),
        )
        .await
        .map_err(|_| anyhow::anyhow!("workspace unavailable"))?;
        #[cfg(feature = "measure")]
        println!("MEASURE product");
        product.launching = !interrupted;
        product.restore = first.as_ref().map(|v| v.front);
        Ok::<_, anyhow::Error>(Startup {
            storage,
            saved,
            requests,
            updates,
            listener,
            // The app check closes its last window as a person does.
            check: check && !checking,
            marker,
            interrupted,
            profile,
            temp,
            clipboard,
            product,
            writer,
        })
    });

    let application = gpui_platform::application().with_assets(zephium_ui::Assets);
    let links = send.clone();
    application.on_open_urls(move |urls| {
        let request = zephium_host::launch::open(urls);
        #[cfg(target_os = "macos")]
        let request = match (request, link_sender()) {
            (Request::Show(v), Some(app)) if !v.is_empty() => Request::FromApp(v, app),
            (other, _) => other,
        };
        if links.try_send(request).is_err() {
            eprintln!("Couldn’t accept more links.")
        }
    });
    let reopen = send.clone();
    application.on_reopen(move |_| {
        let _ = reopen.try_send(Request::Show(vec![]));
    });
    application.run(move |cx| {
        #[cfg(windows)]
        cx.set_app_identity(zephium_host::launch::bundle_identifier(), "Zephium");
        #[cfg(feature = "measure")]
        println!("MEASURE launched");
        gpui_component::init(cx);
        #[cfg(windows)]
        cx.set_window_appearance(None);
        let appearance = appearance(cx.window_appearance());
        zephium_ui::theme::install(appearance, cx);
        zephium_shell::system::watch(cx);
        // What a check sees is the same on every computer.
        zephium_shell::places::system_is(behind.filter(|_| !checking), cx);
        #[cfg(not(windows))]
        {
            let (decimal, group) = zephium_system::figures();
            zephium_search::write_figures_as(decimal, group);
        }
        zephium_shell::bind_keys(cx);
        #[cfg(target_os = "macos")]
        zephium_shell::install_menus(cx);
        install_actions(cx, send, temporary);
        cx.spawn(async move |cx| {
            let opening = if fresh {
                zephium_host::cards::OpeningWindow::default()
            } else {
                initial.await.unwrap_or_default()
            };
            let options = cx.update(|cx| {
                let frame = opening.frame.as_ref();
                #[cfg(windows)]
                zephium_shell::launcher::wear(&opening.look, frame.map(|w| w.scope.space), cx);
                let mut options = windows::options(frame, None, &[], probe || unseen, cx);
                options.focus &= !background;
                options
            });
            let handle = cx
                .open_window(options, move |window, cx| {
                    window.set_window_title("Zephium");
                    window.on_window_should_close(cx, |_, cx| {
                        cx.quit();
                        false
                    });
                    #[cfg(feature = "measure")]
                    window.on_next_frame(|window, _| {
                        window.on_next_frame(|_, _| println!("MEASURE frame"));
                        window.refresh();
                    });
                    cx.new(|_| Opening::default())
                })
                .await;
            let Ok(handle) = handle else {
                eprintln!("Cannot open the window");
                std::process::exit(1)
            };
            #[cfg(any(feature = "measure", all(debug_assertions, feature = "check-app")))]
            if unseen {
                zephium_shell::launcher::Panel::lay_unseen(handle.into(), cx);
            }
            if !probe && !background && !unseen {
                cx.update(|cx| cx.activate(true));
                #[cfg(windows)]
                let _ = handle.update(cx, |_, window, _| window.activate_window());
            }
            if let Ok(message) = wait.recv().await
                && !retry.is_closed()
            {
                let _ = handle.update(cx, |opening, _, cx| {
                    opening.0 = Some((message, retry.clone()));
                    cx.notify();
                });
                retry.closed().await;
                let _ = handle.update(cx, |opening, _, cx| {
                    opening.0 = None;
                    cx.notify();
                });
            }
            let Ok(Ok(start)) = startup.await else {
                if seen && !temporary {
                    host::platform::startup_error("Zephium couldn’t open your profile. Close any other copy of Zephium and try again.", false);
                }
                eprintln!("Could not open the Zephium profile");
                std::process::exit(1)
            };
            if !matches!(
                handle.update(cx, move |_, window, cx| Desktop::start(
                    start, advisories, window, cx
                )),
                Ok(Ok(()))
            ) {
                eprintln!("Could not start the native page host");
                std::process::exit(1)
            }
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

#[derive(Default)]
struct Opening(Option<(&'static str, async_channel::Sender<()>)>);
impl Render for Opening {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use zephium_ui::{
            parts::{Button, ButtonKind},
            tokens::space,
        };
        let p = cx.look().palette;
        let buttons = self.0.clone().map(|(_, retry)| {
            gpui::div()
                .flex()
                .gap(space::s8())
                .child(Button::new("upgrade-quit", "Quit").on_press(|_, cx| cx.quit()))
                .child(
                    Button::new("upgrade-retry", "Try again")
                        .kind(ButtonKind::Main)
                        .on_press(move |_, _| {
                            let _ = retry.try_send(());
                        }),
                )
        });
        gpui::div()
            .flex_col()
            .gap(space::s16())
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(p.surface.canvas)
            .font_family(text::family())
            .text_step(text::BODY)
            .text_color(p.text.secondary)
            .child(
                self.0
                    .as_ref()
                    .map_or("Opening your workspace…", |(message, _)| *message),
            )
            .children(buttons)
    }
}

struct Startup {
    storage: zephium_host::cards::EngineStorage,
    saved: Vec<SavedWindow>,
    requests: async_channel::Receiver<Request>,
    updates: Option<zephium_host::updates::Session>,
    listener: Option<tokio::task::JoinHandle<()>>,
    check: bool,
    marker: SessionMarker,
    interrupted: bool,
    profile: Profile,
    temp: Option<tempfile::TempDir>,
    clipboard: windows::Kept,
    product: Product,
    writer: Writer,
}

struct App {
    shell: Entity<Shell>,
    host: Rc<RefCell<Host>>,
    writer: Option<Writer>,
    #[cfg(windows)]
    hide: Box<dyn Fn()>,
    live: bool,
    _bounds: Subscription,
    #[cfg(debug_assertions)]
    replay: Option<Task<()>>,
    #[cfg(feature = "measure")]
    measure: Option<Task<()>>,
    #[cfg(all(debug_assertions, feature = "check-app"))]
    check_retry: bool,
    _visibility: Subscription,
    _activation: Subscription,
    quit_when_ready: bool,

    _pictures: Task<()>,

    _appearance: Subscription,
    _look: Subscription,
}

impl App {
    fn bind(
        desktop: Desktop,
        core: &CardHost,
        product: Product,
        writer: &mut Option<Writer>,
        interrupted: bool,
        window: &mut Window,
        cx: &mut gpui::App,
    ) -> Result<Entity<Self>> {
        let (pictures_tx, pictures_rx) = async_channel::bounded(64);
        #[cfg(windows)]
        let hide = Box::new(host::platform::hide_on_close(window)?);
        let host = Rc::new(RefCell::new(product.link.main_thread(
            core.pages(),
            core.search(),
            pictures_tx,
        )?));
        anyhow::ensure!(core.parent(window));
        if window.is_window_active() {
            core.activate();
        }
        Ok(cx.new(|cx: &mut Context<Self>| {
            host.borrow_mut()
                .set_active(window.is_window_active() && window.is_visible());
            let pages = Rc::new(RefCell::new(Surfaces::native(host.clone())));
            let id = window.window_handle();
            desktop.register(core, host.clone(), &pages, window, cx.weak_entity());
            let shell =
                cx.new(|cx| Shell::new(product, pages.clone(), Chrome::native(), window, cx));
            if interrupted {
                tokio::task::spawn_blocking(zephium_host::diagnostics::interrupted);
            }
            #[cfg(all(debug_assertions, feature = "check-app"))]
            zephium_shell::check::windows::opened(id, shell.downgrade(), &pages);
            #[cfg(target_os = "macos")]
            zephium_host::extensions::extension_appearance(cx.look().is_dark());
            let material = zephium_shell::material::Material::install(window);
            #[cfg(feature = "measure")]
            let material = material.map(|value| {
                let value = Rc::new(value);
                if flags().any(|a| a == "--measure-background") {
                    zephium_shell::measure::register(value.clone(), cx);
                }
                value
            });
            zephium_ui::theme::set_material(material.is_some(), cx);
            #[cfg(target_os = "macos")]
            if let Some(material) = &material {
                material.appearance(cx.look().is_dark());
            }
            let look = cx.look();
            shell.update(cx, |s, cx| {
                if interrupted {
                    s.interrupted(cx);
                }
                s.set_look(look, cx);
                if let Some(message) = core.profile().take_site_data_notice() {
                    s.window_failed(message, cx);
                }
            });
            if let Some(outside) = core.outside() {
                shell.update(cx, |s, cx| s.connect_outside(outside, cx));
            }
            let front = desktop.clone();
            let visibility =
                cx.observe_window_visibility(window, move |this, visibility, window, cx| {
                    if !this.live {
                        return;
                    }
                    let visible = visibility.is_visible();
                    #[cfg(target_os = "macos")]
                    if !visible {
                        zephium_host::extensions::extension_window(window, false);
                    }
                    this.host.borrow_mut().visibility(visible);
                    pages.borrow_mut().visibility(visible);
                    this.sync_front(&front, window, cx);
                    if visible {
                        this.shell.update(cx, |_, cx| cx.notify());
                        window.refresh()
                    }
                });
            let active = desktop.clone();
            let activation = cx.observe_window_activation(window, move |this, window, _cx| {
                if !this.live {
                    return;
                }
                this.sync_front(&active, window, _cx);
                #[cfg(debug_assertions)]
                this.try_replay(window, _cx);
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
            let close = desktop.clone();
            window.on_window_should_close(cx, move |_window, cx| {
                if close.request_close(id, cx) {
                    #[cfg(target_os = "macos")]
                    {
                        zephium_host::extensions::extension_window(_window, false);
                        host::platform::hide_on_close(_window);
                    }
                }
                false
            });
            let bounds = cx
                .observe_window_bounds(window, move |_, window, cx| desktop.bounds(id, window, cx));
            let appearance_sub = cx.observe_window_appearance(window, |_, window, cx| {
                let now = zephium_shell::system::appearance(appearance(window.appearance()));
                #[cfg(windows)]
                if cx.look().appearance == now {
                    return;
                }
                zephium_ui::theme::install(now, cx);
            });
            // Every change of the look (appearance, system colours, reduced
            // motion or transparency) reaches the shell from here.
            // The settings tell the shell by themselves, so what the window has
            // is remembered here.
            #[cfg(target_os = "macos")]
            let mut was_dark = cx.look().is_dark();
            let look_sub = cx.observe_global::<zephium_ui::Look>(move |this, cx| {
                let look = cx.look();
                #[cfg(target_os = "macos")]
                if std::mem::replace(&mut was_dark, look.is_dark()) != look.is_dark() {
                    if let Some(material) = &material {
                        material.appearance(look.is_dark());
                    }
                    zephium_host::extensions::extension_appearance(look.is_dark());
                }
                if this.shell.read(cx).look() != look {
                    this.shell.update(cx, |s, cx| s.set_look(look, cx));
                }
            });
            Self {
                shell,
                host,
                quit_when_ready: verifying(),
                writer: writer.take(),
                #[cfg(windows)]
                hide,
                live: true,
                _bounds: bounds,
                #[cfg(debug_assertions)]
                replay: None,
                #[cfg(feature = "measure")]
                measure: None,
                #[cfg(all(debug_assertions, feature = "check-app"))]
                check_retry: false,
                _visibility: visibility,
                _activation: activation,
                _pictures: pictures,
                _appearance: appearance_sub,
                _look: look_sub,
            }
        }))
    }

    // Becoming key and becoming visible arrive in either order.
    fn sync_front(&mut self, desktop: &Desktop, window: &mut Window, cx: &mut Context<Self>) {
        let front = window.is_window_active() && window.is_visible();
        self.host.borrow_mut().set_active(front);
        desktop.moved_front(window.window_handle(), cx);
        if front {
            #[cfg(target_os = "macos")]
            zephium_host::extensions::extension_window(window, true);
            desktop.focus(window.window_handle());
            self.shell.update(cx, |s, cx| {
                s.activated(cx);
                s.work_ready(window, cx)
            });
        }
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        zephium_shell::request_quit(cx);
    }
    #[cfg(debug_assertions)]
    fn try_replay(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if self.replay.is_some() || !self.live {
            return;
        }
        #[cfg(feature = "check-app")]
        if flags().any(|a| a == "--check-app") {
            // The journey is walked from the first window only.
            if zephium_shell::check::windows::asked() || !zephium_shell::check::is_first(_window) {
                return;
            }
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

    fn ready(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.host.borrow().core.ready() {
            return;
        }
        if self.quit_when_ready {
            self.close(cx);
            return;
        }
        #[cfg(all(windows, feature = "measure"))]
        if self.measure.is_none() && std::env::var_os("ZEPHIUM_MEASURE_PAIR").is_some() {
            println!("MEASURE policy_ready");
        }
        self.shell.update(cx, |s, cx| s.work_ready(window, cx));
        window.refresh();
        #[cfg(feature = "measure")]
        self.measure(window, cx);
        #[cfg(windows)]
        Desktop::launcher_after_ready(window, cx);
        #[cfg(debug_assertions)]
        self.try_replay(window, cx);
    }

    fn event(&mut self, event: Event, window: &mut Window, cx: &mut Context<Self>) {
        if !self.live {
            return;
        }
        let event = match event {
            Event::Page(event) => event,
            Event::Outside(permission) => {
                self.shell.update(cx, |s, cx| s.ask_outside(permission, cx));
                return;
            }
            Event::Panel(_) => {
                self.host.borrow_mut().core.panel();
                return;
            }
            Event::SignIn(_) => {
                self.host.borrow_mut().core.sign_in_word();
                return;
            }
            Event::Expire => {
                self.shell.update(cx, |s, cx| s.expire_outside(cx));
                self.host.borrow_mut().core.expire();
                self.host.borrow_mut().rest_documents(false);
                return;
            }
            #[cfg(windows)]
            Event::Pressure(_) => return, // Handled across all windows in Desktop::route.
            #[cfg(target_os = "macos")]
            Event::Pressure(level) => {
                self.host.borrow_mut().save_positions();
                self.host.borrow_mut().core.pressure(level);
                if level != zephium_core::ports::engine::MemoryPressure::Normal {
                    self.host.borrow_mut().rest_documents(true);
                }
                return;
            }
            Event::Downloads(_, update) => {
                self.shell.update(cx, |_, cx| {
                    cx.emit(zephium_shell::pages::DownloadProgress(update));
                    cx.notify()
                });
                return;
            }
            Event::ProfileFailed(_) => return,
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
            EngineEvent::ContentRulesSettled { profile, .. } => {
                self.ready(window, cx);
                self.shell
                    .update(cx, |s, cx| s.site_rules_settled(profile, cx));
            }
            EngineEvent::ProfileRestartRequired { .. } => (),
            EngineEvent::ShortcutPressed { item, command, at } => {
                self.shell
                    .update(cx, |s, cx| s.page_keys(item, &command, at, window, cx));
            }
            EngineEvent::ShortcutReleased { pressed, at, .. } => {
                self.shell
                    .update(cx, |s, cx| s.page_key_up(pressed, at, cx));
            }
            event => {
                let out = self.host.borrow_mut().event(event);
                if self.host.borrow_mut().take_refresh() {
                    window.refresh()
                }
                self.deliver(out, window, cx);
            }
        }
    }

    fn deliver(&mut self, events: Vec<PageEvent>, window: &mut Window, cx: &mut Context<Self>) {
        if !self.live {
            return;
        }
        if self.shell.read(cx).has_page_notices() {
            self.shell.update(cx, |s, cx| s.prune_notices(cx));
        }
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

#[cfg(target_os = "macos")]
fn link_sender() -> Option<zephium_host::profiles::LinkSource> {
    use objc2_app_kit::{NSApplicationActivationPolicy, NSRunningApplication};
    let event =
        objc2_foundation::NSAppleEventManager::sharedAppleEventManager().currentAppleEvent()?;
    // SAFETY: public NSAppleEventDescriptor selectors. AEEventID and
    // AEKeyword are UInt32. keySenderPIDAttr is a read-only event attribute.
    let sender: Option<objc2::rc::Retained<objc2_foundation::NSAppleEventDescriptor>> = unsafe {
        let kind: u32 = objc2::msg_send![&*event, eventID];
        if kind != u32::from_be_bytes(*b"GURL") {
            return None;
        }
        objc2::msg_send![&*event,attributeDescriptorForKeyword:u32::from_be_bytes(*b"spid")]
    };
    let pid = sender?.int32Value();
    if pid <= 0 || pid as u32 == std::process::id() {
        return None;
    }
    let app = NSRunningApplication::runningApplicationWithProcessIdentifier(pid)?;
    if app.activationPolicy() != NSApplicationActivationPolicy::Regular {
        return None;
    }
    let bundle = app.bundleIdentifier()?.to_string();
    let name = app.localizedName()?.to_string();
    Some(zephium_host::profiles::LinkSource::App { bundle, name })
}

fn install_actions(cx: &mut gpui::App, send: async_channel::Sender<Request>, temporary: bool) {
    Shell::install_links(send.clone(), cx);
    use gpui::MenuItem;
    use zephium_shell::actions::{
        CloseProfile, CloseWindow, NewWindow, OpenProfile, PrivateWindow, ProfileWindow,
    };
    let new = send.clone();
    cx.on_action(move |_: &NewWindow, cx| {
        let _ = new.try_send(cx.active_window().map_or(Request::NewWindow, |w| {
            Request::NewWindowFrom(w.window_id().as_u64())
        }));
    });
    let private = send.clone();
    cx.on_action(move |_: &PrivateWindow, cx| {
        let _ = private.try_send(Request::Private(
            cx.active_window().map(|w| w.window_id().as_u64()),
        ));
    });
    let profile = send.clone();
    cx.on_action(move |_: &ProfileWindow, cx| {
        let _ = profile.try_send(Request::OtherProfile(
            cx.active_window().map(|w| w.window_id().as_u64()),
        ));
    });

    let front = |cx: &gpui::App| cx.active_window().map(|w| w.window_id().as_u64());
    let open = send.clone();
    cx.on_action(move |a: &OpenProfile, cx| {
        let _ = open.try_send(Request::Profile(front(cx), a.0));
    });
    let close = send.clone();
    cx.on_action(move |a: &CloseProfile, _| {
        let _ = close.try_send(Request::CloseProfile(Some(a.asks), a.profile));
    });

    cx.bind_keys([
        gpui::KeyBinding::new(
            if cfg!(windows) {
                "ctrl-shift-w"
            } else {
                "cmd-shift-w"
            },
            CloseWindow,
            None,
        ),
        gpui::KeyBinding::new(
            if cfg!(windows) { "ctrl-n" } else { "cmd-n" },
            NewWindow,
            None,
        ),
        gpui::KeyBinding::new(
            if cfg!(windows) {
                "ctrl-shift-n"
            } else {
                "cmd-shift-n"
            },
            PrivateWindow,
            None,
        ),
        gpui::KeyBinding::new(
            if cfg!(windows) {
                "ctrl-alt-n"
            } else {
                "cmd-alt-n"
            },
            ProfileWindow,
            None,
        ),
    ]);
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

/// The one check whose profile stays, in a home the script made for it.
fn lasting(checking: bool) -> Result<bool> {
    let asked = cfg!(all(
        target_os = "macos",
        debug_assertions,
        feature = "check-app"
    )) && checking
        && std::env::var("ZEPHIUM_CHECK_ONLY").as_deref() == Ok("lasts");
    if asked {
        let home = std::env::home_dir().unwrap_or_default().canonicalize()?;
        anyhow::ensure!(
            home.starts_with(std::env::temp_dir().canonicalize()?),
            "never in the person's own home"
        );
    }
    Ok(asked)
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
        .is_some_and(|s| s.to_string() == zephium_host::launch::bundle_identifier());
    #[cfg(windows)]
    return std::env::current_exe()
        .is_ok_and(|exe| exe.with_file_name("zephium.identity").is_file());
}
