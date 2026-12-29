//! What the launcher shows of this computer.

use zephium_host::folders::Folder;
use zephium_system::Allows;

use super::*;
use crate::launcher::{folders, Stand};

impl Shell {
    pub(super) fn launcher_rows(&mut self, cx: &mut Context<Self>) -> Vec<Row> {
        let stand = folders::stand(cx).filter(|_| !self.store.link.private);
        let Some(stand) = stand else {
            return Vec::new();
        };
        let about: SharedString = match &stand {
            Stand::Off | Stand::Asks => {
                "macOS will ask once for Desktop, Documents and Downloads.".into()
            }
            Stand::On(no) if no.is_empty() => {
                "In the launcher, also from Desktop, Documents and Downloads.".into()
            }
            Stand::On(no) => {
                let no: Vec<_> = no.iter().copied().map(Folder::name).collect();
                format!(
                    "Not from {}. {THERE}, then turn this off and on.",
                    no.join(" and ")
                )
                .into()
            }
            Stand::Refused => format!("macOS doesn’t allow it. {THERE}, then turn this on.").into(),
        };
        let refused = match &stand {
            Stand::On(no) => !no.is_empty(),
            stand => *stand == Stand::Refused,
        };
        let on = matches!(stand, Stand::On(_) | Stand::Asks);
        let control = div()
            .flex()
            .items_center()
            .gap(space::s8())
            .when(refused, |el| {
                el.child(
                    Button::new("documents-allow", "Allow it there")
                        .on_press(|_, _| crate::outside::open_allows(Allows::Folders)),
                )
            })
            .child(
                Switch::new("documents-switch", NAME, on)
                    .disabled(stand == Stand::Asks)
                    .on_change(|on, _, cx| {
                        if on {
                            folders::turn_on(cx);
                        } else {
                            folders::turn_off(cx);
                        }
                    }),
            );
        let unsaved = "This couldn’t be saved. It lasts until Zephium quits.";
        vec![(
            WORDS.into(),
            SettingRow::new("documents-pictures", NAME)
                .about(about)
                .error(folders::unsaved(cx).then_some(unsaved))
                .control(control)
                .into_any_element(),
        )]
    }
}

const NAME: &str = "Show pictures of documents";
/// What it is found by.
const WORDS: &str =
    "launcher show pictures of documents preview thumbnail files pdf desktop downloads folders";
const THERE: &str = "Change that in System Settings under Privacy & Security, Files & Folders";

/// Goes to the switch with the keys and presses it, as somebody without a
/// pointer does.
#[cfg(all(test, target_os = "macos"))]
fn press(b: &mut crate::shell::bench::Bench) -> anyhow::Result<()> {
    for _ in 0..40 {
        b.cx.update_window(b.window, |_, w, cx| w.focus_next(cx))?;
        b.cx.run_until_parked();
        let tree = b.cx.update_window(b.window, |_, w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
            w.debug_a11y_tree_json().unwrap_or_default()
        })?;
        let tree: serde_json::Value = serde_json::from_str(&tree)?;
        let at = tree["gpui_focus"].as_str().unwrap_or_default();
        if tree["nodes"][at]["aria"]["label"] == NAME {
            let keystroke = gpui::Keystroke::parse("space")?;
            let up = gpui::KeyUpEvent {
                keystroke: keystroke.clone(),
            };
            b.cx.update_window(b.window, |_, w, cx| {
                w.dispatch_keystroke(keystroke, cx);
                w.dispatch_event(gpui::PlatformInput::KeyUp(up), cx);
            })?;
            b.cx.run_until_parked();
            return Ok(());
        }
    }
    anyhow::bail!("the keys don’t come to the switch")
}

#[cfg(target_os = "macos")]
#[test]
fn only_a_press_looks_into_the_folders() -> anyhow::Result<()> {
    use std::os::unix::fs::PermissionsExt as _;
    use std::sync::{Arc, Mutex};

    use crate::launcher::remember;
    use crate::outside::done;
    use zephium_host::folders::Answers;

    const ALL: [&str; 3] = [
        "look into Desktop",
        "look into Documents",
        "look into Downloads",
    ];
    crate::shell::bench::run(|b| {
        let home = tempfile::tempdir()?;
        for folder in Folder::ALL {
            std::fs::create_dir(home.path().join(folder.name()))?;
        }
        let allow = |folder: Folder, yes: bool| {
            let mode = std::fs::Permissions::from_mode(if yes { 0o700 } else { 0o000 });
            std::fs::set_permissions(home.path().join(folder.name()), mode)
        };
        let kept = Arc::new(Mutex::new(Vec::new()));
        let (keeps, at) = (kept.clone(), home.path().to_owned());
        done();
        b.cx.simulate_accessibility_activation(b.window);
        b.cx.update(|cx| {
            remember(cx, Some(at), Answers::default(), move |answers| {
                keeps.lock().unwrap().push(answers.clone());
                true
            })
        });
        let stand = |b: &mut crate::shell::bench::Bench| b.cx.update(|cx| folders::stand(cx));
        b.update(|s, _, cx| s.show_settings(Group::General, cx))?;
        b.settle(|_| true, |s| s.everyday.view.is_some())?;
        b.update(|s, w, cx| s.find_setting("pictures of documents", w, cx))?;
        b.cx.run_until_parked();
        assert_eq!(stand(b), Some(Stand::Off));
        assert!(done().is_empty());

        press(b)?;
        assert_eq!(done(), ALL);
        assert_eq!(stand(b), Some(Stand::On(Vec::new())));
        press(b)?;
        assert!(done().is_empty());
        assert_eq!(stand(b), Some(Stand::Off));

        for folder in Folder::ALL {
            allow(folder, false)?;
        }
        press(b)?;
        assert_eq!(done(), ALL);
        assert_eq!(stand(b), Some(Stand::Refused));
        b.update(|s, _, cx| s.show_settings(Group::Keys, cx))?;
        b.update(|s, _, cx| s.show_settings(Group::General, cx))?;
        b.cx.advance_clock(std::time::Duration::from_secs(60));
        b.cx.run_until_parked();
        assert!(done().is_empty(), "it asks again by itself");
        assert_eq!(stand(b), Some(Stand::Refused));

        allow(Folder::Documents, true)?;
        std::fs::remove_dir(home.path().join("Downloads"))?;
        b.update(|s, w, cx| s.find_setting("pictures of documents", w, cx))?;
        press(b)?;
        assert_eq!(done(), ALL);
        assert_eq!(stand(b), Some(Stand::On(vec![Folder::Desktop])));
        let kept = kept.lock().unwrap();
        assert_eq!(kept.len(), 4);
        assert_eq!(kept[3].yes, [Folder::Documents]);
        assert_eq!(kept[3].no, [Folder::Desktop]);
        allow(Folder::Desktop, true)?;
        Ok(())
    })
}
