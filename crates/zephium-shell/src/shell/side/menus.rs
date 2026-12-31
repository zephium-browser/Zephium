//! The menus of the sidebar: of a row, of the space and of the person.

use gpui::Context;
use zephium_ui::parts::sidebar::{OutlineKey, RowKey};
use zephium_ui::parts::{Menu, MenuItem};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::size;

use super::{keys, UNNAMED};
use crate::model::{self as m, CardId, Destination, Intent, WorkspaceId};
use crate::shell::Shell;

/// The most workspaces a card can be moved to from its menu.
const MOVES: usize = 8;

impl Shell {
    pub(in crate::shell) fn app_menu(
        &self,
        id: m::ResourceId,
        cx: &mut Context<Self>,
    ) -> Option<Menu> {
        use zephium_core::product::AppAction;
        let tile = self
            .store
            .state
            .places
            .apps
            .iter()
            .find(|tile| tile.id == id)?;
        let page = self
            .store
            .state
            .canvas
            .app_pages
            .iter()
            .find(|p| p.app == id);
        let mut items = Vec::new();
        if let Some(page) = page.filter(|p| p.open) {
            items.push(
                self.item("close", "Close page", cx, move |s, _, _| {
                    s.enqueue(m::Ask::App(AppAction::Close(id)));
                })
                .sign(Sign::Close),
            );
            let muted = page.muted;
            items.push(
                self.item(
                    "mute",
                    if muted { "Unmute" } else { "Mute" },
                    cx,
                    move |s, _, _| {
                        s.enqueue(m::Ask::App(AppAction::Mute(id, !muted)));
                    },
                )
                .sign(if muted { Sign::Sound } else { Sign::SoundOff }),
            );
        }
        let apps = &self.store.state.places.apps;
        let index = apps.iter().position(|app| app.id == id)?;
        for (key, name, sign, to) in neighbours(index, apps.len()) {
            let to = self.item(key, name, cx, move |s, _, _| {
                s.enqueue(m::Ask::App(AppAction::Reorder(id, to)));
            });
            items.push(to.sign(sign));
        }
        let url = tile.url.clone();
        items.push(
            self.item("home", "Open home address", cx, move |s, _, _| {
                let url = url.clone();
                s.then(m::Ask::App(AppAction::Home(id)), move |s, d, w, cx| {
                    if let Some(view) = d.and_then(|d| d.card)
                        && s.store.state.canvas.front() == Some(view)
                    {
                        s.show_page(view, w, cx);
                        s.pages.borrow().navigate(view, &url);
                    }
                });
            })
            .sign(Sign::Open),
        );
        let remove = self.item("remove", "Remove app", cx, move |s, w, cx| {
            s.remove_app(id, w, cx);
        });
        Some(
            Menu::new("app-menu", size::menu_wide())
                .group(items)
                .group(vec![remove.sign(Sign::Delete).danger()]),
        )
    }

    /// A row's menu.
    pub(in crate::shell) fn row_menu(&self, key: RowKey, cx: &mut Context<Self>) -> Option<Menu> {
        let menu = Menu::new("row-menu", size::menu_wide());
        match key {
            RowKey::Workspace(id) => {
                let id = WorkspaceId::from(id);
                let active = &self.store.state.places.active;
                let day = active.iter().find(|w| w.id == id)?.day.is_some();
                let open = self.item("open", "Open", cx, move |this, window, cx| {
                    this.switch_workspace(id, window, cx)
                });
                let mut first =
                    vec![open
                        .sign(Sign::Open)
                        .keys(if cfg!(windows) { "Enter" } else { "↩" })];
                if Some(id) == self.workspace() && !self.store.state.canvas.outline.is_empty() {
                    let closed = self.folded(id);
                    first.push(
                        self.item(
                            "fold",
                            if closed { "Unfold" } else { "Fold" },
                            cx,
                            move |s, _, cx| s.fold_row(key, cx),
                        )
                        .sign(if closed { Sign::Down } else { Sign::Up })
                        .keys(if closed { "→" } else { "←" }),
                    );
                }
                if day {
                    return Some(menu.group(first));
                }
                let rename = self.item("rename", "Rename", cx, move |this, window, cx| {
                    this.rename_workspace(id, window, cx)
                });
                first.push(rename.sign(Sign::Rename).keys("F2"));
                let list: Vec<_> = active.iter().filter(|w| w.day.is_none()).collect();
                let index = list.iter().position(|w| w.id == id)?;
                for (key, name, sign, to) in neighbours(index, list.len()) {
                    let to = self.item(key, name, cx, move |s, _, _| {
                        s.enqueue(m::Ask::Reorder {
                            workspace: id,
                            to: to + 1,
                        });
                    });
                    first.push(to.sign(sign));
                }
                let mut symbols = vec![self
                    .item("auto", "Automatic", cx, move |s, _, cx| s.symbol(id, 0, cx))
                    .sign(Sign::Tune)];
                for (i, (name, sign)) in super::outline::SYMBOLS.into_iter().enumerate() {
                    symbols.push(
                        self.item(("symbol", i), name, cx, move |s, _, cx| {
                            s.symbol(id, i + 1, cx)
                        })
                        .sign(sign),
                    );
                }
                first.push(
                    MenuItem::new("symbol", "Symbol")
                        .sign(Sign::Picture)
                        .opens(Menu::new("symbols", size::menu_wide()).group(symbols)),
                );
                let remove = self.item("remove", "Remove", cx, move |this, window, cx| {
                    this.remove_workspace(id, window, cx)
                });
                let remove = remove
                    .sign(Sign::Delete)
                    .keys(keys(if cfg!(windows) { "Delete" } else { "⌫" }))
                    .danger();
                Some(menu.group(first).group(vec![remove]))
            }
            RowKey::Day(id) => {
                let id = WorkspaceId::from(id);
                let open = self.item("open", "Open", cx, move |this, window, cx| {
                    this.switch_workspace(id, window, cx)
                });
                let open = open.sign(Sign::Open);
                Some(menu.group(vec![open.keys(if cfg!(windows) { "Enter" } else { "↩" })]))
            }
            RowKey::Subject(_) => self.subject_menu(key, menu, cx),
            RowKey::Item(OutlineKey::Slot(_))
            | RowKey::Run(_)
            | RowKey::Month(_)
            | RowKey::Head(_) => None,
            RowKey::Item(OutlineKey::Record(id)) if self.working.knows(id.into()) => {
                self.session_menu(id.into(), menu, cx)
            }
            RowKey::Item(OutlineKey::Record(id)) => self.card_menu(id.into(), menu, cx),
        }
    }

    /// A subject as a whole.
    fn subject_menu(&self, key: RowKey, menu: Menu, cx: &mut Context<Self>) -> Option<Menu> {
        let open = self.row_shows(key)?;
        let fold = self.item(
            "fold",
            if open { "Fold" } else { "Unfold" },
            cx,
            move |s, _, cx| s.fold_row(key, cx),
        );
        let remove = self.item("remove", "Remove all of it", cx, move |s, window, cx| {
            s.remove_row(key, window, cx)
        });
        let remove = remove.sign(Sign::Delete).danger();
        Some(
            menu.group(vec![fold.sign(if open { Sign::Up } else { Sign::Down })])
                .group(vec![remove]),
        )
    }

    /// What can be done with a card from its row.
    fn card_menu(&self, id: CardId, menu: Menu, cx: &mut Context<Self>) -> Option<Menu> {
        self.card(id)?;
        let open = self.item("open", "Open", cx, move |this, window, cx| {
            this.open_card(id, window, cx)
        });
        let show = self.item("show", "Show on canvas", cx, move |this, window, cx| {
            this.shows_there(id, window, cx)
        });
        let mut first = vec![
            open.sign(Sign::Open)
                .keys(if cfg!(windows) { "Enter" } else { "↩" }),
            show.sign(Sign::Canvas),
        ];
        first.push(
            self.item("rename", "Rename", cx, move |s, w, cx| {
                s.rename_item(id, w, cx)
            })
            .sign(Sign::Rename)
            .keys("F2"),
        );
        let url = self
            .store
            .address(id)
            .map(str::to_owned)
            .or_else(|| self.page_state(id).map(|page| page.url.clone()));
        if let Some(url) = url.filter(|url| !url.is_empty()) {
            let copy = self.item("copy", "Copy link", cx, move |_, _, cx| {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(url.clone()));
            });
            first.push(copy.sign(Sign::Link));
        }
        let page = self
            .card(id)
            .is_some_and(|card| matches!(card.kind, m::CardKind::Page(_)));
        let mut last = vec![];
        if page {
            first.push(
                self.item("duplicate-page", "Duplicate page", cx, move |s, _, _| {
                    if let Some(url) = s.store.address(id).map(str::to_owned) {
                        s.open_page(url, m::Origin::Card(id));
                    }
                })
                .sign(Sign::Copy),
            );
            for (below, key, label) in [
                (false, "others", "Close other pages"),
                (true, "below", "Close pages below"),
            ] {
                if !self.page_neighbours(id, below).is_empty() {
                    let close = self.item(key, label, cx, move |s, w, cx| {
                        let ids = s.page_neighbours(id, below);
                        s.remove(ids, w, cx);
                    });
                    last.push(close.sign(Sign::Close));
                }
            }
            let keep = self.item("make-app", "Add to apps", cx, move |s, _, _| {
                s.enqueue(m::Ask::App(zephium_core::product::AppAction::Make(id)));
            });
            first.push(keep.sign(Sign::Pushpin));
        }
        let rows = &self.store.state.canvas.outline;
        if let Some(index) = rows.iter().position(|c| *c == id) {
            for (key, name, sign, to) in neighbours(index, rows.len()) {
                let after = to
                    .checked_sub(1)
                    .and_then(|i| rows.iter().filter(|c| **c != id).nth(i))
                    .copied();
                let to = self.item(key, name, cx, move |s, _, _| {
                    s.enqueue(m::Ask::ReorderRows(vec![id], after));
                });
                first.push(to.sign(sign));
            }
        }
        let here = self.workspace();
        let others = self.store.state.places.active.iter();
        let others = others.filter(|w| Some(w.id) != here).take(MOVES);
        let mut places: Vec<_> = others
            .enumerate()
            .map(|(i, w)| {
                let to = Destination::Existing(w.id);
                self.item(("move", i), self.name_of(w), cx, move |this, _, cx| {
                    this.move_cards(vec![id], to.clone(), cx)
                })
                .sign(Sign::Canvas)
            })
            .collect();
        let new = self.item("move-new", UNNAMED, cx, move |this, _, cx| {
            let space = this.store.state.places.space;
            this.move_cards(
                vec![id],
                Destination::New {
                    space,
                    name: String::new(),
                },
                cx,
            )
        });
        places.push(new.sign(Sign::Add));
        if !places.is_empty() {
            let into = Menu::new("move-menu", size::menu_wide()).group(places);
            first.push(
                MenuItem::new("move", "Move to")
                    .sign(Sign::Move)
                    .opens(into),
            );
        }
        // A page is closed, and comes back by undo. Anything else is a thing
        // somebody made.
        let name = if page { "Close" } else { "Remove" };
        let remove = self
            .item("remove", name, cx, move |this, window, cx| {
                this.remove_row(super::card_key(id), window, cx)
            })
            .keys(keys(if cfg!(windows) { "Delete" } else { "⌫" }));
        last.insert(
            0,
            if page {
                remove.sign(Sign::Close)
            } else {
                remove.sign(Sign::Delete).danger()
            },
        );
        Some(menu.group(first).group(last))
    }

    fn move_cards(&mut self, cards: Vec<CardId>, to: Destination, cx: &mut Context<Self>) {
        self.enqueue(m::Ask::Edit(Intent::Move { cards, to }));
        cx.notify();
    }

    pub(super) fn space_mark(&self) -> Option<(Sign, u8)> {
        use zephium_core::spaces::SpaceIcon;
        let p = &self.store.state.places;
        let look = &p.spaces.iter().find(|s| s.id == p.space)?.look;
        if look.icon.is_none() && look.color == 0 {
            return None;
        }
        let sign = match look.icon {
            Some(SpaceIcon::Symbol(i)) => super::outline::SYMBOLS
                .get(i as usize)
                .map(|s| s.1)
                .unwrap_or(Sign::Canvas),
            _ => Sign::Canvas,
        };
        Some((sign, look.color))
    }

    pub(in crate::shell) fn restore_space(&mut self, w: &mut gpui::Window, cx: &mut Context<Self>) {
        let Some((id, rev, _)) = self.store.state.places.removed_space else {
            return;
        };
        self.quiet(cx);
        self.then(m::Ask::RestoreSpace(id, rev), move |s, d, w, cx| {
            if d.is_some() {
                s.select_space(id, w, cx)
            }
        });
        self.focus.focus(w, cx);
    }
    fn remove_space(&mut self, id: m::SpaceId, w: &mut gpui::Window, cx: &mut Context<Self>) {
        let p = &self.store.state.places;
        let Some(next) = p.spaces.iter().find(|s| s.id != id).map(|s| s.id) else {
            return;
        };
        if p.space != id {
            return;
        }
        self.leave_space(w, cx);
        self.then(m::Ask::Today(next), move |s, d, w, cx| {
            let moved = d.is_some() && s.store.state.places.space == next;
            s.switched(d, w, cx);
            if moved {
                s.then(m::Ask::RemoveSpace(id), move |s, d, _, cx| {
                    if d.is_some() {
                        s.say_once("Space removed".into(), Sign::Folder, cx);
                        s.notices.undo_space = Some(id);
                    } else {
                        s.notice(
                            "Couldn’t remove the space. Check whether another window is using it.",
                            cx,
                        );
                    }
                });
            }
        });
    }

    /// Every space, to switch to in one choice, and making or naming one.
    pub(in crate::shell) fn space_menu(&self, cx: &Context<Self>) -> Menu {
        let current = self.store.state.places.space;
        let spaces = self.store.state.places.spaces.iter().enumerate();
        let spaces = spaces.map(|(i, space)| {
            let id = space.id;
            let item = self.item(
                ("space", i),
                space.name.clone(),
                cx,
                move |this, window, cx| this.space_at(i, window, cx),
            );
            let item = match self.keys_of(&format!("space.select.{}", i + 1)) {
                Some(keys) => item.keys(keys),
                None => item,
            };
            if id == current {
                item.ticked()
            } else {
                item
            }
        });
        let new = self.item("new-space", "New space", cx, Shell::create_space);
        let rename = self.item("rename-space", "Rename this space", cx, Shell::rename_space);
        let mut menu = Menu::new("space-menu", size::menu_wide()).group(spaces.collect());
        let mut actions = vec![new.sign(Sign::Add), rename.sign(Sign::Rename)];
        let p = &self.store.state.places;
        if let Some((index, space)) = p.spaces.iter().enumerate().find(|(_, s)| s.id == current) {
            use zephium_core::spaces::SpaceIcon;
            for (key, name, sign, to) in neighbours(index, p.spaces.len()) {
                let to = self.item(key, name, cx, move |s, _, _| {
                    s.enqueue(m::Ask::OrderSpace(current, to));
                });
                actions.push(to.sign(sign));
            }
            let icons = super::outline::SYMBOLS
                .iter()
                .copied()
                .map(Some)
                .chain([None])
                .enumerate()
                .map(|(i, choice)| {
                    let mut next = space.clone();
                    next.look.icon = choice.map(|_| SpaceIcon::Symbol(i as u8));
                    let same = next.look.icon == space.look.icon;
                    let (name, sign) = choice.unwrap_or(("Default", Sign::Canvas));
                    let item = self
                        .item(("space-icon", i), name, cx, move |s, _, _| {
                            s.enqueue(m::Ask::Edit(Intent::SaveSpace(next.clone())));
                        })
                        .sign(sign);
                    if same {
                        item.ticked()
                    } else {
                        item
                    }
                })
                .collect();
            let colors = ["Default", "Accent", "Green", "Amber", "Red"]
                .into_iter()
                .enumerate()
                .map(|(i, label)| {
                    let mut next = space.clone();
                    next.look.color = i as u8;
                    let item = self.item(("space-color", i), label, cx, move |s, _, _| {
                        s.enqueue(m::Ask::Edit(Intent::SaveSpace(next.clone())));
                    });
                    if space.look.color == i as u8 {
                        item.ticked()
                    } else {
                        item
                    }
                })
                .collect();
            actions.push(
                MenuItem::new("space-icon-menu", "Icon")
                    .sign(Sign::Picture)
                    .opens(Menu::new("space-icons", size::menu_wide()).group(icons)),
            );
            actions.push(
                MenuItem::new("space-color-menu", "Colour")
                    .sign(Sign::Palette)
                    .opens(Menu::new("space-colors", size::menu_wide()).group(colors)),
            );
        }
        if let Some((_, _, name)) = &p.removed_space {
            actions.push(self.item(
                "space-restore",
                format!("Restore {name}"),
                cx,
                Shell::restore_space,
            ));
        }
        menu = menu.group(actions);
        if p.spaces.len() > 1 {
            menu = menu.group(vec![self
                .item("remove-space", "Remove this space", cx, move |s, w, cx| {
                    s.remove_space(current, w, cx)
                })
                .danger()]);
        }
        menu
    }
}

fn neighbours(
    index: usize,
    count: usize,
) -> impl Iterator<Item = (&'static str, &'static str, Sign, usize)> {
    [
        index
            .checked_sub(1)
            .map(|p| ("earlier", "Move earlier", Sign::Up, p)),
        (index + 1 < count).then_some(("later", "Move later", Sign::Down, index + 1)),
    ]
    .into_iter()
    .flatten()
}
