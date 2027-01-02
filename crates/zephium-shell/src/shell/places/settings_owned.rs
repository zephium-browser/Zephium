//! The settings other owners answer for: downloads, what sites may do, the
//! agent and extensions. Each shows what its owner says, never a guess.

use gpui::{AnyElement, Context, IntoElement, SharedString};
use zephium_core::downloads::DownloadCall;
use zephium_core::permissions::{RememberedPagePermission, SitePermission, SitePermissionKind};
use zephium_core::preferences::{Preference as P, PreferenceValue as V};
use zephium_host::contract::Ask;
use zephium_host::extensions::ExtensionAsk;
use zephium_host::sites::SiteAsk;
use zephium_ui::parts::{Button, SettingRow, Switch};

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
        K::Midi => "MIDI devices",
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
pub(super) fn listed(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [first @ .., last] if first.len() < 4 => format!("{} and {last}", first.join(", ")),
        [a, b, c, rest @ ..] => format!("{a}, {b}, {c} and {} more", rest.len()),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    }
}

/// The sites an extension asks for, in words.
pub(super) fn reach(hosts: &[String]) -> Option<String> {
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
        self.find_coders(cx);
        self.locate_notices(cx);
        // The preferences arrive through the window's normal downloads projection.
        self.store
            .link
            .ask(Ask::Download(DownloadCall::Preferences));
        self.browse(Ask::Site(SiteAsk::List), cx);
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
            #[cfg(windows)]
            Some(path) => crate::shell::display_path(path).into_owned().into(),
            #[cfg(not(windows))]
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
        let place = SettingRow::new("download-folder", "Save downloads to")
            .about(folder)
            .control(
                Button::new("download-choose", "Choose folder…")
                    .on_press(act(cx, |this, _, cx| {
                        this.download_setting(DownloadCall::ChooseDirectory, cx)
                    })),
            );
        let name = "Ask where to save each file";
        let asks = SettingRow::new("download-ask", name).control(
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
        let refuses = !site.cookies_ask;
        let refuse = "Say no to cookie banners";
        let asks = cx.weak_entity();
        vec![
            (
                "ads trackers block blocking tracking protection".to_owned(),
                SettingRow::new("blocking", name)
                    .control(Switch::new("blocking-switch", name, on).on_change(
                        move |on, _, cx| {
                            let ask = Ask::Site(SiteAsk::Blocking(on));
                            let _ = shell.update(cx, |this, cx| this.browse(ask, cx));
                        },
                    ))
                    .into_any_element(),
            ),
            (
                "cookie cookies banner banners consent reject refuse questions".to_owned(),
                SettingRow::new("cookie-banners", refuse)
                    .about("Hides them or chooses “Reject all” for you. Never accepts.")
                    .control(
                        Switch::new("cookie-banners-switch", refuse, refuses).on_change(
                            move |on, _, cx| {
                                let ask = Ask::Site(SiteAsk::Cookies(on));
                                let _ = asks.update(cx, |this, cx| this.browse(ask, cx));
                            },
                        ),
                    )
                    .into_any_element(),
            ),
        ]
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
                    .about("Opens and uses pages for you. Turning it off stops running tasks.")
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
                    .about("Facts and connected agents.")
                    .control(
                        Button::new("see-known", "View").on_press(act(cx, |this, _, cx| {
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

    pub(super) fn extension_file(&mut self, cx: &mut Context<Self>) {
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
                this.review_extension(String::new(), ExtensionAsk::ReviewFile(path), cx)
            });
        })
        .detach();
    }

    pub(super) fn extension_rows(&self, cx: &Context<Self>) -> Vec<Row> {
        let words = "add an extension plugin addon".to_owned();
        let about = match self.added().installed.len() {
            0 => "None added yet.".to_owned(),
            1 => "1 added.".to_owned(),
            n => format!("{n} added."),
        };
        let row = SettingRow::new("extensions", "Extensions")
            .about(about)
            .control(
                Button::new("see-extensions", "Open")
                    .on_press(act(cx, |this, _, cx| this.show_extension(None, cx))),
            );
        vec![(words, row.into_any_element())]
    }
}

/// What the owners said last, and what is being asked of them.
#[derive(Default)]
pub(super) struct Owned {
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
