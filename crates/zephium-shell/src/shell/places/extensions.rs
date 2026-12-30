//! What was added to the browser: what each extension may do and where, what
//! it costs, and a few that are worth adding.

mod beside;

use std::{collections::HashMap, sync::Arc, time::Duration};

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, img, AnyElement, Context, Div, InteractiveElement as _, IntoElement, ParentElement,
    Pixels, RenderImage, SharedString, StatefulInteractiveElement as _, Styled, Window,
};
use zephium_core::ids::ExtensionInstallId;
use zephium_host::extensions::{requested, Extension, ExtensionAsk, Extensions, SiteAccess};
use zephium_ui::material::{Lit as _, Reach, Relief};
use zephium_ui::parts::place::{Empty, GroupHead, PlaceHead};
use zephium_ui::parts::{
    Body, Button, ButtonKind, ButtonSize, Chip, KeyHint, Menu, MenuButton, MenuItem, Opens,
    Segment, Segmented, Switch, TextField, Tone, Turning, Typed as _,
};
use zephium_ui::sign::{Glyph, Sign};
use zephium_ui::tokens::{line, radius, size, space, text, ActiveLook as _};

use super::{act, hands::At, Panel};
use crate::shell::Shell;

#[derive(Default)]
pub(in crate::shell) struct Added {
    pub(in crate::shell) open: Option<ExtensionInstallId>,
    /// What each takes for itself, in megabytes. One that sleeps takes none.
    pub(in crate::shell) weights: HashMap<ExtensionInstallId, u64>,
    weighing: Option<gpui::Task<()>>,
    /// Why they could not be read.
    unread: Option<&'static str>,
    pictures: Vec<Arc<RenderImage>>,
}

/// Most take less than this for themselves.
const MUCH: u64 = 150;
const WEIGH: Duration = Duration::from_secs(4);
const STORE: &str = "https://chromewebstore.google.com/";

struct Worth {
    id: &'static str,
    name: &'static str,
    does: &'static str,
    picture: &'static [u8],
}

macro_rules! worth {
    ($($id:literal $file:literal $name:literal $does:literal)*) => {
        &[$(Worth {
            id: $id,
            name: $name,
            does: $does,
            picture: include_bytes!(concat!("../../../assets/extensions/", $file, ".png")),
        }),*]
    };
}

/// Each was used here before it came on this list.
const WORTH: &[Worth] = worth! {
    "nngceckbapebfimnlniiiahkandclblb" "bitwarden" "Bitwarden" "Your passwords, on every device"
    "aeblfdkhhhdcdjpifhhbdiojplfjncoa" "1password" "1Password" "Fills in passwords and cards"
    "bhghoamapcdpbohphigoooaddinpkbai" "authenticator" "Authenticator" "Codes for two-step sign-in"
    "kbfnbcaeplbcioakkpcpgfkobkghlhen" "grammarly" "Grammarly" "Checks your English as you type"
    "oldceeleldhonbafppcapldpdifcinji" "languagetool" "LanguageTool" "Checks over 30 languages"
    "aapbdbdomjkkjkaonfhkkikfgjllcleb" "google-translate" "Google Translate" "Translates what you select"
    "eimadpbcbfnmbkopoojfekhnkhdbieeh" "dark-reader" "Dark Reader" "Makes every site dark"
    "chphlpgkkbolifaimnlloiipkdnihall" "onetab" "OneTab" "Turns your open pages into a list"
    "dbepggeogbaibhgnhhndojpepiihcmeb" "vimium" "Vimium" "The web by keyboard"
    "mnjggcdmjocbbbhaepdhchncahnbgone" "sponsorblock" "SponsorBlock" "Skips sponsors in videos"
    "nffaoalbilbmmfgbnbgppjihopabppdk" "video-speed-controller" "Video Speed Controller" "Any video at any speed"
    "knheggckgoiihginacbkhaalnibhilkk" "notion-web-clipper" "Notion Web Clipper" "Saves pages to Notion"
};

/// Whether it asks for every site there is.
fn everywhere(e: &Extension) -> bool {
    e.hosts
        .iter()
        .any(|h| h == "<all_urls>" || h.contains("://*/"))
}

/// Where it works, in a few words.
fn reach(e: &Extension) -> String {
    match &e.access {
        _ if e.hosts.is_empty() => "Sees no sites".into(),
        SiteAccess::All if everywhere(e) => "Works on every site".into(),
        SiteAccess::All => match super::settings_owned::reach(&e.hosts) {
            Some(sites) => format!("Works on {sites}"),
            None => "Sees no sites".into(),
        },
        SiteAccess::Sites { sites } if sites.is_empty() => "Works on no site yet".into(),
        SiteAccess::Sites { sites } => {
            format!("Works on {}", super::settings_owned::listed(sites))
        }
        SiteAccess::Click => "Works on a page when you press it".into(),
    }
}

/// The one thing to know about it now.
fn state(e: &Extension) -> (String, Tone) {
    let scripts = |w: &&String| w.starts_with("Scripts you add");
    if let Some(why) = e.failure.as_ref().filter(|_| e.enabled) {
        (format!("Couldn’t start. {why}"), Tone::Bad)
    } else if e.held.is_some() {
        let words = "A new version waits, because it asks for more";
        (words.into(), Tone::Wait)
    } else if !e.enabled {
        ("Off".into(), Tone::Plain)
    } else if let Some(not) = e.limitations.iter().find(scripts) {
        (not.clone(), Tone::Plain)
    } else {
        (reach(e), Tone::Plain)
    }
}

fn megabytes(size: u64) -> String {
    if size < 1000 {
        format!("{size} MB")
    } else {
        format!("{:.1} GB", size as f64 / 1000.)
    }
}

impl Shell {
    pub(in crate::shell) fn added(&self) -> Arc<Extensions> {
        let view = self.everyday.view.as_ref();
        view.map(|v| v.extensions.value.clone()).unwrap_or_default()
    }

    /// Looks at what each takes, for as long as the place is there.
    pub(super) fn weigh(&mut self, cx: &mut Context<Self>) {
        if self.everyday.added.weighing.is_some() || !cfg!(target_os = "macos") {
            return;
        }
        let task = cx.spawn(async move |this, cx| loop {
            let asked = this.update(cx, |s, _| {
                if !s.in_sight(Panel::Extensions) {
                    s.everyday.added.weighing = None;
                    return None;
                }
                let main = s.pages.borrow().main.clone()?;
                let main = main.borrow();
                let (tell, told) = tokio::sync::oneshot::channel();
                main.engine
                    .web_extension_weights(main.scope().profile, move |all| {
                        let _ = tell.send(all);
                    });
                Some(told)
            });
            let Ok(Some(told)) = asked else { return };
            let Ok(all) = told.await else { return };
            // Tens are enough, and nothing is drawn while they stay.
            let tens = |(id, bytes): (_, u64)| (id, (bytes as f64 / 1e7).round() as u64 * 10);
            let weights: HashMap<_, _> = all.into_iter().map(tens).collect();
            let done = this.update(cx, |s, cx| {
                if s.everyday.added.weights != weights {
                    s.everyday.added.weights = weights;
                    cx.notify();
                }
            });
            if done.is_err() {
                return;
            }
            cx.background_executor().timer(WEIGH).await;
        });
        self.everyday.added.weighing = Some(task);
    }

    /// Opens the place at one of them, where it stands already or in the card.
    pub(in crate::shell) fn show_extension(
        &mut self,
        install: Option<ExtensionInstallId>,
        cx: &mut Context<Self>,
    ) {
        self.everyday.added.open = install;
        self.everyday.settings.forget("extension-site");
        self.bring(Panel::Extensions, cx);
    }

    pub(super) fn arrive_extensions(&mut self, cx: &mut Context<Self>) {
        self.weigh(cx);
        self.browse_then(
            crate::model::Ask::Extension(ExtensionAsk::List),
            |this, done, cx| {
                this.everyday.added.unread = done.err();
                cx.notify();
            },
            cx,
        );
    }

    pub(in crate::shell) fn extension_picture(
        &self,
        e: &Extension,
        side: Pixels,
        cx: &Context<Self>,
    ) -> AnyElement {
        let board = self.board.borrow();
        let found = board.extensions.get(&e.id).and_then(|e| e.icon.clone());
        picture(found, &e.name, side, cx)
    }

    pub(super) fn render_extensions(
        &mut self,
        wide: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let added = self.added();
        let all = &added.installed;
        let unread = self.everyday.added.unread;
        let weights = &self.everyday.added.weights;
        let sum: u64 = all.iter().filter_map(|e| weights.get(&e.install)).sum();
        let about = match (all.len(), sum) {
            (0, _) => None,
            (n, sum) if sum >= MUCH => Some(format!("{n} added, {} of memory now", megabytes(sum))),
            (n, _) => Some(format!("{n} added")),
        };
        let mut head = PlaceHead::new("Extensions")
            .end(
                Button::new("extension-file", "From a file")
                    .kind(ButtonKind::Bare)
                    .on_press(act(cx, |this, _, cx| this.extension_file(cx))),
            )
            .end(
                Button::new("extension-store", "Open the store")
                    .sign(Sign::Outside)
                    .on_press(act(cx, |this, w, cx| {
                        this.open_from_place(STORE.into(), "Chrome Web Store".into(), w, cx)
                    })),
            );
        if let Some(about) = about {
            head = head.about(about);
        }
        let mut column = div()
            .flex()
            .flex_col()
            .flex_none()
            .w(wide)
            .mx_auto()
            .pb(space::s32())
            .gap(space::s24())
            .child(head);
        #[cfg(windows)]
        {
            let heading = "Extension limits on Windows";
            let limits = "Extensions can’t open side panels, replace the new tab page or use native messaging to talk to other apps.";
            column = column.child(
                div()
                    .id("windows-extension-limits")
                    .role(gpui::Role::Group)
                    .aria_label(format!("{heading}. {limits}"))
                    .child(Empty::new(heading, limits)),
            );
        }
        if let Some(why) = unread {
            column = column.child(Empty::new("Your extensions couldn’t be read", why));
        }
        if !all.is_empty() {
            column = column.child(self.lines_of(all, window, cx));
        }
        if let Some(view) = self.everyday.view.as_ref()
            && let zephium_host::migration::MigrationState::Done(report) = view.bringing.as_ref()
            && let Some(previous) = report.extensions.get(&view.profiles.value.current)
        {
            let mut rows = Vec::new();
            for (n, item) in previous.iter().enumerate() {
                let id = item.id.as_str().to_owned();
                if all.iter().any(|e| e.id == id) {
                    continue;
                }
                let name = if item.name.trim().is_empty() {
                    id.clone()
                } else {
                    item.name.clone()
                };
                let file = item.sideloaded;
                let label = if file { "Choose file" } else { "Review access" };
                rows.push(
                    div()
                        .flex()
                        .items_center()
                        .gap(space::s12())
                        .child(
                            div()
                                .min_w_0()
                                .flex_1()
                                .one_line()
                                .step(text::label())
                                .child(name.clone()),
                        )
                        .child(
                            Button::new(("bring-extension", n), label)
                                .spoken(format!("{label} for {name}"))
                                .size(ButtonSize::Small)
                                .on_press(act(cx, move |s, _, cx| {
                                    if file {
                                        s.extension_file(cx)
                                    } else {
                                        s.review_extension(
                                            id.clone(),
                                            ExtensionAsk::ReviewListing(format!(
                                                "{STORE}detail/{id}"
                                            )),
                                            cx,
                                        );
                                    }
                                })),
                        ),
                );
            }
            if !rows.is_empty() {
                column = column.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(space::s8())
                        .child(GroupHead::new("previous-extensions", "From Zephium 1.0", 0))
                        .children(rows),
                );
            }
        }
        column = column.children(self.worth(all, wide, cx));
        self.place_frame(At::Extensions, "extensions-place", cx)
            .child(
                div()
                    .id("extensions-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(column),
            )
            .into_any_element()
    }

    /// One under the other, each opening where it stands.
    fn lines_of(
        &mut self,
        all: &[Extension],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let mut group = div()
            .flex()
            .flex_col()
            .bg(look.tone.raised)
            .lit(radius::card(), look.edge(Relief::Level, Reach::Panel));
        for (n, e) in all.iter().enumerate() {
            let open = self.everyday.added.open == Some(e.install);
            let line = self.line_of(n, e, open, cx);
            group = group
                .when(n > 0, |el| el.child(rule(cx)))
                .child(line)
                .when(open, |el| {
                    let facts = self.facts(e, false, window, cx);
                    let beside = space::s12() + size::control_l() + space::s12();
                    el.child(
                        facts
                            .pl(beside)
                            .pr(space::s12())
                            .pt(space::s4())
                            .pb(space::s16()),
                    )
                });
        }
        group.into_any_element()
    }

    /// Its picture, its name, how it is, and what is done with it most.
    fn line_of(&self, n: usize, e: &Extension, open: bool, cx: &Context<Self>) -> AnyElement {
        let look = cx.look();
        let install = e.install;
        let turn = move |this: &mut Self, cx: &mut Context<Self>| {
            let open = this.everyday.added.open == Some(install);
            this.everyday.added.open = (!open).then_some(install);
            this.everyday.settings.forget("extension-site");
            cx.notify();
        };
        div()
            .id(("extension", n))
            .role(gpui::Role::Button)
            .aria_label(e.name.clone())
            .aria_expanded(open)
            .tab_index(0)
            .focus_visible(|el| el.shadow(look.focus_shadow()))
            .flex()
            .items_center()
            .gap(space::s12())
            .min_h(size::table_row() + space::s16())
            .px(space::s12())
            .on_click(cx.listener(move |this, _, _, cx| turn(this, cx)))
            .child(
                div()
                    .when(!e.enabled, |el| el.opacity(0.5))
                    .child(self.extension_picture(e, size::control_l(), cx)),
            )
            .child(self.names(e, cx))
            .child(self.extension_controls(n, e, cx))
            .child(
                div()
                    .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        Button::icon(
                            ("extension-facts", n),
                            if open { Sign::Up } else { Sign::Down },
                            if open { "Less" } else { "What it may do" },
                        )
                        .kind(ButtonKind::Bare)
                        .size(ButtonSize::Small)
                        .on_press(act(cx, move |this, _, cx| turn(this, cx))),
                    ),
            )
            .into_any_element()
    }

    fn names(&self, e: &Extension, cx: &Context<Self>) -> Div {
        let look = cx.look();
        let (words, tone) = state(e);
        let ink = match tone {
            Tone::Bad => look.status.bad.text,
            Tone::Wait => look.status.wait.text,
            _ => look.ink.tertiary,
        };
        let much = self.everyday.added.weights.get(&e.install);
        let much = much.filter(|m| **m >= MUCH && tone == Tone::Plain && e.enabled);
        let words = match much {
            Some(much) => format!("{words} · {} of memory", megabytes(*much)),
            None => words,
        };
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .gap(space::s2())
            .child(
                div()
                    .step(text::label())
                    .text_color(if e.enabled {
                        look.ink.primary
                    } else {
                        look.ink.secondary
                    })
                    .one_line()
                    .child(e.name.clone()),
            )
            .child(
                div()
                    .step(text::small())
                    .text_color(ink)
                    .one_line()
                    .child(words),
            )
    }

    fn extension_controls(&self, n: usize, e: &Extension, cx: &Context<Self>) -> Div {
        let install = e.install;
        let small = |id: &'static str, words: &'static str| {
            Button::new((id, n), words).size(ButtonSize::Small)
        };
        let asks = self.store_reads(&e.id);
        let shell = cx.weak_entity();
        let pinned = e.pinned;
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(space::s8())
            // A press on one of these is not one on the line.
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .when(e.held.is_some(), |el| {
                let id = e.id.clone();
                el.child(
                    small("extension-update", "Review")
                        .spoken(format!("Review the new version of {}", e.name))
                        .busy(asks.then_some(Turning::Going))
                        .on_press(act(cx, move |this, _, cx| {
                            this.review_extension(
                                id.clone(),
                                ExtensionAsk::ReviewUpdate(install),
                                cx,
                            )
                        })),
                )
            })
            .when(e.enabled && e.failure.is_some(), |el| {
                el.child(
                    small("extension-retry", "Try again")
                        .spoken(format!("Try {} again", e.name))
                        .on_press(act(cx, move |this, _, cx| {
                            this.extend(ExtensionAsk::Retry(install), cx)
                        })),
                )
            })
            .when(e.enabled, |el| {
                el.child(
                    Button::icon(
                        ("extension-pin", n),
                        Sign::Pushpin,
                        if pinned {
                            "Unpin from the page bar"
                        } else {
                            "Pin to the page bar"
                        },
                    )
                    .kind(ButtonKind::Bare)
                    .size(ButtonSize::Small)
                    .on(pinned)
                    .spoken(if pinned {
                        format!("Unpin {} from the page bar", e.name)
                    } else {
                        format!("Pin {} to the page bar", e.name)
                    })
                    .on_press(act(cx, move |this, _, cx| {
                        this.extend(ExtensionAsk::Pin(install, !pinned), cx)
                    })),
                )
            })
            .child(
                Switch::new(("extension-on", n), e.name.clone(), e.enabled).on_change(
                    move |on, _, cx| {
                        let ask = ExtensionAsk::Enable(install, on);
                        let _ = shell.update(cx, |this, cx| this.extend(ask, cx));
                    },
                ),
            )
    }

    /// Everything else there is to know about it, and to decide.
    /// `narrow` where the names of the facts stand over them.
    fn facts(
        &mut self,
        e: &Extension,
        narrow: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let look = cx.look();
        let install = e.install;
        let fact = |name: &'static str, value: AnyElement| {
            div()
                .flex()
                .map(|el| match narrow {
                    true => el.flex_col().gap(space::s4()),
                    false => el.gap(space::s16()),
                })
                .child(
                    div()
                        .flex_none()
                        .when(!narrow, |el| el.w(size::kept()))
                        .when(name == "Works on" && !narrow, |el| el.pt(space::s6()))
                        .step(if narrow { text::small() } else { text::body() })
                        .text_color(look.ink.tertiary)
                        .child(name),
                )
                .child(
                    div()
                        .when(!narrow, |el| el.flex_1())
                        .min_w_0()
                        .step(text::body())
                        .text_color(look.ink.primary)
                        .child(value),
                )
        };
        let lines = |words: &[String]| {
            div()
                .flex()
                .flex_col()
                .gap(space::s4())
                .children(words.iter().cloned().map(|w| div().child(w)))
                .into_any_element()
        };
        let sites = (!e.hosts.is_empty()).then(|| self.sites_of(e, narrow, window, cx));
        let weight = self.everyday.added.weights.get(&install).copied();
        let weight = match weight {
            _ if !e.running || !cfg!(target_os = "macos") => None,
            Some(much) if much >= MUCH => Some(format!(
                "{} now, which is a lot. Most take less than 100 MB.",
                megabytes(much)
            )),
            Some(much) => Some(format!("{} now", megabytes(much.max(10)))),
            None => Some("Nothing now. It sleeps until it is needed.".into()),
        };
        let keys = e.shortcuts.iter().map(|(what, keys)| {
            div()
                .flex()
                .items_center()
                .gap(space::s12())
                .child(div().min_w_0().one_line().child(what.clone()))
                .child(KeyHint(keys.clone().into()))
        });
        // What it asked for reaches only as far as it is allowed to now.
        let far = match &e.access {
            SiteAccess::All => None,
            SiteAccess::Sites { sites } if sites.is_empty() => None,
            SiteAccess::Sites { .. } => Some("Read and change your data on these sites"),
            SiteAccess::Click => Some("Read and change your data on the page you press it on"),
        };
        let may: Vec<String> = e
            .warnings
            .iter()
            .filter_map(|w| match &e.access {
                _ if !w.starts_with("Read and change") => Some(w.clone()),
                SiteAccess::All => Some(w.clone()),
                _ => far.map(str::to_owned),
            })
            .collect();
        let from = if e.sideloaded {
            "from a file"
        } else {
            "from the store"
        };
        let id = e.id.clone();
        let name: SharedString = e.name.clone().into();
        let foot = div()
            .flex()
            .when(narrow, |el| el.flex_wrap())
            .items_center()
            .gap(space::s8())
            .children(self.extension_opener(install, cx))
            .when(e.options.is_some() && e.running, |el| {
                el.child(
                    Button::new("extension-options", "Its settings")
                        .size(ButtonSize::Small)
                        .on_press(act(cx, move |this, w, cx| {
                            this.open_options(install, w, cx)
                        })),
                )
            })
            .when(!e.sideloaded && !narrow, |el| {
                el.child(
                    Button::new("extension-listing", "Its page in the store")
                        .kind(ButtonKind::Bare)
                        .size(ButtonSize::Small)
                        .on_press(act(cx, move |this, w, cx| {
                            let url = format!("{STORE}detail/{id}");
                            this.open_from_place(url, name.to_string(), w, cx)
                        })),
                )
            })
            .when(!narrow, |el| {
                el.child(div().flex_1()).child(
                    div()
                        .step(text::small())
                        .text_color(look.ink.tertiary)
                        .child(format!("{} {from}", e.version)),
                )
            })
            .child(
                Button::new("extension-remove", "Remove…")
                    .kind(match e.options.as_ref().filter(|_| e.running) {
                        Some(_) => ButtonKind::Bare,
                        None => ButtonKind::Soft,
                    })
                    .size(ButtonSize::Small)
                    .on_press({
                        let id = e.id.clone();
                        act(cx, move |this, _, cx| {
                            this.ask_remove(id.clone(), install, cx)
                        })
                    }),
            );
        div()
            .flex()
            .flex_col()
            .gap(space::s12())
            .when(!e.description.is_empty(), |el| {
                el.child(
                    div()
                        .step(text::body())
                        .text_color(look.ink.secondary)
                        .lines(2)
                        .child(e.description.clone()),
                )
            })
            .children(sites.map(|sites| fact("Works on", sites)))
            .child(fact(
                "It can",
                if may.is_empty() {
                    lines(&["Work without seeing your pages".into()])
                } else {
                    lines(&may)
                },
            ))
            .when(!e.limitations.is_empty(), |el| {
                el.child(fact("Not in Zephium", lines(&e.limitations)))
            })
            .when(!e.shortcuts.is_empty(), |el| {
                let keys = div().flex().flex_col().gap(space::s6()).children(keys);
                el.child(fact("Shortcuts", keys.into_any_element()))
            })
            .children(weight.map(|w| fact("Memory", w.into_any_element())))
            .child(foot)
    }

    /// Where it may read and change pages.
    fn sites_of(
        &mut self,
        e: &Extension,
        narrow: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let install = e.install;
        let every = if everywhere(e) {
            "Every site"
        } else {
            "The sites it asks for"
        };
        let mut ways = vec![(every, SiteAccess::All)];
        let few = match &e.access {
            SiteAccess::Sites { sites } => Some(sites.clone()),
            _ => None,
        };
        let front = self
            .open_page_id()
            .and_then(|id| self.page_state(id))
            .and_then(|p| url::Url::parse(&p.url).ok())
            .and_then(|u| u.host_str().map(str::to_owned))
            .filter(|site| requested(&e.hosts, site));
        ways.push((
            "Only some",
            SiteAccess::Sites {
                sites: few
                    .clone()
                    .unwrap_or_else(|| front.iter().cloned().collect()),
            },
        ));
        if cfg!(target_os = "macos") {
            ways.push(("When I press it", SiteAccess::Click));
        }
        let at = match &e.access {
            SiteAccess::All => 0,
            SiteAccess::Sites { .. } => 1,
            SiteAccess::Click => 2,
        };
        let choice = if narrow {
            self.reach_menu(install, ways, at, cx)
        } else {
            let shell = cx.weak_entity();
            let names = ways.iter().map(|(name, _)| Segment::new(*name)).collect();
            Segmented::new("extension-sites", "Works on", names, at)
                .on_change(move |n, _, cx| {
                    let ask = ExtensionAsk::Access(install, ways[n].1.clone());
                    let _ = shell.update(cx, |this, cx| this.extend(ask, cx));
                })
                .into_any_element()
        };
        let Some(sites) = few else {
            return div().flex().child(choice).into_any_element();
        };
        let input = self.typed(
            "extension-site",
            "Add a site",
            String::new(),
            move |this, words, cx| {
                let words = words.trim().trim_start_matches("www.").to_lowercase();
                let site = url::Url::parse(&words)
                    .ok()
                    .and_then(|u| u.host_str().map(str::to_owned))
                    .unwrap_or(words);
                let Some(open) = this.everyday.added.open else {
                    return false;
                };
                let added = this.added();
                let Some(e) = added.installed.iter().find(|e| e.install == open) else {
                    return false;
                };
                if site.is_empty() {
                    return false;
                }
                if !requested(&e.hosts, &site) {
                    let words = format!("{} doesn’t ask for {site}.", e.name);
                    this.say(Sign::Extensions, words, None, cx);
                    return false;
                }
                let mut sites = match &e.access {
                    SiteAccess::Sites { sites } => sites.clone(),
                    _ => Vec::new(),
                };
                if !sites.contains(&site) {
                    sites.push(site);
                }
                this.extend(ExtensionAsk::Access(open, SiteAccess::Sites { sites }), cx);
                true
            },
            window,
            cx,
        );
        let chips = sites.iter().enumerate().map(|(n, site)| {
            let mut left = sites.clone();
            left.remove(n);
            Chip::new(("extension-site-off", n), site.clone())
                .removable()
                .on_press(act(cx, move |this, _, cx| {
                    let sites = left.clone();
                    this.extend(
                        ExtensionAsk::Access(install, SiteAccess::Sites { sites }),
                        cx,
                    )
                }))
        });
        let here = front.filter(|f| !sites.contains(f)).map(|site| {
            let mut more = sites.clone();
            more.push(site.clone());
            Chip::new("extension-site-here", site)
                .sign(Sign::Add)
                .on_press(act(cx, move |this, _, cx| {
                    let sites = more.clone();
                    this.extend(
                        ExtensionAsk::Access(install, SiteAccess::Sites { sites }),
                        cx,
                    )
                }))
        });
        div()
            .flex()
            .flex_col()
            .gap(space::s8())
            .child(div().flex().child(choice))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(space::s6())
                    .children(chips)
                    .children(here)
                    .child(TextField::new(&input, "Add a site", size::kept() * 1.4)),
            )
            .into_any_element()
    }

    /// Where it works, as one button for the card.
    fn reach_menu(
        &self,
        install: ExtensionInstallId,
        ways: Vec<(&'static str, SiteAccess)>,
        at: usize,
        cx: &Context<Self>,
    ) -> AnyElement {
        let now = ways[at].0;
        let rows = ways.into_iter().enumerate().map(|(n, (name, access))| {
            let run = move |s: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
                s.extend(ExtensionAsk::Access(install, access.clone()), cx)
            };
            let item: MenuItem = self.item(("reach", n), name, cx, run);
            if n == at {
                item.ticked()
            } else {
                item
            }
        });
        let menu = Menu::new("reach-menu", size::menu_wide()).group(rows.collect());
        Opens::new(
            "extension-reach",
            move |open, press| {
                MenuButton::new("extension-reach-button", now)
                    .size(ButtonSize::Small)
                    .open(open)
                    .on_press(move |window, cx| press(window, cx))
            },
            Body::Menu(menu),
        )
        .into_any_element()
    }

    fn read_worth(&mut self) {
        if self.everyday.added.pictures.is_empty() {
            let read = |w: &Worth| crate::media::decode(w.picture, 64).map(Arc::new);
            self.everyday.added.pictures = WORTH.iter().filter_map(read).collect();
        }
    }

    fn get_worth(&mut self, w: &Worth, cx: &mut Context<Self>) {
        let listing = ExtensionAsk::ReviewListing(format!("{STORE}detail/{}", w.id));
        self.review_extension(w.id.into(), listing, cx)
    }

    /// A few to begin with, without those that are there.
    fn worth(
        &mut self,
        all: &[Extension],
        wide: Pixels,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let look = cx.look();
        self.read_worth();
        let left = WORTH
            .iter()
            .enumerate()
            .filter(|(_, w)| !all.iter().any(|e| e.id == w.id));
        let across = if wide < size::menu_wide() * 3. {
            2.
        } else {
            3.
        };
        let one = (wide - space::s8() * (across - 1.)) / across;
        let cards = left.map(|(n, w)| {
            let reads = self.store_reads(w.id);
            div()
                .flex()
                .items_center()
                .gap(space::s12())
                .w(one.floor())
                .p(space::s12())
                .bg(look.tone.raised)
                .lit(radius::card(), look.edge(Relief::Level, Reach::Panel))
                .child(picture(
                    self.everyday.added.pictures.get(n).cloned(),
                    w.name,
                    size::control_m(),
                    cx,
                ))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .step(text::label())
                                .text_color(look.ink.primary)
                                .lines(2)
                                .child(w.name),
                        )
                        .child(
                            div()
                                .step(text::small())
                                .text_color(look.ink.tertiary)
                                .lines(2)
                                .child(w.does),
                        ),
                )
                .child(
                    Button::new(("extension-get", n), "Get")
                        .spoken(format!("Get {}", w.name))
                        .size(ButtonSize::Small)
                        .busy(reads.then_some(Turning::Going))
                        .on_press(act(cx, |this, _, cx| this.get_worth(w, cx))),
                )
        });
        let cards: Vec<_> = cards.collect();
        (!cards.is_empty()).then(|| {
            div()
                .flex()
                .flex_col()
                .gap(space::s8())
                .child(GroupHead::new("worth", "Worth adding", 0))
                .child(div().flex().flex_wrap().gap(space::s8()).children(cards))
                .into_any_element()
        })
    }
}

/// A line between two of them, from where their words begin.
fn rule(cx: &Context<Shell>) -> Div {
    div()
        .h(line::edge())
        .ml(space::s12() + size::control_l() + space::s12())
        .bg(cx.look().fill.quiet)
}

fn picture(
    found: Option<Arc<RenderImage>>,
    name: &str,
    side: Pixels,
    cx: &Context<Shell>,
) -> AnyElement {
    match found {
        Some(image) => img(image)
            .flex_none()
            .size(side)
            .rounded(side * 0.22)
            .into_any_element(),
        None => {
            let look = cx.look();
            let first: String = name.chars().take(1).flat_map(char::to_uppercase).collect();
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(side)
                .rounded(side * 0.22)
                .bg(look.fill.quiet)
                .step(text::label())
                .text_color(look.ink.secondary)
                .child(first)
                .into_any_element()
        }
    }
}
