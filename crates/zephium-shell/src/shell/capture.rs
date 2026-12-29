use super::Shell;
use gpui::{
    div, Anchor, AnyElement, Context, InteractiveElement, IntoElement, MouseButton, ParentElement,
    StatefulInteractiveElement, Styled,
};
use zephium_core::{
    ids::ItemId,
    ports::engine::{
        CaptureDevice as Device, CaptureDeviceState as State, Engine, MediaCaptureState as Devices,
        NativeDispatch, NavigationPresentationId as Navigation,
    },
    product::{CardId, ResourceId, Scope},
};
use zephium_ui::{
    parts::{Body, Button, ButtonKind, ButtonSize, Indicators, ListRow, Opens},
    sign::{Glyph, Sign},
    tokens::{size, space, ActiveLook as _},
};

type Key = (CardId, ItemId, Navigation, u64);
pub(super) type Stops = std::collections::HashMap<Key, Option<gpui::Task<()>>>;

#[derive(Clone)]
pub(super) struct Entry {
    pub card: CardId,
    pub item: ItemId,
    pub navigation: Navigation,
    pub scope: Scope,
    pub app: Option<ResourceId>,
    pub name: String,
    pub site: String,
    pub devices: Devices,
}

fn devices(d: Devices) -> impl Iterator<Item = (Device, State, Sign, &'static str)> {
    [
        (Device::Camera, d.camera, Sign::Video, "camera"),
        (Device::Microphone, d.microphone, Sign::Speak, "microphone"),
        (Device::Screen, d.screen, Sign::Monitor, "screen sharing"),
    ]
    .into_iter()
    .filter(|(_, state, ..)| *state != State::None)
}

pub(super) fn signs(d: Devices) -> Indicators {
    Indicators(
        devices(d)
            .map(|(device, state, sign, name)| {
                let mark = match state {
                    State::Muted => Some(Sign::Pause),
                    State::Unknown | State::Unverified => Some(Sign::Warning),
                    _ => None,
                };
                let label = match (state, device) {
                    (State::Unknown, Device::Camera) => "Can’t tell if camera is on",
                    (State::Unknown, Device::Microphone) => "Can’t tell if microphone is on",
                    (State::Unknown, Device::Screen) => "Can’t tell if screen is shared",
                    (State::Muted, Device::Camera) => "Camera muted",
                    (State::Muted, Device::Microphone) => "Microphone muted",
                    (State::Muted, Device::Screen) => "Screen sharing paused",
                    (State::Unverified, Device::Camera) => "Camera stop unconfirmed",
                    (State::Unverified, Device::Microphone) => "Microphone stop unconfirmed",
                    (State::Unverified, Device::Screen) => "Screen sharing stop unconfirmed",
                    (State::Active, Device::Camera) => "Camera on",
                    (State::Active, Device::Microphone) => "Microphone on",
                    (State::Active, Device::Screen) => "Sharing screen",
                    _ => name,
                };
                (sign, mark, label)
            })
            .collect(),
    )
}

impl Shell {
    // A window can replace its current workspace snapshot while the same
    // resident page is still capturing (including the transition to full view).
    pub(super) fn page_devices(&self, id: CardId) -> Devices {
        #[cfg(test)]
        if let Some(sample) = self.services.sample.iter().find(|e| e.card == id) {
            return sample.devices;
        }
        self.pages
            .try_borrow()
            .ok()
            .and_then(|pages| {
                pages
                    .main
                    .as_ref()?
                    .try_borrow()
                    .ok()?
                    .resident(id)
                    .map(|page| page.devices())
            })
            .or_else(|| self.page_state(id).map(|p| p.capture))
            .unwrap_or_default()
    }

    fn capturing(&self, (card, item, nav, generation): Key) -> Option<Devices> {
        self.pages
            .borrow()
            .main
            .as_ref()?
            .borrow()
            .media_pages()
            .find(|(id, p)| {
                *id == card
                    && p.item == item
                    && p.capture_navigation() == Some(nav)
                    && p.devices().stop_generation == generation
                    && p.devices().is_capturing()
            })
            .map(|(_, p)| p.devices())
    }

    pub(crate) fn prune_stops(&mut self) {
        if self.services.stopping.is_empty() {
            return;
        }
        let mut stops = std::mem::take(&mut self.services.stopping);
        stops.retain(|key, _| self.capturing(*key).is_some());
        self.services.stopping = stops;
    }

    fn change_capture(&mut self, key: Key, change: Option<(Device, bool)>, cx: &mut Context<Self>) {
        let Some(current) = self.capturing(key) else {
            return;
        };
        let Some(main) = self.pages.borrow().main.clone() else {
            return;
        };
        let (_, item, nav, _) = key;
        if let Some((device, mute)) = change {
            let expected = if mute { State::Active } else { State::Muted };
            if devices(current).any(|(d, state, ..)| device == d && state == expected)
                && main.borrow().engine.mute_capture(item, nav, device, mute)
                    != NativeDispatch::Scheduled
            {
                self.notice("Couldn’t change capture. Check the page.", cx)
            }
            return;
        }
        let sent = main.borrow_mut().stop_capture(key.0, item, nav);
        let check = cx.spawn(async move |weak, cx| {
            if sent {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(3))
                    .await;
            }
            let _ = weak.update(cx, |s, cx| {
                s.services.stopping.remove(&key);
                if s.capturing(key).is_some() {
                    s.services.stopping.insert(key, None);
                    s.notice(
                        "Couldn’t confirm capture stopped. Open the menu to close the page.",
                        cx,
                    );
                }
            });
        });
        self.services.stopping.insert(key, Some(check));
        cx.notify();
    }

    pub(super) fn capture_button(&self, entries: Vec<Entry>, cx: &Context<Self>) -> AnyElement {
        let sign = entries
            .iter()
            .flat_map(|e| devices(e.devices))
            .max_by_key(|(_, state, ..)| *state == State::Active)
            .map_or(Sign::Monitor, |(_, _, sign, _)| sign);
        let menu = self.capture_menu(entries, cx);
        let button = Opens::new(
            "capture",
            move |on, key| {
                Button::icon(
                    "capture-pages",
                    sign,
                    "Camera, microphone and screen sharing",
                )
                .on(on)
                .on_press(move |w, c| key(w, c))
            },
            menu,
        )
        .anchor(Anchor::TopRight);
        #[cfg(test)]
        let button = button.asked(self.services.show_sample);
        button.into_any_element()
    }

    fn capture_menu(&self, entries: Vec<Entry>, cx: &Context<Self>) -> Body {
        let mut list = div()
            .id("capture-list")
            .size_full()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .p(size::menu_pad());
        let mut height = size::menu_pad() * 2.;
        let mut all = Vec::new();
        for (i, entry) in entries.into_iter().enumerate() {
            let Entry {
                card,
                item,
                navigation,
                scope,
                app,
                name,
                site,
                devices: state,
            } = entry;
            let key = (card, item, navigation, state.stop_generation);
            all.push(key);
            let mut controls = div()
                .flex()
                .flex_none()
                .items_center()
                .gap(space::s2())
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_mouse_up(MouseButton::Left, |_, _, cx| cx.stop_propagation());
            for (j, (device, value, sign, what)) in devices(state).enumerate() {
                let mute = value == State::Active;
                let label = match (device, value) {
                    (_, State::Unknown) => format!("Can’t tell whether {what} is active"),
                    (_, State::Unverified) => format!("Couldn’t confirm that {what} stopped"),
                    (Device::Screen, State::Muted) => "Resume screen sharing".to_owned(),
                    (Device::Screen, _) => "Pause screen sharing".to_owned(),
                    _ => format!("{} {what}", if mute { "Mute" } else { "Unmute" }),
                };
                if matches!(value, State::Unknown | State::Unverified) {
                    controls = controls.child(Indicators::unknown(
                        i * 3 + j,
                        sign,
                        format!("{label} · {site}"),
                        ButtonSize::Small,
                        &cx.look(),
                    ));
                    continue;
                }
                let button = Button::icon(
                    ("capture-device", i * 3 + j),
                    sign,
                    format!("{label} · {site}"),
                )
                .size(ButtonSize::Small)
                .crossed(value == State::Muted);
                controls = controls.child(button.on_press(self.on_shell(cx, move |s, _, cx| {
                    s.change_capture(key, Some((device, mute)), cx)
                })));
            }
            let failed = matches!(self.services.stopping.get(&key), Some(None))
                || devices(state).any(|(_, v, ..)| v == State::Unverified);
            let pending = self.services.stopping.contains_key(&key);
            let (sign, action) = if failed {
                (Sign::Close, "Close page")
            } else if pending {
                (Sign::StopFilled, "Stopping…")
            } else {
                (Sign::StopFilled, "Stop capture")
            };
            controls = controls.child(
                Button::icon(("capture-stop", i), sign, format!("{action} · {site}"))
                    .size(ButtonSize::Small)
                    .warn_on_hover()
                    .on_press(self.on_shell(cx, move |s, w, cx| {
                        if !failed {
                            if !pending {
                                s.change_capture(key, None, cx)
                            }
                            return;
                        }
                        if s.capturing(key).is_none() {
                            return;
                        }
                        if s.front_card() == Some(card) {
                            s.leave_card(true, w, cx)
                        }
                        if let Some(main) = s.pages.borrow().main.as_ref() {
                            main.borrow_mut().close_capture(card, item, navigation);
                        }
                        s.services.stopping.remove(&key);
                        cx.notify()
                    })),
            );
            let icon = self.board.borrow().icon(card, Some(&site));
            let mut row = ListRow::new(("capture-page", i), name.clone())
                .help(format!("Go to {name} · {site}"))
                .end(controls)
                .on_press(self.on_shell(cx, move |s, w, cx| {
                    if s.capturing(key).is_some() {
                        s.jump_to_media(card, scope, app, w, cx)
                    }
                }));
            row = if let Some(icon) = icon {
                row.lead(zephium_ui::parts::site(icon))
            } else {
                row.lead(Glyph::new(Sign::Page).size(size::icon_m()))
            };
            if failed {
                row = row.stacked().detail("Couldn’t confirm capture stopped.");
                height += ListRow::stacked_height();
            } else {
                height += size::control_l();
            }
            list = list.child(row);
        }
        if all.len() > 1 {
            height += size::control_l();
            list = list.child(
                Button::new("stop-all", "Stop all")
                    .size(ButtonSize::Large)
                    .kind(ButtonKind::Bare)
                    .warn_on_hover()
                    .on_press(self.on_shell(cx, move |s, _, cx| {
                        for &key in &all {
                            s.change_capture(key, None, cx)
                        }
                    })),
            );
        }
        Body::Panel(
            gpui::size(size::ask(), height.min(size::ask())),
            list.into_any_element(),
        )
    }
}
