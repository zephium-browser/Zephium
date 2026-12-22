//! Controls belonging to the current address, and native access decisions.
use super::{places::SettingsGroup, Shell};
use crate::model::{Ask, CardId};
use gpui::{
    div, Anchor, AnyElement, Bounds, Context, InteractiveElement, IntoElement, ParentElement,
    Pixels, Styled, Window,
};
use std::sync::Arc;
use zephium_core::{
    extensions::*,
    geometry::Rect,
    ports::engine::{Engine, WebExtensionAccessRequest},
};
use zephium_host::extensions::{ExtensionAsk, SiteAccess};
use zephium_ui::{
    parts::{Body, Button, ButtonSize, Lead, Menu, MenuItem, Opens},
    sign::Sign,
    tokens::size,
};

type Mark = std::rc::Rc<std::cell::Cell<Option<Rect>>>;

fn at_button(button: impl IntoElement, anchor: Mark) -> impl IntoElement {
    div().relative().flex_none().child(button).child(
        gpui::canvas(
            |_, _, _| (),
            move |bounds, _, _, _| anchor.set(Some(crate::pages::rect(bounds))),
        )
        .absolute()
        .inset_0(),
    )
}

// A window may close before its native prompt or card creation completes.
struct Decision<T: Default>(Option<Box<dyn FnOnce(T)>>);

impl<T: Default> Decision<T> {
    fn answer(mut self, value: T) {
        if let Some(reply) = self.0.take() {
            reply(value)
        }
    }
}

impl<T: Default> Drop for Decision<T> {
    fn drop(&mut self) {
        if let Some(reply) = self.0.take() {
            reply(T::default())
        }
    }
}

#[derive(Default)]
pub(super) struct Services {
    #[cfg(all(debug_assertions, feature = "check-app"))]
    pub(super) pin: super::check::Target,
    #[cfg(all(debug_assertions, feature = "check-app"))]
    pub(super) speaker: super::check::Target,
    #[cfg(all(debug_assertions, feature = "check-app"))]
    pub(super) player_open: std::rc::Rc<std::cell::Cell<bool>>,
    #[cfg(all(debug_assertions, feature = "check-app"))]
    pub(super) popup: Option<(ExtensionRuntimeInstance, zephium_core::ids::ItemId)>,
    icons: Vec<(ExtensionActionIcon, Arc<gpui::RenderImage>)>,
    /// Where a popup hangs: each pinned button, and the list for the others.
    anchors: Vec<(Option<zephium_core::ids::ExtensionInstallId>, Mark)>,
    closing: Vec<(ExtensionBrowserRequestId, CardId)>,
    /// How many pages an extension closed, until the person was told.
    put_away: usize,
    consent: Option<Consent>,
    actions: Option<Arc<ExtensionActionSnapshot>>,
    pub(super) store: super::store_page::StorePage,
}

struct Consent {
    request: u64,
    title: String,
    details: String,
    allow: bool,
    valid: Box<dyn Fn(&Shell) -> bool>,
    reply: Decision<bool>,
    _expiry: gpui::Task<()>,
}

impl Shell {
    /// Extensions learn what is open whatever the window shows: a page, the
    /// canvas or a page of their own.
    pub(super) fn tell_extensions(&mut self) {
        self.offer_in_store(self.open_page_id());
        self.services.actions = None;
        let Some(main) = self.pages.borrow().main.clone() else {
            return;
        };
        let Some(view) = &self.everyday.view else {
            return;
        };
        let any = view.extensions.value.installed.iter().any(|e| e.enabled);
        let page = self.open_page_id().filter(|_| any);
        self.services.actions = main.borrow_mut().update_extensions(page, any);
    }

    pub(super) fn extension_buttons(
        &mut self,
        bounds: Bounds<Pixels>,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let view = &self.everyday.view.as_ref()?.extensions;
        let installed = &view.value.installed;
        let card = self
            .open_page_id()
            .filter(|_| installed.iter().any(|e| e.enabled));
        let snapshot = self.services.actions.clone();
        let id = card?;
        let site = self
            .page_state(id)
            .and_then(|s| url::Url::parse(&s.url).ok())
            .and_then(|u| u.host_str().map(str::to_owned));
        let mut entries = Vec::new();
        // The field also listens for a press. Only the button should arm a click.
        let mut buttons = div()
            .flex()
            .flex_none()
            .items_center()
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation());
        let mut pins = 0;
        let menu_anchor = Mark::default();
        let limit =
            usize::from(f32::from(bounds.size.width) >= f32::from(size::field_closed())) + 1;
        let mut marks = Vec::new();
        let mut anchors = vec![(None, menu_anchor.clone())];
        for (i, e) in installed.iter().enumerate().filter(|(_, e)| e.enabled) {
            let install = e.install;
            let mut rows = Vec::new();
            if let Some(snapshot) = &snapshot
                && let Some(action) = snapshot
                    .actions()
                    .iter()
                    .find(|a| a.runtime().install_id() == install)
            {
                let snapshot = snapshot.clone();
                let action = action.clone();
                let name = if action.badge().is_empty() {
                    e.name.clone()
                } else {
                    format!("{} · {}", e.name, action.badge())
                };
                let mut run = MenuItem::new(("extension-run", i), name.clone());
                let enabled = action.is_enabled();
                let mut pin = Button::icon(("extension-action", i), Sign::Case, name)
                    .size(ButtonSize::Small)
                    .disabled(!enabled);
                if e.pinned
                    && pins < limit
                    && let Some(icon) = action.icon()
                {
                    let mark = self
                        .services
                        .icons
                        .iter()
                        .find(|(k, _)| k == icon)
                        .map(|(_, image)| image.clone())
                        .or_else(|| crate::media::extension_mark(icon));
                    if let Some(image) = mark {
                        pin = pin.image(image.clone());
                        marks.push((icon.clone(), image));
                    }
                }
                let pinned_anchor = Mark::default();
                if enabled {
                    let invoke = |anchor: Mark| {
                        let action = action.clone();
                        let snapshot = snapshot.clone();

                        move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
                            #[cfg(all(debug_assertions, feature = "check-app"))]
                            {
                                this.services.popup = Some((action.runtime(), snapshot.tab()));
                            }
                            if this.open_page_id() != Some(id) {
                                return;
                            }
                            // The transient popup returns focus to its previous owner.
                            this.return_focus(window, cx);
                            let main = this.pages.borrow().main.clone();
                            if !main.is_some_and(|m| {
                                let mut m = m.borrow_mut();
                                anchor.get().is_some_and(|at| {
                                    m.engine.set_parent(window)
                                        && m.invoke_extension(&snapshot, &action, at)
                                })
                            }) {
                                this.notice("This page changed. Try the extension again.", cx)
                            }
                        }
                    };
                    pin = pin.on_press(self.on_shell(cx, invoke(pinned_anchor.clone())));
                    run = run.on_press(self.on_shell(cx, invoke(menu_anchor.clone())));
                }
                if e.pinned && pins < limit {
                    #[cfg(all(debug_assertions, feature = "check-app"))]
                    let pin = super::check::locate(pin, self.services.pin.clone());
                    anchors.push((Some(install), pinned_anchor.clone()));
                    buttons = buttons.child(at_button(pin, pinned_anchor));
                    pins += 1;
                }
                rows.push(run);
            }
            let pinned = e.pinned;
            rows.push(
                MenuItem::new(
                    ("extension-toggle", i),
                    if pinned {
                        "Unpin"
                    } else {
                        "Pin beside address"
                    },
                )
                .sign(Sign::Pin)
                .on_press(self.on_shell(cx, move |this, _, cx| {
                    this.extend(ExtensionAsk::Pin(install, !pinned), cx)
                })),
            );
            if let Some(site) = site
                .as_ref()
                .filter(|s| zephium_host::extensions::requested(&e.hosts, s))
            {
                let mut sites = match &e.access {
                    SiteAccess::Sites { sites } => sites.clone(),
                    _ => vec![],
                };
                let has = sites.contains(site);
                let label = if has {
                    sites.retain(|s| s != site);
                    format!("Remove {site} and subdomains")
                } else {
                    sites.push(site.clone());
                    if e.access == SiteAccess::All {
                        format!("Limit to {site} and subdomains")
                    } else {
                        format!("Allow {site} and subdomains")
                    }
                };
                let revision = view.revision;
                let navigation = self.page_state(id).and_then(|p| p.navigation);
                rows.push(
                    MenuItem::new(("extension-site", i), label).on_press(self.on_shell(
                        cx,
                        move |this, _, cx| {
                            if this.store.link.latest().extensions.revision == revision
                                && navigation.is_some()
                                && this.page_state(id).and_then(|p| p.navigation) == navigation
                                && this.open_page_id() == Some(id)
                            {
                                this.extend(
                                    ExtensionAsk::Access(
                                        install,
                                        SiteAccess::Sites {
                                            sites: sites.clone(),
                                        },
                                    ),
                                    cx,
                                )
                            }
                        },
                    )),
                );
            }
            if e.has_options && e.running {
                rows.push(
                    MenuItem::new(("extension-preferences", i), "Options").on_press(
                        self.on_shell(cx, move |this, w, cx| this.open_options(install, w, cx)),
                    ),
                );
            }
            let menu = Menu::new(("extension-choices", i), size::menu_choices()).group(rows);
            entries.push(MenuItem::new(("extension-entry", i), e.name.clone()).opens(menu));
        }
        self.services.icons = marks;
        self.services.anchors = anchors;
        let menu = Menu::new("extensions", size::menu_choices())
            .group(entries)
            .group(vec![MenuItem::new(
                "manage-extensions",
                "Manage extensions",
            )
            .sign(Sign::Settings)
            .on_press(self.on_shell(cx, |this, _, cx| {
                this.show_settings(SettingsGroup::Extensions, cx)
            }))]);
        let open = Opens::new(
            "extension-list",
            |on, key| {
                Button::icon("extensions-button", Sign::Canvas, "Extensions")
                    .size(ButtonSize::Small)
                    .on(on)
                    .on_press(move |w, c| key(w, c))
            },
            Body::Menu(menu),
        )
        .anchor(Anchor::TopRight);
        Some(
            buttons
                .child(at_button(open, menu_anchor))
                .into_any_element(),
        )
    }

    /// An extension opens web pages freely, as the person agreed when they
    /// added it. Each is a page of this workspace they can close or undo.
    pub(super) fn extension_open(
        &mut self,
        request: ExtensionBrowserRequestId,
        opener: Option<CardId>,
        address: Arc<str>,
        active: bool,
        cx: &mut Context<Self>,
    ) {
        use zephium_core::product::{Intent, Open, Origin};
        let Some(main) = self.pages.borrow().main.clone() else {
            return;
        };
        let owner = main.clone();
        let reply = Decision(Some(Box::new(move |card| {
            owner.borrow().answer_extension_open(request, card)
        })));
        self.then(
            Ask::Edit(Intent::Open {
                content: Open::Page {
                    url: address.to_string(),
                    title: String::new(),
                },
                origin: opener.map_or(Origin::External, Origin::Card),
            }),
            move |this, done, w, cx| {
                let card = done
                    .and_then(|d| d.card)
                    .filter(|id| this.card(*id).is_some());
                if let Some(id) = card {
                    this.store
                        .link
                        .prepare_page(&mut main.borrow_mut(), id, None);
                    if active {
                        this.show_page(id, w, cx)
                    }
                }
                reply.answer(card);
            },
        );
        cx.notify();
    }

    #[cfg(all(debug_assertions, feature = "check-app"))]
    pub(super) fn extension_action(
        &self,
        install: zephium_core::ids::ExtensionInstallId,
    ) -> Option<ExtensionActionState> {
        let main = self.pages.borrow().main.clone()?;
        let main = main.borrow();
        main.extension_action(install)
    }

    pub(super) fn answer_extension_request(&self, request: ExtensionBrowserRequestId, done: bool) {
        if let Some(main) = &self.pages.borrow().main {
            main.borrow().answer_extension(request, done)
        }
    }

    /// Pages an extension closes in one go are one step to undo.
    pub(super) fn extension_close(
        &mut self,
        request: ExtensionBrowserRequestId,
        id: CardId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.services.closing.push((request, id));
        if self.services.closing.len() > 1 {
            return;
        }
        cx.spawn_in(window, async move |this, cx| {
            // A tab manager closes its pages one by one; they go as one change.
            cx.background_executor()
                .timer(zephium_ui::motion::FADE)
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                let all = std::mem::take(&mut this.services.closing);
                let mut ids = Vec::new();
                for (request, id) in all {
                    let here = this.card(id).is_some();
                    if here && !ids.contains(&id) {
                        ids.push(id);
                    }
                    this.answer_extension_request(request, here);
                }
                let many = ids.len();
                if many == 0 {
                    return;
                }
                this.remove(ids, window, cx);
                this.services.put_away = many;
                this.tell_put_away(cx);
            });
        })
        .detach();
    }

    /// Says that pages went and takes it back. An extension's own page covers
    /// the window, so this waits until that is closed.
    pub(super) fn tell_put_away(&mut self, cx: &mut Context<Self>) {
        if self.guest.is_some() {
            return;
        }
        let many = std::mem::take(&mut self.services.put_away);
        if many > 1 {
            let undo = |s: &mut Self, _: &mut Window, _: &mut Context<Self>| {
                s.enqueue(crate::model::Ask::Undo);
            };
            self.say(
                Sign::Case,
                format!("An extension closed {many} pages."),
                Some(("Undo", std::rc::Rc::new(undo))),
                cx,
            )
        }
    }

    /// The extension's own shortcut acts as a press on its button.
    pub(super) fn extension_shortcut(
        &mut self,
        install: zephium_core::ids::ExtensionInstallId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(main) = self.pages.borrow().main.clone() else {
            return;
        };
        let at = self
            .services
            .anchors
            .iter()
            .find(|(id, _)| *id == Some(install))
            .or_else(|| self.services.anchors.iter().find(|(id, _)| id.is_none()))
            .and_then(|(_, mark)| mark.get());
        // Without its button on screen it hangs where the button would be.
        let at = at.unwrap_or_else(|| {
            let right = f64::from(f32::from(window.viewport_size().width));
            Rect::new(
                (right - 48.).max(0.),
                0.,
                24.,
                f64::from(f32::from(super::head::bar())),
            )
        });
        self.return_focus(window, cx);
        let mut main = main.borrow_mut();
        if main.engine.set_parent(window) {
            main.press_extension(install, at);
        }
    }

    pub(super) fn extension_access(
        &mut self,
        r: WebExtensionAccessRequest,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(main) = self.pages.borrow().main.clone() else {
            return;
        };
        let engine = main.borrow().engine.clone();
        let view = self.store.link.latest().extensions.clone();
        let caller = view
            .value
            .installed
            .iter()
            .find(|e| e.enabled && e.id == r.extension_id);
        let guest = self.guest.as_ref().map(|g| g.handle.item);
        let page = self
            .open_page_id()
            .and_then(|id| Some((id, self.page_state(id)?.navigation?)));
        let revision = view.revision;
        let profile = r.profile;
        let request = r.request;
        let reply = Decision(Some(Box::new(move |allow| {
            let _ = engine.answer_web_extension_access(profile, request, allow);
        })));
        let valid = move |s: &Shell| {
            let main = main.borrow();
            s.store.link.latest().extensions.revision == revision
                && main.scope().profile == profile
                && main.core.active_for_extensions()
                && s.guest.as_ref().map(|g| g.handle.item) == guest
                && (guest.is_some()
                    || page.is_some_and(|(id, nav)| {
                        s.open_page_id() == Some(id)
                            && !main.core.anonymous(id)
                            && main
                                .resident(id)
                                .is_some_and(|p| p.shown && p.state_navigation() == Some(nav))
                    }))
        };
        let Some(extension) = caller.filter(|e| {
            self.services.consent.is_none()
                && valid_access(&r)
                && valid(self)
                && zephium_core::item::sanitize_page_title(&e.name) == e.name
        }) else {
            return;
        };
        let details = r
            .warnings
            .iter()
            .chain(&r.permissions)
            .chain(&r.patterns)
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join("\n");
        let timer = cx
            .background_executor()
            .timer(std::time::Duration::from_secs(20));
        self.services.consent = Some(Consent {
            request,
            title: format!("Allow additional access for {}?", extension.name),
            details,
            allow: false,
            valid: Box::new(valid),
            reply,
            _expiry: cx.spawn(async move |this, cx| {
                timer.await;
                let _ = this.update(cx, |s, cx| s.answer_extension(request, false, cx));
            }),
        });
        if let Some(g) = self.guest.as_mut() {
            g.yield_to_access(&self.focus, window, cx);
        } else if let Some((id, _)) = page {
            self.pages.borrow_mut().blur(id, &self.focus, window, cx);
        }
        cx.notify();
    }

    fn answer_extension(&mut self, request: u64, allow: bool, cx: &mut Context<Self>) {
        if let Some(q) = self.services.consent.take_if(|q| q.request == request) {
            q.reply.answer(allow && (q.valid)(self));
            cx.notify();
        }
    }

    pub(super) fn extension_key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        let Some(q) = self.services.consent.as_mut() else {
            return false;
        };
        let request = q.request;
        match key {
            "tab" | "left" | "right" => {
                q.allow = !q.allow;
                cx.notify();
            }
            "escape" | "enter" | "space" => {
                let allow = key != "escape" && q.allow;
                self.answer_extension(request, allow, cx);
            }
            _ => return false,
        }
        true
    }

    pub(super) fn has_consent(&self) -> bool {
        self.services.consent.is_some()
    }

    pub(super) fn access_sheet(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        use gpui::StatefulInteractiveElement;
        use zephium_ui::{
            parts::{Ask, ButtonKind, Tone, Typed as _},
            tokens::{space, text},
        };
        let q = self.services.consent.as_ref()?;
        if !(q.valid)(self) {
            self.services.consent = None;
            return None;
        }
        let request = q.request;
        let button = |id: &'static str, label: &'static str, allow: bool| {
            Button::new(id, label)
                .kind(if allow == q.allow {
                    ButtonKind::Main
                } else {
                    ButtonKind::Usual
                })
                .on_press(self.on_shell(cx, move |s, _, cx| s.answer_extension(request, allow, cx)))
        };
        let viewport = window.viewport_size();
        let width = size::ask().min(viewport.width - space::s24());
        let mut sheet = Ask::new(("extension-access", request), Sign::Case, q.title.clone())
            .width(width)
            .tone(Tone::Wait)
            .inside(
                div()
                    .id(("extension-details", request))
                    .max_h(viewport.height / 3.)
                    .overflow_y_scroll()
                    .overflow_x_scroll()
                    .step(text::small())
                    .child(q.details.clone()),
            )
            .answer(button("extension-allow", "Allow", true))
            .answer(button("extension-deny", "Don’t allow", false));
        if cfg!(windows) {
            sheet =
                sheet.means("Until this extension stops. Some features also need browser support.");
        }
        Some(
            self.hang(
                sheet,
                width,
                match self.guest {
                    Some(_) => viewport.width / 2.,
                    None => self.well().center().x,
                },
                f32::from(super::head::bar()),
            )
            .0,
        )
    }
}

fn valid_access(r: &WebExtensionAccessRequest) -> bool {
    let count = r.patterns.len().saturating_add(r.permissions.len());
    (1..=12).contains(&count)
        && r.warnings.len() <= 12
        && r.patterns
            .iter()
            .chain(&r.permissions)
            .chain(&r.warnings)
            .all(|s| {
                !s.trim().is_empty()
                    && s.len() <= 256
                    && !s.chars().any(char::is_control)
                    && zephium_core::item::page_title_is_sanitized(s)
            })
}

fn capture_button(camera: bool, microphone: bool) -> Button {
    let (sign, name) = match (camera, microphone) {
        (true, true) => (Sign::Camera, "Stop camera and microphone"),
        (true, false) => (Sign::Camera, "Stop camera"),
        _ => (Sign::Speak, "Stop microphone"),
    };
    Button::icon("stop-capture", sign, name)
        .kind(zephium_ui::parts::ButtonKind::Danger)
        .on(true)
}

fn playback_line(index: usize, playing: bool) -> MenuItem {
    let (sign, verb) = if playing {
        (Sign::Pause, "Pause")
    } else {
        (Sign::Play, "Play")
    };
    MenuItem::new(("player-toggle", index), verb).sign(sign)
}

fn page_line(index: usize) -> MenuItem {
    MenuItem::new(("player-jump", index), "Go to page").sign(Sign::Page)
}

impl Shell {
    pub(super) fn media_count(&self) -> usize {
        self.pages.borrow().main.as_ref().map_or(0, |main| {
            let main = main.borrow();
            let mut sound = false;
            let mut capture = false;
            for (_, p) in main.media_pages() {
                sound |= p.playback().is_some();
                capture |= p.devices().is_capturing();
            }
            usize::from(sound) + usize::from(capture)
        })
    }

    pub(super) fn set_playing(
        &self,
        card: crate::model::CardId,
        item: zephium_core::ids::ItemId,
        nav: Option<zephium_core::ports::engine::NavigationPresentationId>,
        play: bool,
    ) -> bool {
        use zephium_core::ports::engine::{MediaAction, NativeDispatch};
        let Some(main) = self.pages.borrow().main.clone() else {
            return false;
        };
        let main = main.borrow();
        let Some((_, page)) = main
            .media_pages()
            .find(|(id, p)| *id == card && p.item == item && p.state_navigation() == nav)
        else {
            return false;
        };
        let Some((_, playing)) = page.playback() else {
            return false;
        };
        let action = if play {
            MediaAction::Play
        } else {
            MediaAction::Pause
        };
        playing == play || main.engine.media_action(item, action) == NativeDispatch::Scheduled
    }

    pub(super) fn media_buttons(&self, cx: &Context<Self>) -> Option<AnyElement> {
        use zephium_core::ports::engine::{CaptureDeviceState, NativeDispatch};
        let main = self.pages.borrow().main.clone()?;
        let main = main.borrow();
        let mut sounds = main.media_pages().collect::<Vec<_>>();
        if sounds.is_empty() {
            return None;
        }
        let mut menu = Menu::new("playing", size::menu_choices());
        let mut capture = Vec::new();
        let (mut camera, mut microphone) = (false, false);
        let mut title = None;
        sounds.sort_by_key(|(_, p)| p.stage);
        for (i, (card, p)) in sounds.into_iter().enumerate() {
            let item = p.item;
            if p.devices().is_capturing()
                && let Some(nav) = p.state_navigation()
            {
                camera |= p.devices().camera != CaptureDeviceState::None;
                microphone |= p.devices().microphone != CaptureDeviceState::None;
                capture.push((item, nav));
            }
            let Some((name, playing)) = p.playback() else {
                continue;
            };
            title.get_or_insert_with(|| name.to_owned());
            let nav = p.state_navigation();
            let toggle =
                playback_line(i, playing).on_press(self.on_shell(cx, move |this, _, cx| {
                    if !this.set_playing(card, item, nav, !playing) {
                        this.notice("Playback changed. Try again.", cx)
                    }
                }));
            let (scope, app) = p.location();
            let jump = page_line(i).on_press(self.on_shell(cx, move |this, w, cx| {
                if !this.pages.borrow().main.as_ref().is_some_and(|m| {
                    m.borrow()
                        .media_pages()
                        .any(|(c, p)| c == card && p.item == item && p.location() == (scope, app))
                }) {
                    return;
                }
                this.jump_to_media(card, scope, app, w, cx)
            }));
            let site = crate::media::site(&p.url);
            let lead = self
                .board
                .borrow()
                .icon(card, site.as_deref())
                .map_or(Lead::Sign(Sign::Page), Lead::Picture);
            menu = menu.titled_with(lead, name.to_owned(), vec![toggle, jump]);
        }
        let mut controls = div().flex().flex_none().items_center();
        if let Some(title) = title {
            #[cfg(all(debug_assertions, feature = "check-app"))]
            let (speaker, opened) = (
                self.services.speaker.clone(),
                self.services.player_open.clone(),
            );
            controls = controls.child(
                Opens::new(
                    "player",
                    move |on, key| {
                        let button = Button::icon("now-playing", Sign::Sound, title)
                            .on(on)
                            .on_press(move |w, c| key(w, c));
                        #[cfg(all(debug_assertions, feature = "check-app"))]
                        let button = {
                            opened.set(on);
                            super::check::locate(button, speaker)
                        };
                        button
                    },
                    Body::Menu(menu),
                )
                .anchor(Anchor::TopRight),
            );
        } else if capture.is_empty() {
            return None;
        }
        if !capture.is_empty() {
            controls = controls.child(capture_button(camera, microphone).on_press(self.on_shell(
                cx,
                move |this, _, cx| {
                    let ok = this.pages.borrow().main.as_ref().is_some_and(|m| {
                        let m = m.borrow();
                        capture.iter().fold(true, |ok, &(id, nav)| {
                            m.engine.stop_media_capture(id, nav) == NativeDispatch::Scheduled && ok
                        })
                    });
                    if !ok {
                        this.notice("Couldn’t stop capture. Close the page.", cx)
                    }
                },
            )));
        }
        Some(controls.into_any_element())
    }

    /// The video left its own window by its button back to the page, so the
    /// page comes to the front and the browser with it.
    pub(super) fn media_returned(
        &mut self,
        card: crate::model::CardId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let at = self
            .pages
            .borrow()
            .main
            .as_ref()
            .and_then(|main| main.borrow().page_location(card));
        if let Some((scope, app)) = at {
            cx.activate(true);
            window.activate_window();
            self.jump_to_media(card, scope, app, window, cx);
        }
    }

    pub(super) fn jump_to_media(
        &mut self,
        card: crate::model::CardId,
        scope: zephium_core::product::Scope,
        app: Option<zephium_core::product::ResourceId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if scope.space != self.store.state.places.space {
            self.leave_space(window, cx);
            self.then(
                crate::model::Ask::Today(scope.space),
                move |this, done, w, cx| {
                    this.switched(done, w, cx);
                    if this.store.state.places.space == scope.space {
                        this.jump_to_media(card, scope, app, w, cx)
                    }
                },
            );
        } else if let Some(app) = app {
            self.open_app(app, window, cx)
        } else if scope.workspace == self.workspace() {
            self.open_card(card, window, cx)
        } else if let Some(workspace) = scope.workspace {
            self.open_away(workspace, card, window, cx)
        }
    }
}

#[test]
fn access_question_cannot_hide_a_grant_in_blank_or_multiline_text() {
    let mut r = WebExtensionAccessRequest {
        profile: zephium_core::ids::ProfileId::generate(),
        request: 1,
        extension_id: "fixture".into(),
        warnings: vec![],
        permissions: vec![],
        patterns: vec![],
    };
    assert!(!valid_access(&r));
    r.permissions.push("history".into());
    assert!(valid_access(&r));
    for label in ["", "  ", "tabs\nAllow", "tabs\u{202e}"] {
        r.patterns = vec![label.into()];
        assert!(!valid_access(&r));
    }
}
