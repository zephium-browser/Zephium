//! A system whose known holes are still open: once in the bell for each
//! version that closes them, and in Settings for as long as it is so.

use gpui::{App, Context, IntoElement, SharedString, Window};
use zephium_core::behind::{Behind, Part};
use zephium_core::preferences::{Preference as P, PreferenceValue as V};
use zephium_host::contract::{Ask, SettingChange};
use zephium_ui::parts::{Button, ButtonKind, SettingRow};
use zephium_ui::sign::Sign;

use super::{act, Act, Need};
use crate::shell::Shell;

const SOFTWARE_UPDATE: &str =
    "x-apple.systempreferences:com.apple.Software-Update-Settings.extension";
/// Where its maker sends a person whose own copy didn't update itself.
const WEBVIEW2: &str = "https://developer.microsoft.com/microsoft-edge/webview2/consumer/";

/// What was found as the app started, for every window.
struct Found {
    what: Behind,
    at: i64,
    /// They saw it since. It stays until they put it away.
    seen: bool,
    away: bool,
}

impl gpui::Global for Found {}

/// Takes note of what the system lacks.
pub fn system_is(behind: Option<Behind>, cx: &mut App) {
    if let Some(what) = behind {
        let (at, seen, away) = (super::bell::now_ms(), false, false);
        cx.set_global(Found {
            what,
            at,
            seen,
            away,
        });
    }
}

pub fn open_software_update() {
    crate::outside::open_pane(SOFTWARE_UPDATE);
}

/// What is wrong, why it matters, what they have, and the button.
struct Words {
    name: SharedString,
    means: &'static str,
    has: Option<SharedString>,
    answer: Option<&'static str>,
}

fn words(what: &Behind) -> Words {
    match what {
        Behind::Update { part, has, needs } => match part {
            Part::MacOs => Words {
                name: format!("macOS {needs} closes security holes").into(),
                means: "Zephium shows pages with a part of macOS, and your version has known holes.",
                has: Some(format!("This Mac has macOS {has}").into()),
                answer: Some("Open Software Update"),
            },
            Part::Safari => Words {
                name: format!("Safari {needs} closes security holes").into(),
                means: "Zephium shows pages with the engine of Safari, and your version has known holes.",
                has: Some(format!("This Mac has Safari {has}").into()),
                answer: Some("Open Software Update"),
            },
            Part::WebView2 => Words {
                name: "WebView2 needs an update".into(),
                means: "Zephium shows pages with it, and your version has known holes. It usually updates by itself. If not, install it again and restart Zephium.",
                has: Some(format!("This PC has WebView2 {has}").into()),
                answer: Some("Open the download page"),
            },
        },
        Behind::Restart { .. } => Words {
            name: "Restart your Mac to finish an update".into(),
            means: "Safari is newer, but pages still use the version from before.",
            has: None,
            answer: None,
        },
        Behind::Last { .. } => Words {
            name: "This macOS no longer gets the newest Safari".into(),
            means: "Some known holes in how pages are shown stay open. Only a newer macOS closes them.",
            has: None,
            answer: None,
        },
    }
}

impl Shell {
    pub(super) fn system_need(&self, cx: &App) -> Option<(i64, Need)> {
        let found = cx.try_global::<Found>()?;
        // Until the settings are here nobody knows what was said before.
        self.everyday.view.as_ref()?;
        let mark = found.what.mark();
        if found.away || (!found.seen && self.word(P::SystemTold, "") == mark) {
            return None;
        }
        let words = words(&found.what);
        let answer = words
            .answer
            .map(|a| (a.into(), ButtonKind::Usual, Act::Mend));
        let need = Need {
            means: words.means.into(),
            about: words.has.unwrap_or_default(),
            answers: answer.into_iter().collect(),
            leaves: Some(Act::Told),
            ..Need::new("system-behind", Sign::Shield, words.name)
        };
        Some((found.at, need))
    }

    /// The person looked at the bell, and maybe put it away.
    pub(super) fn system_told(&mut self, away: bool, cx: &mut Context<Self>) {
        if self.system_need(cx).is_none() {
            return;
        }
        let found = cx.global_mut::<Found>();
        found.away |= away;
        if !std::mem::replace(&mut found.seen, true) {
            let mark = V::Text(found.what.mark());
            self.enqueue(Ask::Set(SettingChange::Set(P::SystemTold, mark)));
        }
        cx.refresh_windows();
    }

    pub(super) fn mend_system(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let found = cx.try_global::<Found>();
        match found.map(|found| &found.what) {
            Some(Behind::Update {
                part: Part::WebView2,
                ..
            }) => self.open_from_place(WEBVIEW2.into(), "WebView2".into(), window, cx),
            Some(_) => open_software_update(),
            None => {}
        }
    }

    pub(super) fn system_row(&self, cx: &Context<Self>) -> Option<super::settings_owned::Row> {
        let words = words(&cx.try_global::<Found>()?.what);
        let has = words.has.map(|has| format!(" {has}."));
        let mut row = SettingRow::new("system-behind", words.name).about(format!(
            "{}{}",
            words.means,
            has.unwrap_or_default()
        ));
        if let Some(answer) = words.answer {
            row = row.control(
                Button::new("mend-system", answer)
                    .on_press(act(cx, |this, window, cx| this.mend_system(window, cx))),
            );
        }
        Some((
            "security system update macos safari webview2 windows".into(),
            row.into_any_element(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::bench;

    fn mac() -> Behind {
        Behind::Update {
            part: Part::MacOs,
            has: "27.2.1".into(),
            needs: "27.3.1",
        }
    }

    #[test]
    fn it_is_said_once_for_each_version_and_opens_the_update() -> anyhow::Result<()> {
        bench::run(|b| {
            b.settle(|_| true, |s| s.everyday.view.is_some())?;
            let said = |b: &mut bench::Bench| b.update(|s, _, cx| s.system_need(cx).is_some());
            assert!(!said(b)?, "a current system says nothing");
            b.update(|_, _, cx| system_is(Some(mac()), cx))?;
            assert!(said(b)?);
            crate::outside::done();
            b.update(|s, w, cx| s.need_act(&Act::Mend, w, cx))?;
            assert_eq!(crate::outside::done(), [format!("pane {SOFTWARE_UPDATE}")]);
            b.update(|s, _, cx| s.show_bell(cx))?;
            b.settle(|_| true, |s| s.word(P::SystemTold, "") == "MacOs 27.3.1")?;
            assert!(said(b)?, "it stays while it is looked at");
            b.update(|s, w, cx| s.need_act(&Act::Told, w, cx))?;
            assert!(!said(b)?);
            // The next start, and the one after a newer version came.
            b.update(|_, _, cx| system_is(Some(mac()), cx))?;
            assert!(!said(b)?);
            assert!(
                b.update(|s, _, cx| s.system_row(cx).is_some())?,
                "Settings say it for as long as it is so"
            );
            let newer = Behind::Update {
                part: Part::MacOs,
                has: "27.2.1".into(),
                needs: "27.4",
            };
            b.update(|_, _, cx| system_is(Some(newer), cx))?;
            assert!(said(b)?);
            Ok(())
        })
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn the_update_page_is_one_the_system_has() {
        assert!(zephium_system::panes()
            .iter()
            .any(|pane| pane.id == SOFTWARE_UPDATE));
    }
}
