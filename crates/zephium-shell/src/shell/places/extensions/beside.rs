//! The extensions in the card: by what they do on the page in front, each
//! switched on and off where it stands, and opened to say what it may do.

use super::*;
use zephium_ui::parts::beside::{self, Find, Row, Said, Top};

const HERE: At = At::Extensions;

/// Where one of them stands in the card.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Group {
    Here,
    Press,
    Other,
    Off,
}

fn group_of(e: &Extension, site: Option<&str>) -> Group {
    if !e.enabled {
        return Group::Off;
    }
    let within = |sites: &[String]| {
        site.is_some_and(|site| {
            sites
                .iter()
                .any(|of| zephium_core::time::site_covers(of, site))
        })
    };
    match &e.access {
        _ if e.hosts.is_empty() => Group::Press,
        SiteAccess::Click => Group::Press,
        SiteAccess::All if site.is_some_and(|site| requested(&e.hosts, site)) => Group::Here,
        SiteAccess::Sites { sites } if within(sites) => Group::Here,
        _ => Group::Other,
    }
}

impl Shell {
    #[cfg(windows)]
    pub(in crate::shell) fn extension_scroll(&self) -> &gpui::ScrollHandle {
        &self.places.hands.extensions.scroll
    }

    pub(in crate::shell::places) fn extensions_beside(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let added = self.added();
        let all = &added.installed;
        let line = self.line(
            HERE,
            "Find or add an extension",
            |s, _, w, cx| s.look_in_store(w, cx),
            window,
            cx,
        );
        let words = line.read(cx).value().trim().to_owned();
        let lower = words.to_lowercase();
        let said = |name: &str, does: &str| {
            let text = format!("{name} {does}").to_lowercase();
            lower.split_whitespace().all(|word| text.contains(word))
        };
        let site = self
            .open_page_id()
            .and_then(|id| self.page_state(id))
            .and_then(|p| crate::media::site(&p.url));
        let mut rows: Vec<AnyElement> = Vec::new();
        if let Some(why) = self.everyday.added.unread {
            rows.push(Empty::new("Couldn’t read your extensions", why).into_any_element());
        }
        let groups = [
            (Group::Here, "On this page"),
            (Group::Press, "When clicked"),
            (
                Group::Other,
                if site.is_some() {
                    "On other pages"
                } else {
                    "On pages"
                },
            ),
            (Group::Off, "Off"),
        ];
        for (group, name) in groups {
            let of: Vec<_> = all
                .iter()
                .filter(|e| group_of(e, site.as_deref()) == group)
                .filter(|e| said(&e.name, &e.description))
                .collect();
            if of.is_empty() {
                continue;
            }
            rows.push(beside::part(name, of.len(), None, &look).into_any_element());
            for e in of {
                rows.push(self.extension_row(e, window, cx));
            }
        }
        // Some to add: where there are none yet, and where one is looked for.
        if all.is_empty() || !words.is_empty() {
            let worth = self.worth_beside(all, &said, cx);
            if !worth.is_empty() {
                let name = if all.is_empty() && words.is_empty() {
                    "Good ones to start with"
                } else {
                    "To add"
                };
                rows.push(beside::part(name, 0, None, &look).into_any_element());
                rows.extend(worth);
            }
        }
        if !words.is_empty() {
            let look_for = format!("Look for “{words}” in the store");
            rows.push(
                Row::new("extension-search", look_for)
                    .lead(
                        Glyph::new(Sign::Search)
                            .size(size::icon_s())
                            .color(look.ink.secondary),
                    )
                    .on_press(act(cx, |s, w, cx| s.look_in_store(w, cx)))
                    .into_any_element(),
            );
        }
        #[cfg(windows)]
        rows.push(
            div()
                .id("extension-limits-beside")
                .role(gpui::Role::ListItem)
                .aria_label(WINDOWS_LIMITS)
                .flex_none()
                .min_w_0()
                .p(space::s8())
                .step(text::small())
                .text_color(look.ink.tertiary)
                .whitespace_normal()
                .child(WINDOWS_LIMITS)
                .into_any_element(),
        );
        let menu = Menu::new("extensions-menu", size::menu_wide()).group(vec![
            self.item("open-store", "Open the store", cx, |s, w, cx| {
                s.open_from_place(STORE.into(), "Chrome Web Store".into(), w, cx)
            })
            .sign(Sign::Outside),
            self.item("add-file", "Add from a file", cx, |s, _, cx| {
                s.extension_file(cx)
            })
            .sign(Sign::File),
        ]);
        let top = Top::new("Extensions", self.side_inset());
        let top = self.top_end(top, Panel::Extensions, true, Some(menu), cx);
        let mut find = Find::new(&line, "Find or add an extension");
        if !words.is_empty() {
            find = find.end(
                Button::icon("find-clear", Sign::Close, "Clear")
                    .kind(ButtonKind::Bare)
                    .size(ButtonSize::Small)
                    .on_press(act(cx, |s, w, cx| {
                        s.clear_line(HERE, w, cx);
                        s.focus_line(HERE, w, cx);
                    })),
            );
        }
        let list = div()
            .id("extensions-rows")
            .role(gpui::Role::List)
            .aria_label("Extensions")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .pb(space::s16())
            .children(rows);
        #[cfg(windows)]
        let list = list.track_scroll(self.extension_scroll());
        self.place_frame(HERE, "extensions-beside", cx)
            .gap(space::s4())
            .px(beside::pad())
            .child(top)
            .child(find)
            .child(list)
            .into_any_element()
    }

    fn look_in_store(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let line = self.places.hands.at(HERE).line.as_ref();
        let words = line.map(|(line, _)| line.read(cx).value().trim().to_owned());
        let Some(words) = words.filter(|words| !words.is_empty()) else {
            return;
        };
        let Ok(mut url) = url::Url::parse(STORE) else {
            return;
        };
        if let Ok(mut path) = url.path_segments_mut() {
            path.pop_if_empty().push("search").push(&words);
        }
        self.open_from_place(url.into(), "Chrome Web Store".into(), w, cx);
    }

    fn extension_row(
        &mut self,
        e: &Extension,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let install = e.install;
        let n = super::super::listed::key(install) as usize;
        let open = self.everyday.added.open == Some(install);
        let (words, tone) = state(e);
        let said = match tone {
            Tone::Bad => Said::new(words).ink(look.status.bad.text).lines(2),
            Tone::Wait => Said::new(words).ink(look.status.wait.text).lines(2),
            _ if !e.description.is_empty() && !open => Said::new(e.description.clone()),
            _ if !e.enabled => Said::new(super::reach(e)),
            _ => Said::new(words),
        };
        let shell = cx.weak_entity();
        let switch = Switch::new(("extension-on", n), e.name.clone(), e.enabled).on_change(
            move |on, _, cx| {
                let ask = ExtensionAsk::Enable(install, on);
                let _ = shell.update(cx, |this, cx| this.extend(ask, cx));
            },
        );
        let face = div()
            .when(!e.enabled, |el| el.opacity(0.5))
            .child(self.extension_picture(e, size::control_m(), cx));
        let mut row = Row::new(("extension", n), e.name.clone())
            .face(face)
            .under(said)
            .cursor(open, false)
            .on_press(act(cx, move |this, _, cx| {
                let open = this.everyday.added.open == Some(install);
                this.everyday.added.open = (!open).then_some(install);
                this.everyday.settings.forget("extension-site");
                cx.notify();
            }));
        if !e.enabled {
            row = row.quiet();
        }
        // One that waits for a word says so without being opened.
        if e.held.is_some() {
            let id = e.id.clone();
            row = row.answer(
                Button::new(("extension-update", n), "Review")
                    .size(ButtonSize::Small)
                    .on_press(act(cx, move |this, _, cx| {
                        this.review_extension(id.clone(), ExtensionAsk::ReviewUpdate(install), cx)
                    })),
            );
        } else if e.enabled && e.failure.is_some() {
            row = row.answer(
                Button::new(("extension-retry", n), "Try again")
                    .size(ButtonSize::Small)
                    .on_press(act(cx, move |this, _, cx| {
                        this.extend(ExtensionAsk::Retry(install), cx)
                    })),
            );
        } else if open {
            row = row.answer(switch);
        } else {
            row = row.does(switch);
        }
        if open {
            let facts = self.facts(e, true, window, cx);
            // A press on what is said of it is not one on its row.
            let facts = facts
                .pb(space::s8())
                .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation());
            row = row.below(facts);
        }
        super::super::history::with_menu(row, crate::shell::menu::Subject::Extension(install), cx)
    }

    fn worth_beside(
        &mut self,
        all: &[Extension],
        said: &impl Fn(&str, &str) -> bool,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        self.read_worth();
        let left = WORTH.iter().enumerate();
        let left = left.filter(|(_, w)| !all.iter().any(|e| e.id == w.id) && said(w.name, w.does));
        left.map(|(n, w)| {
            let reads = self.store_reads(w.id);
            let seen = self.everyday.added.pictures.get(n).cloned();
            Row::new(("worth", n), w.name)
                .face(picture(seen, w.name, size::control_m(), cx))
                .under(Said::new(w.does))
                .answer(
                    Button::new(("extension-get", n), "Get")
                        .spoken(format!("Get {}", w.name))
                        .size(ButtonSize::Small)
                        .busy(reads.then_some(Turning::Going))
                        .on_press(act(cx, |this, _, cx| this.get_worth(w, cx))),
                )
                .into_any_element()
        })
        .collect()
    }
}
