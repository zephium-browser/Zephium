//! Searching one site from the field: its mark in the strip, a key such as
//! `yt`, or Tab after its name.

use gpui::{AnyElement, Context, IntoElement, ParentElement as _, Styled as _, Window};
use zephium_core::search::SearchShortcut;
use zephium_ui::parts::field::sites::{Site, Sites, Token};
use zephium_ui::parts::{Body, Button, Menu, MenuItem, Opens};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::size;

use super::{Pick, Row};
use crate::shell::places::settings::Group;
use crate::shell::Shell;

/// The ones in the strip, in this order, when they are on.
const FIRST: [&str; 6] = [
    "youtube",
    "wikipedia",
    "google-maps",
    "reddit",
    "github",
    "amazon",
];

impl Shell {
    fn searched(&self) -> Vec<SearchShortcut> {
        let all = self.store.state.settings.value.shortcuts();
        all.entries()
            .iter()
            .filter(|s| s.enabled)
            .cloned()
            .collect()
    }

    /// The site the words go to.
    pub(in crate::shell) fn field_site(&self) -> Option<SearchShortcut> {
        let id = self.field.site.as_ref()?;
        self.searched().into_iter().find(|s| s.id == *id)
    }

    fn site_of(&self, shortcut: &SearchShortcut) -> Site {
        let site = shortcut.domain.strip_prefix("www.");
        let site = site.unwrap_or(&shortcut.domain);
        Site {
            name: shortcut.name.clone().into(),
            mark: self.board.borrow().site_icon(site),
        }
    }

    /// The words go to this site alone, or everywhere.
    pub(in crate::shell) fn turn_site(
        &mut self,
        id: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.field.suggestions = None;
        self.field.against = None;
        self.field.site = id;
        self.field.agent = Some(false);
        self.field.focus(window, cx);
        self.suggest(cx);
    }

    /// The strip, and every other site behind one button.
    pub(in crate::shell) fn site_strip(&self, many: usize, cx: &Context<Self>) -> AnyElement {
        let all = self.searched();
        let mut shown: Vec<_> = FIRST
            .iter()
            .filter_map(|id| all.iter().find(|s| s.id == *id))
            .take(many)
            .collect();
        // A site chosen from the menu stands where it can be seen.
        if let Some(id) = &self.field.site
            && !shown.iter().any(|s| s.id == *id)
            && let Some(chosen) = all.iter().find(|s| s.id == *id)
        {
            shown.pop();
            shown.push(chosen);
        }
        let ids: Vec<_> = shown.iter().map(|s| s.id.clone()).collect();
        let chosen = ids
            .iter()
            .position(|id| Some(id) == self.field.site.as_ref());
        let shell = cx.weak_entity();
        let press = ids.clone();
        let strip = Sites::new(
            shown.iter().map(|s| self.site_of(s)).collect(),
            chosen,
            move |i, window, cx| {
                let id = press[i].clone();
                let _ = shell.update(cx, |this, cx| {
                    let on = this.field.site.as_ref() == Some(&id);
                    this.turn_site((!on).then_some(id), window, cx)
                });
            },
        );
        let rest: Vec<_> = all
            .iter()
            .filter(|s| !ids.contains(&s.id))
            .enumerate()
            .map(|(i, s)| {
                let id = s.id.clone();
                MenuItem::new(("site-item", i), s.name.clone())
                    .picture(self.site_of(s).mark)
                    .keys(s.keywords.first().cloned().unwrap_or_default())
                    .on_press(self.on_shell(cx, move |this, window, cx| {
                        this.turn_site(Some(id.clone()), window, cx)
                    }))
            })
            .collect();
        let edit = MenuItem::new("edit-sites", "Edit shortcuts…")
            .sign(Sign::Settings)
            .on_press(self.on_shell(cx, |this, window, cx| {
                this.field.close(window, cx);
                this.show_settings(Group::Search, cx);
            }));
        let more = Opens::new(
            "more-sites",
            |open, key| {
                Button::icon("more-sites-button", Sign::More, "More sites to search")
                    .on(open)
                    .on_press(move |window, cx| key(window, cx))
            },
            Body::Menu(
                Menu::new("sites-menu", size::menu_wide())
                    .group(rest)
                    .group(vec![edit]),
            ),
        )
        .anchor(gpui::Anchor::TopRight);
        gpui::div()
            .flex()
            .flex_none()
            .items_center()
            .child(strip)
            .child(more)
            .into_any_element()
    }

    /// The chosen site before the words, and its mark before that.
    pub(in crate::shell) fn site_token(
        &self,
        cx: &Context<Self>,
    ) -> Option<(AnyElement, AnyElement, String)> {
        let shortcut = self.field_site()?;
        let look = zephium_ui::tokens::ActiveLook::look(&**cx);
        let mark = self.site_of(&shortcut).draw(size::icon_m(), &look);
        let token = Token::new(
            shortcut.name.clone(),
            self.on_shell(cx, |this, window, cx| this.turn_site(None, window, cx)),
        );
        Some((mark, token.into_any_element(), shortcut.name))
    }

    /// What words lead to on the chosen site, and the way back to everywhere.
    pub(in crate::shell) fn offer_site(&mut self, words: &str, here: bool) -> Option<Vec<Row>> {
        let shortcut = self.field_site()?;
        let url = shortcut.resolve(words)?;
        let lead = self.site_lead(url.as_str(), &shortcut.name);
        let mut rows = vec![if words.is_empty() {
            Row {
                pick: Pick::Site(url.into()),
                lead,
                name: format!("Open {}", shortcut.name).into(),
                detail: shortcut.domain.trim_start_matches("www.").to_owned().into(),
                tag: None,
            }
        } else {
            Row {
                pick: Pick::Site(url.into()),
                lead,
                name: format!("Search {}", shortcut.name).into(),
                detail: words.to_owned().into(),
                tag: None,
            }
        }];
        let site = shortcut.domain.trim_start_matches("www.").to_owned();
        if !words.is_empty() {
            let known = self.find_pages(words).into_iter().map(|m| m.row);
            // "github.community" is not a part of "github.com".
            let is_there = |r: &Row| {
                let rest = r.detail.strip_prefix(&*site);
                rest.is_some_and(|rest| rest.is_empty() || rest.starts_with(['/', '?']))
            };
            rows.extend(known.filter(is_there).take(4));
            if here && let Some(row) = self.web_row(words) {
                rows.push(row);
            }
        }
        Some(rows)
    }

    /// A key such as `yt ` was typed: the words after it go there.
    pub(in crate::shell) fn site_typed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.field.text(cx);
        let Some(key) = text.strip_suffix(' ').filter(|k| !k.contains(' ')) else {
            return;
        };
        if self.field.site.is_some()
            || self.field.against.is_some()
            || self.field.agent == Some(true)
            || !owns(key)
        {
            return;
        }
        let shortcuts = self.store.state.settings.value.shortcuts();
        let Some(id) = shortcuts.active(&text).map(|(s, _)| s.id.clone()) else {
            return;
        };
        self.field.site = Some(id);
        self.field
            .input
            .update(cx, |s, cx| s.set_value("", window, cx));
    }

    /// Tab after a site's name, or its key, does the same.
    pub(in crate::shell) fn site_named(&self, words: &str) -> Option<String> {
        let words = words.trim().trim_start_matches('!').to_lowercase();
        if words.is_empty() || self.field.site.is_some() || self.field.agent == Some(true) {
            return None;
        }
        self.searched()
            .into_iter()
            .find(|s| {
                s.name.to_lowercase() == words
                    || s.keywords.iter().any(|k| k.eq_ignore_ascii_case(&words))
            })
            .map(|s| s.id)
    }
}

/// A key nobody types as the first word of something else. A site's whole
/// name is one: "github copilot price" is a search.
pub(in crate::shell) fn owns(words: &str) -> bool {
    let mut words = words.split_whitespace();
    words
        .next()
        .is_some_and(|key| key.len() <= 4 || key.starts_with('!'))
        || words.any(|word| word.starts_with('!'))
}
