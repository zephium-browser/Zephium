//! Where a search goes: the person's own engine, or one site, chosen at the
//! left of the piece, by a key such as `yt`, or with Tab after its name.

use gpui::{AnyElement, Context, IntoElement as _, SharedString, Window};
use zephium_core::search::SearchShortcut;
use zephium_find::words::owns;
use zephium_ui::parts::field::piece::{gap, Choice};
use zephium_ui::parts::field::sites::Site;
use zephium_ui::parts::{Body, Menu, MenuItem, Opens};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::size;

use super::{Pick, Row};
use crate::shell::places::settings::Group;
use crate::shell::Shell;

/// The ones at hand, in this order, when they are on.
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

    pub(super) fn site_of(&self, shortcut: &SearchShortcut) -> Site {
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
        self.field.extra = None;
        self.field.typed_for = None;
        self.field.site = id;
        self.field.agent = Some(false);
        self.field.focus(window, cx);
        self.suggest(cx);
    }

    /// The engine the person searches with, by its name and its mark.
    fn engine(&self) -> Site {
        let engine = self.store.state.settings.value.search_engine();
        let site = engine
            .search("a")
            .and_then(|url| crate::media::site(url.as_str()));
        Site {
            name: engine.name().into(),
            mark: site.and_then(|site| self.board.borrow().site_icon(&site)),
        }
    }

    /// The left side of the piece while searching.
    pub(super) fn where_choice(&self, short: bool, cx: &Context<Self>) -> AnyElement {
        let look = zephium_ui::tokens::ActiveLook::look(&**cx);
        let chosen = self.field_site();
        let engine = self.engine();
        let own = MenuItem::new("own-engine", engine.name.clone())
            .lead(engine.draw(size::mark(), &look))
            .on_press(self.on_shell(cx, |this, window, cx| this.turn_site(None, window, cx)));
        let own = if chosen.is_none() { own.ticked() } else { own };
        let site = |s: SearchShortcut| {
            let line = MenuItem::new(SharedString::from(format!("to-{}", s.id)), s.name.clone())
                .lead(self.site_of(&s).draw(size::mark(), &look));
            let line = if chosen.as_ref().is_some_and(|c| c.id == s.id) {
                line.ticked()
            } else {
                // What may be typed instead.
                line.keys(s.keywords.first().cloned().unwrap_or_default())
            };
            line.on_press(self.on_shell(cx, move |this, window, cx| {
                this.turn_site(Some(s.id.clone()), window, cx)
            }))
        };
        // The engine stands above them already.
        let mut near = self.searched();
        near.retain(|s| s.name != engine.name);
        let first = |s: &SearchShortcut| {
            let chosen = chosen.as_ref().is_some_and(|c| c.id == s.id);
            chosen || FIRST.contains(&&*s.id)
        };
        let far: Vec<_> = near.iter().filter(|s| !first(s)).cloned().collect();
        near.retain(first);
        near.sort_by_key(|s| FIRST.iter().position(|id| *id == s.id));
        let mut sites: Vec<_> = near.into_iter().map(site).collect();
        if !far.is_empty() {
            let more = Menu::new("more-sites", size::menu_wide());
            sites.push(
                MenuItem::new("other-sites", "Other sites")
                    .sign(Sign::More)
                    .opens(more.group(far.into_iter().map(site).collect())),
            );
        }
        let edit = MenuItem::new("edit-sites", "Edit shortcuts…")
            .sign(Sign::Settings)
            .on_press(self.on_shell(cx, |this, window, cx| {
                this.field.close(window, cx);
                this.show_settings(Group::Search, cx);
            }));
        let there = chosen.as_ref().map_or(engine, |s| self.site_of(s));
        Opens::new(
            "where-opens",
            move |open, key| {
                Choice::new("where", "Search", there.name.clone())
                    .lead(there.draw(size::icon_s(), &look))
                    .short(short)
                    .open(open)
                    .on_press(move |window, cx| key(window, cx))
            },
            Body::Menu(
                Menu::new("where-menu", size::menu_wide())
                    .group(vec![own])
                    .group(sites)
                    .group(vec![edit]),
            ),
        )
        .gap(gap())
        .into_any_element()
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
        {
            return;
        }
        let shortcuts = self.store.state.settings.value.shortcuts();
        let site = shortcuts.active(&text).map(|(s, _)| s.id.clone());
        if let Some(id) = site.filter(|_| owns(key)) {
            self.field.site = Some(id);
            self.field.extra = None;
            self.field.typed_for = Some(key.to_owned());
        } else if !self.extra_typed(key) {
            return;
        }
        self.field
            .input
            .update(cx, |s, cx| s.set_value("", window, cx));
    }

    /// Backspace before the first word takes back what was chosen for it, and
    /// gives back the word that chose it.
    pub(in crate::shell) fn give_back(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.field.site.is_none() && self.field.extra.is_none() {
            return false;
        }
        let word = self.field.typed_for.take();
        self.field.site = None;
        self.field.extra = None;
        match word {
            Some(word) => self.write_in_field(&word, window, cx),
            None => self.suggest(cx),
        }
        cx.notify();
        true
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
