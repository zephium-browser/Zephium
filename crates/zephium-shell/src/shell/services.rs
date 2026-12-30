//! Controls belonging to the current address, and native access decisions.
use super::{extension_bar::Mark, Shell};
use crate::model::{Ask, CardId};
use gpui::{
    div, Anchor, AnyElement, Context, InteractiveElement, IntoElement, ParentElement, Styled,
    Window,
};
use std::sync::Arc;
use zephium_core::{
    extensions::*,
    geometry::Rect,
    ports::engine::{Engine, WebExtensionAccessRequest},
};
use zephium_ui::{
    parts::{Body, Button, Lead, Menu, MenuItem, Opens},
    sign::Sign,
    tokens::size,
};

// A window may close before its native prompt or card creation completes.
pub(super) struct Decision<T: Default>(pub(super) Option<Box<dyn FnOnce(T)>>);

impl<T: Default> Decision<T> {
    pub(super) fn answer(mut self, value: T) {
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
    #[cfg(test)]
    pub(super) sample: Vec<super::capture::Entry>,
    #[cfg(test)]
    pub(super) show_sample: usize,
    pub(super) stopping: super::capture::Stops,
    pub(super) shown: super::capture::Shown,
    #[cfg(all(debug_assertions, feature = "check-app"))]
    pub(super) pin: super::check::Target,
    #[cfg(all(debug_assertions, feature = "check-app"))]
    pub(super) speaker: super::check::Target,
    #[cfg(all(debug_assertions, feature = "check-app"))]
    pub(super) player_open: std::rc::Rc<std::cell::Cell<bool>>,
    #[cfg(all(debug_assertions, feature = "check-app"))]
    pub(super) popup: Option<(ExtensionRuntimeInstance, zephium_core::ids::ItemId)>,
    pub(super) icons: Vec<(ExtensionActionIcon, Arc<gpui::RenderImage>)>,
    /// Where a popup hangs: each pinned button, and the list for the others.
    pub(super) anchors: Vec<(Option<zephium_core::ids::ExtensionInstallId>, Mark)>,
    closing: Vec<(ExtensionBrowserRequestId, CardId)>,
    pub(super) own: super::extension_pages::Known,
    pub(super) consent: Option<Consent>,
    pub(super) actions: Option<Arc<ExtensionActionSnapshot>>,
    pub(super) store: super::store_page::StorePage,
}

pub(super) struct Consent {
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
        let Some(main) = self.pages.borrow().main.clone() else {
            return;
        };
        self.services.actions = None;
        let Some(view) = &self.everyday.view else {
            return;
        };
        let any = view.extensions.value.installed.iter().any(|e| e.enabled);
        let page = self.open_page_id().filter(|_| any);
        self.services.actions = main.borrow_mut().update_extensions(page, any);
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
                this.remove(ids.clone(), window, cx);
                if many > 1 {
                    let undo = move |s: &mut Self, _: &mut Window, _: &mut Context<Self>| {
                        s.enqueue(Ask::BringBack(ids.clone()));
                    };
                    this.say(
                        Sign::Extensions,
                        format!("An extension closed {many} pages."),
                        Some(("Undo", std::rc::Rc::new(undo))),
                        cx,
                    )
                }
            });
        })
        .detach();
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
        self.asked_extension(install);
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
                && page.is_some_and(|(id, nav)| {
                    s.open_page_id() == Some(id)
                        && !main.core.anonymous(id)
                        && main
                            .resident(id)
                            .is_some_and(|p| p.shown && p.state_navigation() == Some(nav))
                })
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
        if let Some((id, _)) = page {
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
        let mut sheet = Ask::new(
            ("extension-access", request),
            Sign::Extensions,
            q.title.clone(),
        )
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
                self.well().center().x,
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
        #[cfg(test)]
        if !self.services.sample.is_empty() {
            return 1;
        }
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

    pub(super) fn media_buttons(&mut self, cx: &Context<Self>) -> Option<AnyElement> {
        #[cfg(test)]
        if !self.services.sample.is_empty() {
            return Some(self.capture_button(self.services.sample.clone(), cx));
        }
        let main = self.pages.borrow().main.clone()?;
        let main = main.borrow();
        let mut sounds = main.media_pages().collect::<Vec<_>>();
        if sounds.is_empty() {
            return None;
        }
        let mut menu = Menu::new("playing", size::menu_choices());
        let mut capture = Vec::new();

        let mut title = None;
        sounds.sort_by_key(|(_, p)| p.stage);
        for (i, (card, p)) in sounds.into_iter().enumerate() {
            let item = p.item;
            if p.devices().is_capturing()
                && let Some(navigation) = p.capture_navigation()
            {
                let key = (card, item, navigation, p.devices().stop_generation);
                if cfg!(windows)
                    && p.state_navigation() == Some(navigation)
                    && !self.services.stopping.contains_key(&key)
                {
                    self.services.shown.insert(key, p.devices());
                }
                let (scope, app) = p.location();
                let site = p.capture_site().unwrap_or("Page").to_owned();
                let title = p.capture_title();
                let name = if title.is_empty() {
                    site.clone()
                } else {
                    title.to_owned()
                };
                capture.push(super::capture::Entry {
                    site,
                    card,
                    item,
                    navigation,
                    scope,
                    app,
                    name,
                    devices: p.devices(),
                });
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
            controls = controls.child(self.capture_button(capture, cx));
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
