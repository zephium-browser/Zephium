use super::*;
use zephium_host::{browser, Config, Event, Host, Presentation, Projection};
use zephium_ipc::{ItemsState, OperationOutcome, TabView};

pub struct Shell {
    host: Option<(Host, Dispatcher)>,
    address: Entity<address::Address>,
    active: Option<TabView>,
    revision: String,
    pending: Option<Presentation>,
    error: Option<&'static str>,
    started: bool,
    _subscriptions: Vec<Subscription>,
    _events: Task<()>,
    closing: Option<Task<()>>,
}

impl Shell {
    pub fn new(
        temp: tempfile::TempDir,
        profile_dir: zephium_host::ProfileDirectory,
        advisories: RuntimeSecurityAdvisories,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Self> {
        let (dispatcher, dispatch) = Dispatcher::new(cx, temp);
        let (host, rx) = Host::start(Config {
            profile_dir,
            dispatch,
            advisories,
            window,
        })?;
        let events = cx.spawn_in(window, async move |weak, cx| {
            while let Ok(event) = rx.recv().await {
                if weak
                    .update_in(cx, |this, window, cx| this.event(event, window, cx))
                    .is_err()
                {
                    return;
                }
            }
            let _ = weak.update(cx, |this, cx| this.close(cx));
        });
        let weak = cx.weak_entity();
        window.on_window_should_close(cx, move |_, cx| {
            weak.update(cx, |this, cx| this.close(cx)).is_err()
        });
        let subscriptions = vec![
            cx.observe_window_bounds(window, |this, w, _| this.layout(w)),
            cx.observe_window_visibility(window, |this, _, w, _| this.layout(w)),
            cx.observe_window_activation(window, |this, w, _| this.layout(w)),
            cx.on_app_quit(|this, cx| {
                let stop = this.stop(cx);
                let closing = this.closing.take();
                async move {
                    if let Some(task) = stop.or(closing) {
                        task.await;
                    }
                }
            }),
        ];
        Ok(Self {
            host: Some((host, dispatcher)),
            address: cx.new(|cx| address::Address::new(cx)),
            active: None,
            revision: String::new(),
            pending: None,
            error: None,
            started: false,
            _events: events,
            _subscriptions: subscriptions,
            closing: None,
        })
    }

    fn stop(&mut self, cx: &mut Context<Self>) -> Option<Task<()>> {
        let (host, dispatcher) = self.host.take()?;
        self.pending.take();
        let executor = cx.background_executor().clone();
        Some(cx.spawn(async move |_, _| dispatcher.shutdown_host(host, executor).await))
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        if let Some(task) = self.stop(cx) {
            self.closing = Some(cx.spawn(async move |_, cx| {
                task.await;
                cx.update(|cx| cx.quit());
            }));
        }
    }

    fn client(&self) -> Option<zephium_host::Client> {
        self.host.as_ref()?.0.client()
    }
    fn layout(&self, window: &Window) {
        if let Some(client) = self.client() {
            let size = window.viewport_size();
            client.set_window_size(zephium_core::geometry::Size {
                width: f32::from(size.width).into(),
                height: f32::from(size.height).into(),
            });
            client.set_visible(window.is_visible());
            client.set_focused(window.is_window_active());
        }
    }

    fn edit(&self, w: &mut Window, cx: &mut Context<Self>) {
        self.address.update(cx, |field, cx| {
            field.focus.focus(w, cx);
            field.select(w, cx);
        });
    }
    fn navigate(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(client) = self.client() else { return };
        let input = self.address.read(cx).text.clone();
        let accepted = if let Some(tab) = &self.active {
            browser::tabs_navigate(&client, tab.id.clone(), input).accepted
        } else {
            zephium_core::navigation::web_address(&input).is_some_and(|url| {
                browser::browser_open_url(&client, url.to_string(), true).accepted
            })
        };
        self.error = (!accepted).then_some("Address refused");
        if accepted {
            w.blur(cx);
        }
        cx.notify();
    }

    fn items(&mut self, items: ItemsState, w: &mut Window, cx: &mut Context<Self>) -> bool {
        if items.projection_revision < self.revision {
            return false;
        }
        self.revision = items.projection_revision;
        let active = items
            .tabs
            .into_iter()
            .find(|t| Some(&t.id) == items.active.as_ref());
        self.apply(active, w, cx);
        true
    }
    fn apply(&mut self, tab: Option<TabView>, w: &mut Window, cx: &mut Context<Self>) {
        if self.active != tab {
            self.pending.take();
            self.address.update(cx, |field, cx| {
                field.commit(
                    tab.as_ref()
                        .and_then(|t| t.url.as_deref())
                        .unwrap_or_default(),
                    w,
                    cx,
                )
            });
            self.active = tab;
            cx.notify();
        }
    }
    fn run_shortcut(&mut self, command: &str, w: &mut Window, cx: &mut Context<Self>) {
        match zephium_core::commands::runs_as(command) {
            "url.focus" => self.edit(w, cx),
            "browser.quit" => self.close(cx),
            id => {
                if let (Some(client), Some(spec)) = (self.client(), zephium_core::commands::get(id))
                {
                    client.command(spec);
                }
            }
        }
    }

    fn event(&mut self, event: Event, w: &mut Window, cx: &mut Context<Self>) {
        if self.host.is_none() {
            return;
        }
        match event {
            Event::Terminal(_) | Event::StartupFailed => {
                eprintln!("Browser services stopped");
                self.close(cx);
            }
            Event::Shortcut { item, command }
                if self
                    .active
                    .as_ref()
                    .is_some_and(|tab| tab.id == item.to_string()) =>
            {
                self.run_shortcut(&command, w, cx);
            }
            Event::ExtensionMenu { profile, command }
                if self
                    .client()
                    .is_some_and(|client| client.scope().profile_id == profile.to_string()) =>
            {
                self.run_shortcut(&command, w, cx);
            }
            Event::Projection(p) => match *p {
                Projection::Items(items) => {
                    if !self.items(items, w, cx) {
                        return;
                    }
                    if !self.started
                        && let Some(client) = self.client()
                    {
                        self.started = true;
                        self.layout(w);
                        let urls = std::env::args_os()
                            .skip(1)
                            .filter_map(|s| s.into_string().ok());
                        if !client.external_links(urls) && self.active.is_none() {
                            browser::browser_open_url(
                                &client,
                                "https://www.rust-lang.org/".into(),
                                true,
                            );
                        }
                    }
                }
                Projection::Tab(t)
                    if self.active.as_ref().is_some_and(|a| {
                        a.id == t.id && a.projection_revision <= t.projection_revision
                    }) =>
                {
                    self.apply(Some(t), w, cx)
                }
                Projection::OperationProcessed(op) => {
                    if let Some(client) = self.client() {
                        client.acknowledge(&op.operation_id);
                    }
                    if matches!(
                        op.outcome,
                        OperationOutcome::NativeAdmissionFailed | OperationOutcome::Rejected
                    ) {
                        self.error = Some("Browser operation refused");
                        cx.notify();
                    }
                }
                Projection::UiCommand(id) if id == "url.focus" => self.edit(w, cx),
                _ => {}
            },
            Event::Present(request, receipt)
                if !request.settings_visible
                    && request.active == Some(request.id)
                    && request.tab.id == request.id.to_string()
                    && request.tab.url.as_ref() == Some(&request.url)
                    && self.active.as_ref().is_some_and(|t| {
                        t.id == request.tab.id
                            && t.projection_revision <= request.tab.projection_revision
                    }) =>
            {
                self.apply(Some(request.tab), w, cx);
                self.pending = Some(receipt);
                cx.notify();
            }
            Event::Restore { items, receipt, .. } => {
                if self.items(*items, w, cx) {
                    self.pending = Some(receipt);
                    cx.notify();
                }
            }
            _ => {}
        }
    }
}

impl Render for Shell {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tab = self.active.clone();
        let revision = self.revision.clone();
        let weak = cx.weak_entity();
        let receipt = self.pending.take();
        div()
            .size_full()
            .bg(rgb(0xf4f5f8))
            .text_color(rgb(0x202c42))
            .text_sm()
            .on_action(cx.listener(|this, _: &FocusAddress, w, cx| this.edit(w, cx)))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, w, cx| {
                if this.address.read(cx).focus.is_focused(w) {
                    match event.keystroke.key.as_str() {
                        "enter" => this.navigate(w, cx),
                        "escape" => w.blur(cx),
                        _ => {}
                    }
                }
            }))
            .child(
                div()
                    .w(px(288.))
                    .p_4()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child("Zephium")
                    .child(div().flex().child(self.address.clone()))
                    .child(
                        div()
                            .truncate()
                            .child(tab.as_ref().and_then(|t| t.url.clone()).unwrap_or_default()),
                    )
                    .child(
                        div()
                            .truncate()
                            .child(tab.as_ref().map(|t| t.title.clone()).unwrap_or_default()),
                    )
                    .child(self.error.unwrap_or("Temporary session")),
            )
            .when_some(receipt, |root, receipt| {
                root.child(
                    canvas(
                        |_, _, _| {},
                        move |_, _, window, _| {
                            window.on_next_frame(move |w, cx| {
                                let shown = w.is_visible()
                                    && weak
                                        .read_with(cx, |this, _| {
                                            this.host.is_some()
                                                && this.revision == revision
                                                && this.active == tab
                                                && this.pending.is_none()
                                        })
                                        .unwrap_or(false);
                                receipt.complete(shown);
                            });
                        },
                    )
                    .absolute()
                    .size_full(),
                )
            })
    }
}
