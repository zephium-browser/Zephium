mod address;
mod dispatch;
#[cfg(target_os = "macos")]
#[path = "macos.rs"]
mod platform;
#[cfg(target_os = "windows")]
#[path = "windows.rs"]
mod platform;
mod screen;
mod shell;

struct Root(AnyView);
impl Render for Root {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.0.clone()
    }
}

use anyhow::{ensure, Context as _, Result};
use dispatch::Dispatcher;
use gpui::{prelude::*, *};
use raw_window_handle::HasWindowHandle;
use std::{sync::Arc, time::Instant};
use zephium_core::{
    blocker::{ContentPolicyGeneration, ContentRuleDigest, ContentRules},
    geometry::Rect,
    ids::{ItemId, ProfileId},
    ports::engine::{
        ContentRuleSettlement, Engine, EngineEvent, NativeDispatch, NavigationPresentationId,
        Partition, Shortcut, UserContent, UserContentGeneration,
    },
    runtime_security::RuntimeSecurityAdvisories,
};
use zephium_engine::{InitialUserContent, WebviewEngine};
use zephium_page_surface::{FocusAddress, PageSurface, Reveal, Surface, TogglePanel};

struct Page {
    id: ItemId,
    surface: Surface,
    url: String,
    title: String,
    pending: Option<Reveal>,
    revision: u64,
    navigation: Option<NavigationPresentationId>,
}

struct Browser {
    profile: ProfileId,
    engine: Arc<WebviewEngine>,
    dispatcher: Option<Dispatcher>,
    request: u64,
    _quit: Subscription,
    pages: Vec<Page>,
    ready: bool,
    address: Entity<address::Address>,
    panel: bool,
    changed: Instant,
    lab: bool,
    error: Option<&'static str>,
    closing: Option<Task<()>>,
    _events: Task<()>,
    _visibility: Subscription,
}

fn main() -> Result<()> {
    let lab = std::env::args_os().any(|arg| arg == "--lab");
    let runtime = lab
        .then(|| {
            tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .thread_stack_size(16 * 1024 * 1024)
                .build()
        })
        .transpose()?;
    let _guard = runtime.as_ref().map(|r| r.enter());
    let advisories = platform::enforce_runtime_security_floor().map_err(anyhow::Error::msg)?;
    let mut builder = tempfile::Builder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(std::fs::Permissions::from_mode(0o700));
    }
    let temp = builder.prefix("zephium-two-").tempdir()?;
    let profile = zephium_host::ProfileDirectory::temporary(&temp)?;

    gpui_platform::application().run(move |cx| {
        let (location, panel) = if cfg!(target_os = "macos") {
            ("cmd-l", "cmd-b")
        } else {
            ("ctrl-l", "ctrl-b")
        };
        cx.bind_keys([
            KeyBinding::new(location, FocusAddress, None),
            KeyBinding::new(panel, TogglePanel, None),
        ]);
        let options = WindowOptions {
            titlebar: Some(TitlebarOptions {
                appears_transparent: true,
                traffic_light_position: Some(point(px(18.), px(22.))),
                ..Default::default()
            }),
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                None,
                size(px(1200.), px(800.)),
                cx,
            ))),
            window_min_size: Some(size(px(860.), px(550.))),
            ..Default::default()
        };
        let open = cx.open_window(options, move |window, cx| {
            window.set_window_title(if lab {
                "Zephium  ·  Surface lab"
            } else {
                "Zephium"
            });
            let content: AnyView = if lab {
                cx.new(
                    |cx| match Browser::new(true, temp, advisories, window, cx) {
                        Ok(browser) => browser,
                        Err(_) => {
                            eprintln!("Could not initialise the native page host");
                            std::process::exit(1)
                        }
                    },
                )
                .into()
            } else {
                cx.new(
                    |cx| match shell::Shell::new(temp, profile, advisories, window, cx) {
                        Ok(shell) => shell,
                        Err(_) => {
                            eprintln!("Could not initialise the browser services");
                            std::process::exit(1)
                        }
                    },
                )
                .into()
            };
            cx.new(|_| Root(content))
        });
        cx.spawn(async move |cx| {
            if open.await.is_err() {
                eprintln!("Cannot open the browser window");
                cx.update(|cx| cx.quit());
            } else {
                cx.update(|cx| cx.activate(true));
            }
        })
        .detach();
    });

    Ok(())
}

impl Browser {
    fn new(
        lab: bool,
        temp: tempfile::TempDir,
        advisories: RuntimeSecurityAdvisories,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Self> {
        zephium_page_surface::configure_frame(window)?;
        let root = temp.path().to_owned();
        let (dispatcher, dispatch) = Dispatcher::new(cx, temp);
        let (tx, rx) = async_channel::bounded(256);
        let engine = Arc::new(
            zephium_engine::install(
                window.window_handle()?.as_raw(),
                dispatch,
                root,
                advisories,
                InitialUserContent::new(
                    UserContentGeneration::new(1).context("generation")?,
                    UserContent {
                        scripts: vec![],
                        styles: vec![],
                    },
                ),
                move |event| {
                    use EngineEvent::*;
                    if matches!(
                        &event,
                        ContentRulesSettled { .. }
                            | PresentationPending { .. }
                            | PresentationReady { .. }
                            | UrlChanged { .. }
                            | TitleChanged { .. }
                            | ViewCreationFailed { .. }
                            | Crashed { .. }
                            | NavigationFailureReported { .. }
                            | NavigationFailed { .. }
                            | ShortcutPressed { .. }
                            | ProfileProcessExited { .. }
                    ) && tx.try_send(event).is_err()
                    {
                        tx.close();
                    }
                },
                |_| {
                    eprintln!("Native page security boundary failed");
                    std::process::abort();
                },
            )
            .map_err(anyhow::Error::msg)?,
        );
        let profile = ProfileId::generate();
        let mut pages = Vec::new();
        for stage in 1..=if lab { 2 } else { 1 } {
            let id = ItemId::generate();
            let surface = Surface::attach(engine.clone(), stage, id, window, cx)?;
            surface.reserve::<FocusAddress>();
            surface.reserve::<TogglePanel>();
            pages.push(Page {
                id,
                surface,
                url: String::new(),
                title: String::new(),
                pending: None,
                revision: 0,
                navigation: None,
            });
        }
        let address = cx.new(|cx| address::Address::new(cx));
        let events = cx.spawn_in(window, async move |weak, cx| {
            while let Ok(event) = rx.recv().await {
                if weak
                    .update_in(cx, |this, window, cx| this.event(event, window, cx))
                    .is_err()
                {
                    return;
                }
            }
            let _ = weak.update_in(cx, |this, _, cx| this.close(cx));
        });
        let weak = cx.weak_entity();
        window.on_window_should_close(cx, move |_, cx| {
            weak.update(cx, |this, cx| this.close(cx)).is_err()
        });
        let visibility = cx.observe_window_visibility(window, |this, visibility, _, cx| {
            if !visibility.is_visible() && this.dispatcher.is_some() {
                for page in &mut this.pages {
                    page.revision = page.revision.saturating_add(1);
                    if page.surface.hide().is_err() {
                        this.error = Some("Page layout refused");
                    }
                }
            }
            cx.notify();
        });
        engine.set_shortcuts(
            [("address", b'L'), ("panel", b'B')]
                .into_iter()
                .map(|(id, key)| Shortcut {
                    id: id.into(),
                    ctrl: true,
                    shift: false,
                    alt: false,
                    key: u32::from(key),
                })
                .collect(),
        );
        ensure!(
            engine.install_content_rules(
                profile,
                ContentPolicyGeneration::new(1).context("generation")?,
                ContentRules::allow_all(ContentRuleDigest::from_bytes([0; 32]))
            ) == NativeDispatch::Scheduled
        );
        Ok(Self {
            profile,
            engine,
            dispatcher: Some(dispatcher),
            request: 0,
            _quit: cx.on_app_quit(|this, _| {
                let stop = this
                    .dispatcher
                    .take()
                    .map(|d| d.shutdown(this.engine.clone()));
                let closing = this.closing.take();
                // GPUI drops the window before it polls the quit handlers.
                // Keep the engine's raw stage parents alive through the drain.
                let pages = std::mem::take(&mut this.pages);
                async move {
                    if let Some(stop) = stop {
                        stop.await;
                    }
                    if let Some(closing) = closing {
                        closing.await;
                    }
                    drop(pages);
                }
            }),
            pages,
            ready: false,
            address,
            panel: lab,
            lab,
            changed: Instant::now(),
            error: None,
            closing: None,
            _events: events,
            _visibility: visibility,
        })
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        let Some(dispatcher) = self.dispatcher.take() else {
            return;
        };
        let stop = dispatcher.shutdown(self.engine.clone());
        self.closing = Some(cx.spawn(async move |_, cx| {
            stop.await;
            cx.update(|cx| cx.quit());
        }));
    }

    fn event(&mut self, event: EngineEvent, window: &mut Window, cx: &mut Context<Self>) {
        use EngineEvent::*;
        if self.dispatcher.is_none() {
            return;
        }
        match event {
            ContentRulesSettled {
                profile,
                requested,
                settlement,
            } if profile == self.profile && !self.ready => {
                if !matches!(
                    settlement,
                    ContentRuleSettlement::Applied { generation } if generation == requested
                ) {
                    self.error = Some("Page policy unavailable");
                } else {
                    self.ready = true;
                    for (i, page) in self.pages.iter().enumerate() {
                        let initial = if i == 0 {
                            "https://www.rust-lang.org/"
                        } else {
                            "https://www.wikipedia.org/"
                        };
                        if !self.engine.create_view(
                            page.id,
                            Partition::Ephemeral(profile),
                            initial,
                            Rect::new(0., 0., 960., 720.),
                        ) {
                            self.error = Some("Page creation refused");
                        }
                    }
                }
            }
            UrlChanged { id, url } => {
                if let Some(page) = self.pages.iter_mut().find(|p| p.id == id) {
                    if page.url != url {
                        page.pending = None;
                        page.revision = page.revision.saturating_add(1);
                        page.title.clear();
                    }
                    page.url = url;
                    if id == self.pages[0].id {
                        self.address
                            .update(cx, |field, cx| field.commit(&self.pages[0].url, window, cx));
                    }
                }
            }
            TitleChanged { id, title } => {
                if let Some(page) = self.pages.iter_mut().find(|p| p.id == id) {
                    page.revision = page.revision.saturating_add(1);
                    page.title = title
                        .chars()
                        .filter(|c| !c.is_control())
                        .take(100)
                        .collect();
                }
            }
            PresentationPending {
                id,
                navigation,
                url,
            }
            | PresentationReady {
                id,
                navigation,
                url,
            } => {
                if let Some(page) = self
                    .pages
                    .iter_mut()
                    .find(|p| p.id == id && p.url == url && !url.is_empty())
                {
                    if page.navigation != Some(navigation) {
                        page.title.clear();
                        page.navigation = Some(navigation);
                    }
                    page.revision = page.revision.saturating_add(1);
                    page.pending = Some(Reveal::new(id, navigation, url, page.revision, None));
                    self.error = None;
                }
            }
            ShortcutPressed { command, .. } if command == "address" => self.edit(window, cx),
            ShortcutPressed { command, .. } if command == "panel" => self.toggle(cx),
            ProfileProcessExited { .. } | ViewCreationFailed { .. } | Crashed { .. } => {
                self.error = Some("Page process unavailable")
            }
            NavigationFailed { request, .. } if request.0 != self.request => return,
            NavigationFailureReported { .. } | NavigationFailed { .. } => {
                self.error = Some("Could not load this address")
            }
            _ => return,
        }
        cx.notify();
    }

    fn edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.address.update(cx, |field, cx| {
            self.pages[0].surface.blur(&field.focus, window, cx);
            field.select(window, cx);
        });
    }

    fn toggle(&mut self, cx: &mut Context<Self>) {
        if self.lab {
            self.panel = !self.panel;
            self.changed = Instant::now();
            cx.notify();
        }
    }
}
