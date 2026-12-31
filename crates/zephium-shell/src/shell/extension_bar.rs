//! Extensions in the page bar: the few a person pinned, and one list with
//! all of them. The lines of that list can stand anywhere.
use std::{rc::Rc, sync::Arc};

use gpui::{
    div, Anchor, AnyElement, Context, InteractiveElement, IntoElement, MouseButton, ParentElement,
    Styled, Window,
};
use zephium_core::{
    extensions::{ExtensionActionSnapshot, ExtensionActionState},
    geometry::Rect,
    ids::ExtensionInstallId,
};
use zephium_host::extensions::{requested, Extension, ExtensionAsk, SiteAccess};
use zephium_ui::{
    parts::{Body, Button, ButtonSize, Menu, MenuItem, Opens},
    sign::Sign,
    tokens::size,
};

use super::{menu::Subject, Shell};
use crate::model::CardId;

/// Where a popup hangs from, once the thing that was pressed is laid out.
pub(super) type Mark = Rc<std::cell::Cell<Option<Rect>>>;

/// A button's action as it was drawn, so it never acts on the next page.
#[derive(Clone)]
struct Use {
    page: Option<CardId>,
    snapshot: Arc<ExtensionActionSnapshot>,
    action: ExtensionActionState,
}

pub(super) fn at_button(button: impl IntoElement, anchor: Mark) -> impl IntoElement {
    div().relative().flex_none().child(button).child(
        gpui::canvas(
            |_, _, _| (),
            move |bounds, _, _, _| anchor.set(Some(crate::pages::rect(bounds))),
        )
        .absolute()
        .inset_0(),
    )
}

impl Shell {
    /// Without a page only what opens a popup has something to do.
    fn use_of(&self, install: ExtensionInstallId) -> Option<Use> {
        let page = self.open_page_id();
        let snapshot = self.services.actions.clone()?;
        let mut actions = snapshot.actions().iter();
        let action = actions.find(|a| a.runtime().install_id() == install)?;
        let action = action.clone();
        (page.is_some() || action.presents_popup()).then_some(Use {
            page,
            snapshot,
            action,
        })
    }

    fn use_extension(
        &mut self,
        used: &Use,
        at: Option<Rect>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        #[cfg(all(debug_assertions, feature = "check-app"))]
        {
            self.services.popup = Some((used.action.runtime(), used.snapshot.tab()));
        }
        if self.open_page_id() != used.page {
            return;
        }
        // The transient popup returns focus to its previous owner.
        self.return_focus(window, cx);
        self.asked_extension(used.action.runtime().install_id());
        let main = self.pages.borrow().main.clone();
        let done = main.zip(at).is_some_and(|(main, at)| {
            let mut main = main.borrow_mut();
            main.engine.set_parent(window)
                && main.invoke_extension(&used.snapshot, &used.action, at)
        });
        if !done {
            self.notice("This page changed. Try the extension again.", cx)
        }
    }

    /// Opens its popup, where that needs no page.
    pub(super) fn extension_opener(
        &self,
        install: ExtensionInstallId,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let used = self
            .use_of(install)
            .filter(|u| u.action.presents_popup() && u.action.is_enabled())?;
        let mark = Mark::default();
        let at = mark.clone();
        let button = Button::new("extension-open", "Open")
            .size(ButtonSize::Small)
            .on_press(self.on_shell(cx, move |this, window, cx| {
                this.use_extension(&used, at.get(), window, cx)
            }));
        Some(at_button(button, mark).into_any_element())
    }

    /// A line for each that is on: a press uses it, with its popup at
    /// `anchor`, and the pin keeps it in the page bar.
    pub(super) fn extension_lines(&self, anchor: &Mark, cx: &Context<Self>) -> Vec<MenuItem> {
        let added = self.added();
        let line = |(n, e): (usize, &Extension)| {
            let install = e.install;
            let used = self.use_of(install);
            let badge = used.as_ref().map_or("", |u| u.action.badge());
            let name = match badge {
                "" => e.name.clone(),
                badge => format!("{} · {badge}", e.name),
            };
            let icon = self
                .board
                .borrow()
                .extensions
                .get(&e.id)
                .and_then(|e| e.icon.clone());
            let mut line = MenuItem::new(("extension-line", n), name)
                .picture(icon.clone())
                .disabled(used.as_ref().is_some_and(|u| !u.action.is_enabled()));
            if icon.is_none() {
                line = line.sign(Sign::Extensions);
            }
            let anchor = anchor.clone();
            line = line.on_press(self.on_shell(cx, move |this, window, cx| match &used {
                Some(used) => this.use_extension(used, anchor.get(), window, cx),
                None => this.show_extension(Some(install), cx),
            }));
            let pinned = e.pinned;
            let words = if pinned {
                "Unpin from the page bar"
            } else {
                "Pin to the page bar"
            };
            let pin = self.on_shell(cx, move |this, _, cx| {
                this.extend(ExtensionAsk::Pin(install, !pinned), cx)
            });
            line.also(Sign::Pushpin, words, pinned, pin)
        };
        let on = added
            .installed
            .iter()
            .enumerate()
            .filter(|(_, e)| e.enabled);
        on.map(line).collect()
    }

    /// What the page bar shows of them while a page is in front.
    /// How many buttons that makes when `few` of them are pinned at most.
    pub(super) fn extension_count(&self, few: usize) -> usize {
        let added = self.added();
        if self.open_page_id().is_none() || !added.installed.iter().any(|e| e.enabled) {
            return 0;
        }
        let pinned = added.installed.iter().filter(|e| e.enabled && e.pinned);
        pinned.take(few).count() + 1
    }

    pub(super) fn extension_buttons(
        &mut self,
        few: usize,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        self.open_page_id()?;
        let added = self.added();
        if !added.installed.iter().any(|e| e.enabled) {
            return None;
        }
        // The field also listens for a press. Only the button should arm a click.
        let mut buttons = div()
            .flex()
            .flex_none()
            .items_center()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        let list = Mark::default();
        let mut icons = Vec::new();
        let mut anchors = vec![(None, list.clone())];
        let pinned = added.installed.iter().filter(|e| e.enabled && e.pinned);
        for (n, e) in pinned.take(few).enumerate() {
            let Some(used) = self.use_of(e.install) else {
                continue;
            };
            let install = e.install;
            let name = match used.action.badge() {
                "" => e.name.clone(),
                badge => format!("{} · {badge}", e.name),
            };
            let mut pin = Button::icon(("extension-action", n), Sign::Extensions, name)
                .size(ButtonSize::Small)
                .disabled(!used.action.is_enabled());
            // It draws its own while it runs, a count or another colour.
            if let Some(icon) = used.action.icon() {
                let known = self.services.icons.iter().find(|(key, _)| key == icon);
                let image = known
                    .map(|(_, image)| image.clone())
                    .or_else(|| crate::media::extension_mark(icon));
                if let Some(image) = image {
                    pin = pin.image(image.clone());
                    icons.push((icon.clone(), image));
                }
            } else if let Some(own) = self.board.borrow().extensions.get(&e.id)
                && let Some(image) = &own.icon
            {
                pin = pin.image(image.clone());
            }
            let mark = Mark::default();
            let at = mark.clone();
            let pin = pin.on_press(self.on_shell(cx, move |this, window, cx| {
                this.use_extension(&used, at.get(), window, cx)
            }));
            #[cfg(all(debug_assertions, feature = "check-app"))]
            let pin = super::check::locate(pin, self.services.pin.clone());
            anchors.push((Some(install), mark.clone()));
            let shell = cx.weak_entity();
            buttons = buttons.child(
                div()
                    .on_mouse_down(MouseButton::Right, move |e, window, cx| {
                        cx.stop_propagation();
                        let _ = shell.update(cx, |this, cx| {
                            this.open_menu(Subject::Extension(install), e.position, window, cx)
                        });
                    })
                    .child(at_button(pin, mark)),
            );
        }
        self.services.icons = icons;
        self.services.anchors = anchors;
        let mut more = Vec::new();
        for (n, e) in added.installed.iter().enumerate() {
            let words = match (&e.failure, &e.held) {
                (Some(_), _) if e.enabled => format!("{} couldn’t start", e.name),
                (_, Some(_)) => format!("{} waits with a new version", e.name),
                _ => continue,
            };
            let install = e.install;
            more.push(
                MenuItem::new(("extension-waits", n), words)
                    .sign(Sign::Warning)
                    .on_press(self.on_shell(cx, move |this, _, cx| {
                        this.show_extension(Some(install), cx)
                    })),
            );
        }
        more.push(
            MenuItem::new("all-extensions", "All extensions")
                .sign(Sign::Settings)
                .on_press(self.on_shell(cx, |this, _, cx| this.show_extension(None, cx))),
        );
        let menu = Menu::new("extensions", size::site() * 0.8)
            .group(self.extension_lines(&list, cx))
            .group(more);
        let open = Opens::new(
            "extension-list",
            |on, key| {
                Button::icon("extensions-button", Sign::Extensions, "Extensions")
                    .size(ButtonSize::Small)
                    .on(on)
                    .on_press(move |w, c| key(w, c))
            },
            Body::Menu(menu),
        )
        .anchor(Anchor::TopRight);
        Some(buttons.child(at_button(open, list)).into_any_element())
    }

    /// What else can be done with a pinned one.
    pub(super) fn extension_menu(
        &self,
        install: ExtensionInstallId,
        cx: &Context<Self>,
    ) -> Option<Menu> {
        let added = self.added();
        let e = added.installed.iter().find(|e| e.install == install)?;
        let mut first = Vec::new();
        if e.options.is_some() && e.running {
            first.push(
                self.item("extension-options", "Its settings", cx, move |s, w, cx| {
                    s.open_options(install, w, cx)
                }),
            );
        }
        first.push(
            self.item("extension-may", "What it may do", cx, move |s, _, cx| {
                s.show_extension(Some(install), cx)
            }),
        );
        let mut groups = Menu::new("extension-menu", size::site() * 0.8).group(first);
        let page = self.open_page_id().and_then(|id| self.page_state(id));
        let site = page
            .as_ref()
            .and_then(|p| url::Url::parse(&p.url).ok())
            .and_then(|u| u.host_str().map(str::to_owned))
            .filter(|site| requested(&e.hosts, site));
        if let Some(site) = site {
            let sites = match &e.access {
                SiteAccess::Sites { sites } => sites.clone(),
                _ => Vec::new(),
            };
            let (words, next) = if sites.contains(&site) {
                let left = sites.into_iter().filter(|s| *s != site).collect();
                (format!("Stop on {site}"), left)
            } else {
                let more: Vec<_> = sites.into_iter().chain([site.clone()]).collect();
                let words = match more.len() {
                    1 => format!("Only on {site}"),
                    _ => format!("Also on {site}"),
                };
                (words, more)
            };
            groups = groups.group(vec![self.item(
                "extension-here",
                words,
                cx,
                move |s, _, cx| {
                    let sites = next.clone();
                    s.extend(
                        ExtensionAsk::Access(install, SiteAccess::Sites { sites }),
                        cx,
                    )
                },
            )]);
        }
        let pinned = e.pinned;
        let words = if pinned {
            "Unpin from the page bar"
        } else {
            "Pin to the page bar"
        };
        let pin = self.item("extension-pin", words, cx, move |s, _, cx| {
            s.extend(ExtensionAsk::Pin(install, !pinned), cx)
        });
        let id = e.id.clone();
        let remove = self.item("extension-remove", "Remove", cx, move |s, _, cx| {
            s.ask_remove(id.clone(), install, cx)
        });
        Some(groups.group(vec![pin]).group(vec![remove]))
    }
}
