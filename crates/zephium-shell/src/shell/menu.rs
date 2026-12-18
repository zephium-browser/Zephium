//! The shell's menus: one open at a time, drawn in the interface's own
//! panel, walked with the arrow keys and closed by Escape or a click outside.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    anchored, deferred, div, point, px, size, Anchor, AnyElement, Bounds, Context,
    InteractiveElement, IntoElement, ParentElement, Pixels, SharedString, Styled, Window,
};
use zephium_ui::look::size;
use zephium_ui::overlay::{Menu, MenuItem};
use zephium_ui::IconName;

use super::Shell;

type Run = Rc<dyn Fn(&mut Shell, &mut Window, &mut Context<Shell>)>;

pub(super) enum Entry {
    Action {
        label: SharedString,
        icon: Option<IconName>,
        keys: Option<SharedString>,
        checked: Option<bool>,
        danger: bool,
        run: Run,
    },
    Header(SharedString),
    Separator,
}

impl Entry {
    pub fn action(
        label: impl Into<SharedString>,
        run: impl Fn(&mut Shell, &mut Window, &mut Context<Shell>) + 'static,
    ) -> Self {
        Self::Action {
            label: label.into(),
            icon: None,
            keys: None,
            checked: None,
            danger: false,
            run: Rc::new(run),
        }
    }
    pub fn icon(mut self, name: IconName) -> Self {
        if let Self::Action { icon, .. } = &mut self {
            *icon = Some(name);
        }
        self
    }
    pub fn keys(mut self, k: impl Into<SharedString>) -> Self {
        if let Self::Action { keys, .. } = &mut self {
            *keys = Some(k.into());
        }
        self
    }
    pub fn checked(mut self, on: bool) -> Self {
        if let Self::Action { checked, .. } = &mut self {
            *checked = Some(on);
        }
        self
    }
    pub fn danger(mut self) -> Self {
        if let Self::Action { danger, .. } = &mut self {
            *danger = true;
        }
        self
    }
    fn height(&self) -> f32 {
        match self {
            Self::Action { .. } | Self::Header(_) => f32::from(size::MENU_ROW),
            Self::Separator => f32::from(size::MENU_SEPARATOR),
        }
    }
}

/// Where a menu hangs from.
#[derive(Clone, Copy)]
pub(super) enum Place {
    /// At the pointer, as a context menu.
    At(gpui::Point<Pixels>),
    /// Under a control, or above it when there is no room below.
    Below(Bounds<Pixels>),
    /// Above a control at the foot of the window.
    Above(Bounds<Pixels>),
}

pub(super) struct OpenMenu {
    label: SharedString,
    place: Place,
    entries: Vec<Entry>,
    highlight: Option<usize>,
    width: f32,
}

/// Remembers where a control was last drawn, so a menu can hang from it.
pub(super) type Spot = Rc<Cell<Option<Bounds<Pixels>>>>;

/// Records the bounds of the element it is put in, every frame.
pub(super) fn spot(slot: &Spot) -> impl IntoElement {
    let slot = slot.clone();
    gpui::canvas(|_, _, _| (), move |b, _, _, _| slot.set(Some(b)))
        .absolute()
        .inset_0()
}

impl Shell {
    pub(super) fn open_menu(
        &mut self,
        label: impl Into<SharedString>,
        place: Place,
        entries: Vec<Entry>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if entries.is_empty() {
            return;
        }
        self.menu = Some(OpenMenu {
            label: label.into(),
            place,
            entries,
            highlight: None,
            width: 232.,
        });
        // The menu takes the keys while it is open.
        window.focus(&self.focus, cx);
        cx.notify();
    }

    pub(super) fn close_menu(&mut self, cx: &mut Context<Self>) {
        if self.menu.take().is_some() {
            cx.notify();
        }
    }

    /// The arrow keys, Return and Escape while a menu is open.
    pub(super) fn menu_key(
        &mut self,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(menu) = &mut self.menu else {
            return false;
        };
        let actions: Vec<usize> = menu
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| matches!(e, Entry::Action { .. }))
            .map(|(i, _)| i)
            .collect();
        let at = menu
            .highlight
            .and_then(|h| actions.iter().position(|&i| i == h));
        match key {
            "down" => {
                let next = at.map_or(0, |a| (a + 1) % actions.len());
                menu.highlight = actions.get(next).copied();
            }
            "up" => {
                let next = at.map_or(actions.len().saturating_sub(1), |a| {
                    (a + actions.len() - 1) % actions.len()
                });
                menu.highlight = actions.get(next).copied();
            }
            "enter" | "space" => {
                if let Some(Entry::Action { run, .. }) =
                    menu.highlight.and_then(|h| menu.entries.get(h))
                {
                    let run = run.clone();
                    self.menu = None;
                    run(self, window, cx);
                } else {
                    return true;
                }
            }
            "escape" => self.menu = None,
            _ => return true,
        }
        cx.notify();
        true
    }

    /// The open menu, if any, and the window area it covers.
    pub(super) fn render_menu(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Option<(AnyElement, Bounds<Pixels>)> {
        let menu = self.menu.as_ref()?;
        let shell = cx.entity().downgrade();
        let items = menu
            .entries
            .iter()
            .enumerate()
            .map(|(i, e)| match e {
                Entry::Separator => MenuItem::Separator,
                Entry::Header(h) => MenuItem::header(h.clone()),
                Entry::Action {
                    label,
                    icon,
                    keys,
                    checked,
                    danger,
                    run,
                } => {
                    let mut item = MenuItem::action(label.clone());
                    if let Some(icon) = icon {
                        item = item.icon(*icon);
                    }
                    if let Some(k) = keys {
                        item = item.shortcut(k.clone());
                    }
                    if let Some(c) = checked {
                        item = item.checked(*c);
                    }
                    if *danger {
                        item = item.danger();
                    }
                    if menu.highlight == Some(i) {
                        item = item.highlighted();
                    }
                    let run = run.clone();
                    let shell = shell.clone();
                    item.on_select(move |window, cx| {
                        let _ = shell.update(cx, |this, cx| {
                            this.menu = None;
                            run(this, window, cx);
                            cx.notify();
                        });
                    })
                }
            })
            .collect();
        let height = menu.entries.iter().map(Entry::height).sum::<f32>()
            + f32::from(size::MENU_CHROME) * 2.
            + 2.;
        let w = menu.width;
        let (x, y) = match menu.place {
            Place::At(p) => (f32::from(p.x), f32::from(p.y)),
            Place::Below(b) => (f32::from(b.origin.x), f32::from(b.bottom()) + 4.),
            Place::Above(b) => (f32::from(b.origin.x), f32::from(b.origin.y) - 4. - height),
        };
        let (vw, vh) = self.size;
        let x = x.min(vw - w - 8.).max(8.);
        let y = y.min(vh - height - 8.).max(8.);
        let shell = cx.entity().downgrade();
        let panel = div()
            .occlude()
            .on_mouse_down_out(move |_, _, cx| {
                let _ = shell.update(cx, |this, cx| this.close_menu(cx));
            })
            .child(Menu::new("menu", menu.label.clone(), items).width(px(w)));
        let el = deferred(
            anchored()
                .anchor(Anchor::TopLeft)
                .position(point(px(x), px(y)))
                .snap_to_window_with_margin(px(8.))
                .child(panel),
        )
        .with_priority(2)
        .into_any_element();
        Some((
            el,
            Bounds::new(point(px(x), px(y)), size(px(w), px(height))),
        ))
    }
}
