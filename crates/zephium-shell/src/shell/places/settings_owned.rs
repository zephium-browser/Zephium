//! The settings other owners answer for: downloads, what sites may do, the
//! agent and extensions. Each shows what its owner says, never a guess.

use gpui::{div, AnyElement, Context, IntoElement, ParentElement, SharedString, Styled, Window};
use zephium_core::downloads::DownloadCall;
use zephium_core::permissions::{RememberedPagePermission, SitePermission, SitePermissionKind};
use zephium_core::preferences::{Preference as P, PreferenceValue as V};
use zephium_host::contract::Ask;
use zephium_host::extensions::{Extension, ExtensionAsk, Review, SiteAccess};
use zephium_host::sites::SiteAsk;
use zephium_ui::material::{Lit as _, Reach, Relief};
use zephium_ui::parts::{
    Button, ButtonKind, ButtonSize, SettingRow, Switch, TextField, Typed as _,
};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{radius, size, space, text, ActiveLook as _};

use super::{act, Panel};
use crate::shell::Shell;

pub(super) type Row = (String, AnyElement);

/// What a decision is about, whichever way it went.
pub(in crate::shell) fn about(given: &SitePermission) -> String {
    use SitePermissionKind as K;
    let name = match given.kind {
        K::Camera => "Camera",
        K::Microphone => "Microphone",
        K::Geolocation => "Location",
        K::Notifications => "Notifications",
        K::ClipboardRead => "Clipboard",
        K::Midi => "Music devices",
        K::Sensors => "Motion sensors",
        K::LocalFonts => "Fonts",
        K::AutomaticDownloads => "Many downloads",
        K::Popups => "Pop-up windows",
        K::Downloads => "Downloads",
        K::AppLinks => match &given.scheme {
            Some(scheme) => return format!("Opens {scheme} links"),
            None => "Opens other apps",
        },
    };
    name.to_owned()
}

pub(super) fn what(given: &SitePermission) -> String {
    let name = about(given);
    match (given.decision, given.kind) {
        (RememberedPagePermission::Allow, _) => name,
        (_, SitePermissionKind::AppLinks) => format!("Never {}", name.to_lowercase()),
        _ => format!("No {}", name.to_lowercase()),
    }
}

/// Names one after another, the last with an "and", a few at most.
fn listed(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [first @ .., last] if first.len() < 4 => format!("{} and {last}", first.join(", ")),
        [a, b, c, rest @ ..] => format!("{a}, {b}, {c} and {} more", rest.len()),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    }
}

/// The sites an extension asks for, in words.
fn reach(hosts: &[String]) -> Option<String> {
    if hosts.is_empty() {
        return None;
    }
    if hosts
        .iter()
        .any(|h| h == "<all_urls>" || h.contains("://*/"))
    {
        return Some("every page you open".into());
    }
    let mut sites: Vec<String> = hosts
        .iter()
        .filter_map(|h| h.split("://").nth(1)?.split('/').next())
        .map(|h| h.trim_start_matches("*.").to_owned())
        .collect();
    sites.sort();
    sites.dedup();
    Some(listed(&sites))
}

impl Shell {
    /// Asks the owners for what settings shows, when it opens.
    pub(super) fn read_settings(&mut self, cx: &mut Context<Self>) {
        self.locate_notices(cx);
        // The preferences arrive through the window's normal downloads projection.
        self.store
            .link
            .ask(Ask::Download(DownloadCall::Preferences));
        self.browse(Ask::Site(SiteAsk::List), cx);
        // A library that can't be read says so where extensions are shown.
        self.browse_then(
            Ask::Extension(ExtensionAsk::List),
            |this, done, _| this.everyday.settings.owned.unread = done.err(),
            cx,
        );
    }

    // Downloads ---------------------------------------------------------------

    fn download_setting(&mut self, call: DownloadCall, cx: &mut Context<Self>) {
        self.browse_then(
            Ask::Download(call),
            move |this, done, cx| {
                if let Err(why) = done {
                    this.notice(why, cx)
                }
            },
            cx,
        );
    }

    pub(super) fn saving_rows(&self, cx: &Context<Self>) -> Vec<Row> {
        let view = self.everyday.view.as_ref();
        let Some(now) = view.and_then(|v| v.downloads.value.preferences.as_ref()) else {
            return Vec::new();
        };
        let folder: SharedString = match &now.directory {
            Some(path) => {
                let home = std::env::home_dir();
                let path = std::path::Path::new(path);
                match home.and_then(|h| path.strip_prefix(h).ok().map(|p| p.to_owned())) {
                    Some(in_home) => format!("~/{}", in_home.display()).into(),
                    None => path.display().to_string().into(),
                }
            }
            None => "Your Downloads folder".into(),
        };
        let shell = cx.weak_entity();
        let place = SettingRow::new("download-folder", "Downloads go to")
            .about(folder)
            .control(
                Button::new("download-choose", "Choose folder…")
                    .on_press(act(cx, |this, _, cx| {
                        this.download_setting(DownloadCall::ChooseDirectory, cx)
                    })),
            );
        let name = "Ask where to save each file";
        let asks = SettingRow::new("download-ask", name)
            .about("A window to choose the folder and the name comes up before a download.")
            .control(
                Switch::new("download-ask-switch", name, now.ask_destination).on_change(
                    move |enabled, _, cx| {
                        let _ = shell.update(cx, |this, cx| {
                            let call = DownloadCall::SetAskDestination { enabled };
                            this.download_setting(call, cx)
                        });
                    },
                ),
            );
        vec![
            (
                "downloads go to folder save location".into(),
                place.into_any_element(),
            ),
            (
                "ask where to save each file download".into(),
                asks.into_any_element(),
            ),
        ]
    }

    // Sites -------------------------------------------------------------------

    pub(super) fn blocking_rows(&self, cx: &Context<Self>) -> Vec<Row> {
        let Some(view) = &self.everyday.view else {
            return Vec::new();
        };
        let site = &view.sites.value;
        let on = site.enabled;
        let name = "Block ads and trackers";
        let shell = cx.weak_entity();
        vec![(
            "ads trackers block blocking tracking protection".to_owned(),
            SettingRow::new("blocking", name)
                .about("Pages load without most ads and without what follows you around.")
                .control(
                    Switch::new("blocking-switch", name, on).on_change(move |on, _, cx| {
                        let ask = Ask::Site(SiteAsk::Blocking(on));
                        let _ = shell.update(cx, |this, cx| this.browse(ask, cx));
                    }),
                )
                .into_any_element(),
        )]
    }

    // The agent ---------------------------------------------------------------

    pub(super) fn agent_rows(&self, cx: &Context<Self>) -> Vec<Row> {
        let on = self.is_on(P::Agents, true) && self.is_on(P::Work, true);
        let name = "Let the agent work";
        let shell = cx.weak_entity();
        vec![
            (
                "let the agent work ai assistant turn off".into(),
                SettingRow::new("agent", name)
                    .about(
                        "It opens and uses pages to do what you ask for. Turned off, what runs \
                         stops where it is.",
                    )
                    .control(
                        Switch::new("agent-switch", name, on).on_change(move |on, _, cx| {
                            let _ = shell.update(cx, |this, cx| {
                                this.set(P::Agents, V::Switch(on), cx);
                                if on {
                                    this.set(P::Work, V::Switch(true), cx);
                                }
                            });
                        }),
                    )
                    .into_any_element(),
            ),
            (
                "what zephium knows memory facts other agents access".into(),
                SettingRow::new("knows", "What Zephium knows")
                    .about("The facts it works with, and the other agents that may work here.")
                    .control(
                        Button::new("see-known", "Look through")
                            .on_press(act(cx, |this, _, cx| {
                                this.show_panel(Some(Panel::Knows), cx)
                            })),
                    )
                    .into_any_element(),
            ),
        ]
    }

    // Extensions --------------------------------------------------------------

    pub(in crate::shell) fn extend(&mut self, ask: ExtensionAsk, cx: &mut Context<Self>) {
        self.everyday.settings.owned.busy = true;
        self.browse_then(
            Ask::Extension(ask),
            |this, done, cx| {
                this.everyday.settings.owned.busy = false;
                let view = this.everyday.view.as_ref();
                let refused = view.and_then(|v| v.extensions.value.dispatch_error);
                if let Some(words) = done.err().or(refused) {
                    this.notice(words, cx);
                }
            },
            cx,
        );
        cx.notify();
    }

    fn extension_file(&mut self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Look at it".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(mut paths))) = paths.await else {
                return;
            };
            let Some(path) = paths.pop() else { return };
            let _ = this.update(cx, |this, cx| {
                this.extend(ExtensionAsk::ReviewFile(path), cx)
            });
        })
        .detach();
    }

    /// What it would be able to do, before it is added.
    fn review_row(&self, review: &Review, cx: &Context<Self>) -> Row {
        let look = cx.look();
        let ticket = review.ticket;
        let mut means = Vec::new();
        means.push(match reach(&review.hosts) {
            Some(sites) => format!("It can read and change {sites}."),
            None => "It asks for no sites.".to_owned(),
        });
        if !review.signed {
            means
                .push("Nobody has signed it, so add it only if you trust where it is from.".into());
        }
        means.extend(review.warnings.iter().map(|w| {
            let mut letters = w.chars();
            let first = letters.next().into_iter().flat_map(char::to_lowercase);
            format!("It may {}.", first.chain(letters).collect::<String>())
        }));
        means.extend(review.limitations.iter().cloned());
        let verb = if review.replaces { "Update" } else { "Add" };
        let busy = self.everyday.settings.owned.busy;
        let row = SettingRow::new(
            "review",
            format!("{verb} {} {}?", review.name, review.version),
        )
        .control(
            div()
                .flex()
                .gap(space::s8())
                .child(
                    Button::new("review-no", "Leave it")
                        .kind(ButtonKind::Bare)
                        .on_press(act(cx, move |this, _, cx| {
                            this.extend(ExtensionAsk::Cancel(ticket), cx)
                        })),
                )
                .child(
                    Button::new("review-yes", verb)
                        .kind(ButtonKind::Main)
                        .busy(busy.then_some(zephium_ui::parts::Turning::Going))
                        .on_press(act(cx, move |this, _, cx| {
                            this.extend(ExtensionAsk::Confirm(ticket), cx)
                        })),
                ),
        )
        .under(
            div()
                .flex()
                .flex_col()
                .gap(space::s4())
                .max_w(size::ask())
                .step(text::small())
                .text_color(look.ink.secondary)
                .children(means),
        );
        let card = div()
            .mb(space::s12())
            .pt(space::s4())
            .pb(space::s12())
            .bg(look.tone.raised)
            .lit(radius::card(), look.edge(Relief::Level, Reach::Panel))
            .child(row);
        ("add extension review".into(), card.into_any_element())
    }

    fn extension_row(&self, n: usize, one: &Extension, cx: &Context<Self>) -> Row {
        let id = one.install;
        let sites = match &one.access {
            SiteAccess::All => reach(&one.hosts),
            SiteAccess::Sites { sites } => Some(listed(sites)),
            SiteAccess::Click => None,
        };
        let about = match sites {
            Some(sites) => format!("Version {} · can read and change {sites}", one.version),
            None => format!("Version {}", one.version),
        };
        let shell = cx.weak_entity();
        let pinned = one.pinned;
        let mut control = div().flex().items_center().gap(space::s8());
        if one.enabled {
            control = control
                .child(
                    Button::icon(
                        ("extension-pin", n),
                        Sign::Pin,
                        if pinned {
                            "Unpin from the address"
                        } else {
                            "Pin beside the address"
                        },
                    )
                    .on(pinned)
                    .size(ButtonSize::Small)
                    .on_press(act(cx, move |this, _, cx| {
                        this.extend(ExtensionAsk::Pin(id, !pinned), cx)
                    })),
                )
                .children((one.options.is_some() && one.running).then(|| {
                    Button::new(("extension-options", n), "Options")
                        .size(ButtonSize::Small)
                        .on_press(act(cx, move |this, w, cx| this.open_options(id, w, cx)))
                }));
        }
        if one.enabled && one.failure.is_some() {
            control = control.child(
                Button::new(("extension-retry", n), "Try again")
                    .size(ButtonSize::Small)
                    .on_press(act(cx, move |this, _, cx| {
                        this.extend(ExtensionAsk::Retry(id), cx)
                    })),
            );
        }
        if one.held.is_some() {
            control = control.child(
                Button::new(("extension-update", n), "Update")
                    .size(ButtonSize::Small)
                    .on_press(act(cx, move |this, _, cx| {
                        this.extend(ExtensionAsk::ReviewUpdate(id), cx)
                    })),
            );
        }
        let control = control
            .child(
                Button::icon(
                    ("extension-remove", n),
                    Sign::Delete,
                    format!("Remove {}", one.name),
                )
                .size(ButtonSize::Small)
                .on_press(act(cx, move |this, _, cx| {
                    this.extend(ExtensionAsk::Uninstall(id), cx)
                })),
            )
            .child(
                Switch::new(("extension-on", n), one.name.clone(), one.enabled).on_change(
                    move |on, _, cx| {
                        let _ = shell
                            .update(cx, |this, cx| this.extend(ExtensionAsk::Enable(id, on), cx));
                    },
                ),
            );
        (format!("extension {}", one.name), {
            let mut row = SettingRow::new(("extension", n), one.name.clone())
                .about(about)
                .error(one.failure.clone())
                .control(control);
            if !one.hosts.is_empty() {
                let mut choices = div().flex().flex_wrap().gap(space::s4());
                for (i, (label, value)) in [
                    #[cfg(target_os = "macos")]
                    ("On click", SiteAccess::Click),
                    ("All requested sites", SiteAccess::All),
                ]
                .into_iter()
                .enumerate()
                {
                    choices = choices.child(
                        Button::new(("extension-sites", n * 2 + i), label)
                            .size(ButtonSize::Small)
                            .on(one.access == value)
                            .on_press(act(cx, move |this, _, cx| {
                                this.extend(ExtensionAsk::Access(id, value.clone()), cx)
                            })),
                    );
                }
                if let SiteAccess::Sites { sites } = &one.access {
                    for (i, site) in sites.iter().enumerate() {
                        let mut left = sites.clone();
                        left.remove(i);
                        choices = choices.child(
                            Button::new(
                                ("extension-site-remove", n * 128 + i),
                                format!("Remove {site}"),
                            )
                            .size(ButtonSize::Small)
                            .on_press(act(cx, move |this, _, cx| {
                                this.extend(
                                    ExtensionAsk::Access(
                                        id,
                                        SiteAccess::Sites {
                                            sites: left.clone(),
                                        },
                                    ),
                                    cx,
                                )
                            })),
                        );
                    }
                }
                row = row.under(choices);
            }
            row.into_any_element()
        })
    }

    pub(super) fn extension_rows(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Row> {
        let words = "add an extension plugin addon".to_owned();
        if let Some(why) = self.everyday.settings.owned.unread {
            let row = SettingRow::new("extensions-none", "Extensions").error(Some(why));
            return vec![(words, row.into_any_element())];
        }
        let Some(view) = &self.everyday.view else {
            return Vec::new();
        };
        let state = view.extensions.clone();
        let mut rows = Vec::new();
        if let Some(review) = &state.value.review {
            rows.push(self.review_row(review, cx));
        }
        for (n, one) in state.value.installed.iter().enumerate() {
            rows.push(self.extension_row(n, one, cx));
        }
        let input = self.typed(
            "extension",
            "Address in the store",
            String::new(),
            |this, words, cx| {
                if words.is_empty() {
                    return false;
                }
                this.extend(ExtensionAsk::ReviewListing(words), cx);
                true
            },
            window,
            cx,
        );
        rows.push((
            words,
            SettingRow::new("extension-add", "Add an extension")
                .about(
                    "From the address of its page in the store, or from a file. Those that change \
                     pages work; those that need a button or a window of their own don’t yet.",
                )
                .control(
                    div()
                        .flex()
                        .items_center()
                        .gap(space::s8())
                        .child(TextField::new(
                            &input,
                            "Address in the store",
                            size::kept() * 1.7,
                        ))
                        .child(
                            Button::icon("extension-file", Sign::File, "Choose a file")
                                .on_press(act(cx, |this, _, cx| this.extension_file(cx))),
                        ),
                )
                .into_any_element(),
        ));
        rows
    }
}

/// What the owners said last, and what is being asked of them.
#[derive(Default)]
pub(super) struct Owned {
    /// Why the extensions could not be read.
    unread: Option<&'static str>,
    busy: bool,
}

#[cfg(debug_assertions)]
impl Shell {
    /// For pictures of what only a running page host could have said.
    pub fn pretend(
        &mut self,
        change: impl FnOnce(&mut zephium_host::contract::Frame),
        cx: &mut Context<Self>,
    ) {
        if let Some(view) = &mut self.everyday.view {
            change(std::sync::Arc::make_mut(view));
            cx.notify();
        }
    }
}
