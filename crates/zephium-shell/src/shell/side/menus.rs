//! The menus of the sidebar: of a row, of the space and of the person.

use gpui::Context;
use zephium_ui::parts::sidebar::{OutlineKey, RowKey};
use zephium_ui::parts::{Menu, MenuItem};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::size;

use super::names::as_name;
use super::{keys, UNNAMED};
use crate::model::{self as m, CardId, Destination, Intent, WorkspaceId};
use crate::shell::{Place, Shell};

/// The most workspaces a card can be moved to from its menu.
const MOVES: usize = 8;

impl Shell {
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
                let mut first = vec![open.sign(Sign::Open)];
                if day {
                    return Some(menu.group(first));
                }
                let rename = self.item("rename", "Rename", cx, move |this, window, cx| {
                    this.rename_workspace(id, window, cx)
                });
                first.push(rename.sign(Sign::Rename));
                let remove = self.item("remove", "Remove", cx, move |this, window, cx| {
                    this.remove_workspace(id, window, cx)
                });
                let remove = remove.sign(Sign::Delete).keys(keys("⌫")).danger();
                Some(menu.group(first).group(vec![remove]))
            }
            RowKey::Item(OutlineKey::Slot(_)) => None,
            RowKey::Item(OutlineKey::Record(id)) => self.card_menu(id.into(), menu, cx),
        }
    }

    /// What can be done with a card from its row.
    fn card_menu(&self, id: CardId, menu: Menu, cx: &mut Context<Self>) -> Option<Menu> {
        let card = self.card(id)?;
        let open = self.item("open", "Open", cx, move |this, window, cx| {
            this.open_card(id, window, cx)
        });
        let show = self.item("show", "Show on the canvas", cx, move |this, window, cx| {
            if this.place != Place::Canvas {
                this.go_back(window, cx);
            }
            this.go_to(id, cx);
        });
        let mut first = vec![open.sign(Sign::Open), show.sign(Sign::Canvas)];
        let url = self
            .store
            .address(id)
            .map(str::to_owned)
            .or_else(|| self.page_state(id).map(|page| page.url.clone()));
        if let Some(url) = url.filter(|url| !url.is_empty()) {
            let copy = self.item("copy", "Copy the link", cx, move |_, _, cx| {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(url.clone()));
            });
            first.push(copy.sign(Sign::Link));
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
            })
            .collect();
        let title = {
            let board = self.board.borrow();
            let face = board.faces.get(&id);
            let site = face.and_then(|face| face.site.as_deref());
            face.and_then(|face| as_name(&face.title, site))
                .or_else(|| as_name(&card.title, site))
        };
        if let Some(name) = title {
            let new = self.item("move-new", UNNAMED, cx, move |this, _, cx| {
                let space = this.store.state.places.space;
                let name = name.clone();
                this.move_cards(vec![id], Destination::New { space, name }, cx)
            });
            places.push(new.sign(Sign::Add));
        }
        if !places.is_empty() {
            let into = Menu::new("move-menu", size::menu_wide()).group(places);
            first.push(
                MenuItem::new("move", "Move to")
                    .sign(Sign::Move)
                    .opens(into),
            );
        }
        let remove = self.item("remove", "Remove", cx, move |this, window, cx| {
            this.remove(vec![id], window, cx)
        });
        let remove = remove.sign(Sign::Delete).keys(keys("⌫")).danger();
        Some(menu.group(first).group(vec![remove]))
    }

    fn move_cards(&mut self, cards: Vec<CardId>, to: Destination, cx: &mut Context<Self>) {
        self.enqueue(m::Ask::Edit(Intent::Move { cards, to }));
        cx.notify();
    }

    /// Every space, to switch to in one choice, and making or naming one.
    pub(super) fn space_menu(&self, cx: &mut Context<Self>) -> Menu {
        let current = self.store.state.places.space;
        let spaces = self.store.state.places.spaces.iter().enumerate();
        let spaces = spaces.map(|(i, space)| {
            let id = space.id;
            let item = self.item(
                ("space", i),
                space.name.clone(),
                cx,
                move |this, window, cx| this.select_space(id, window, cx),
            );
            if id == current {
                item.ticked()
            } else {
                item
            }
        });
        let new = self.item("new-space", "New space", cx, Shell::create_space);
        let rename = self.item("rename-space", "Rename this space", cx, Shell::rename_space);
        Menu::new("space-menu", size::menu_wide())
            .group(spaces.collect())
            .group(vec![new.sign(Sign::Add), rename.sign(Sign::Rename)])
    }

    pub(super) fn person_menu(&self, cx: &mut Context<Self>) -> Menu {
        use zephium_core::preferences::{Preference, PreferenceValue};
        let settings = &self.store.state.settings.value;
        let reduce = settings.enabled(Preference::Motion);
        let calm = self.item("calm", "Reduce motion", cx, move |this, _, _| {
            this.enqueue(m::Ask::Set(zephium_host::settings::SettingChange::Set(
                Preference::Motion,
                PreferenceValue::Switch(!reduce),
            )));
        });
        let hide = self.item("hide", "Hide the sidebar", cx, |this, _, cx| {
            this.toggle_sidebar(cx)
        });
        Menu::new("person-menu", size::menu_wide()).group(vec![
            if reduce { calm.ticked() } else { calm },
            hide.sign(Sign::Sidebar)
                .keys(self.shortcut("sidebar.toggleCompact")),
        ])
    }
}
