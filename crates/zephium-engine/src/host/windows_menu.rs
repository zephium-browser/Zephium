//! WebView2 context-menu command admission and display labels.

pub(super) fn windows_menu_item_allowed(name: &str) -> bool {
    matches!(
        name,
        "back"
            | "forward"
            | "reload"
            | "undo"
            | "redo"
            | "cut"
            | "copy"
            | "paste"
            | "pasteAndMatchStyle"
            | "selectAll"
            | "copyLinkLocation"
            | "copyImage"
            | "copyImageLocation"
            | "saveImageAs"
            | "saveLinkAs"
            | "saveVideoAs"
            | "saveAudioAs"
            | "saveMediaAs"
            | "copyLink"
            | "loop"
            | "showAllControls"
            // This is the runtime's unlocalized command name, including its typo.
            | "pictureInPciture"
            | "pictureInPicture"
            | "openLinkInNewWindow"
            | "openLinkInNewTab"
            | "openImageInNewWindow"
            | "openImageInNewTab"
            | "inspectElement"
            // WebView2 owns the installed extension's submenu and dispatch.
            // Keep it intact after the caller's foreground/document checks.
            | "extension"
    )
}

pub(super) fn windows_menu_item_replacement_label(
    name: &str,
    displayed: &str,
) -> Option<&'static str> {
    // Do not replace a localized WebView2 label with English. Accelerator
    // markers do not change which built-in command this is.
    (name == "openLinkInNewWindow" && displayed.replace('&', "") == "Open link in new window")
        .then_some("Open link in new tab")
}

/// Returns whether the menu can still be shown after attempting the replacement.
pub(super) fn replace_windows_menu_item(
    index: u32,
    insert: impl FnOnce(u32) -> bool,
    remove: impl Fn(u32) -> bool,
) -> bool {
    if !insert(index) {
        return true;
    }
    // The original shifts by one. If removal fails, undo the insertion.
    remove(index + 1) || remove(index)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[test]
    fn native_windows_context_menu_keeps_file_actions_but_denies_unbrokered_surfaces() {
        assert!(windows_menu_item_allowed("saveImageAs"));
        assert!(windows_menu_item_allowed("copyLinkLocation"));
        assert!(windows_menu_item_allowed("extension"));
        assert!(windows_menu_item_allowed("inspectElement"));
        assert!(windows_menu_item_allowed("pictureInPciture"));
        assert!(windows_menu_item_allowed("saveMediaAs"));
        for name in [
            "print",
            "savePageAs",
            "share",
            "unknownFutureCommand",
            "custom",
        ] {
            assert!(!windows_menu_item_allowed(name));
        }
    }

    #[test]
    fn windows_new_window_label_matches_tab_adoption_without_rewriting_other_commands() {
        for displayed in ["Open link in new window", "Open link in new &window"] {
            assert_eq!(
                windows_menu_item_replacement_label("openLinkInNewWindow", displayed),
                Some("Open link in new tab")
            );
        }
        assert_eq!(
            windows_menu_item_replacement_label("openLinkInNewWindow", "Ouvrir dans une fenêtre"),
            None
        );
        for name in ["openLinkInNewTab", "openImageInNewWindow", "back"] {
            assert_eq!(
                windows_menu_item_replacement_label(name, "Open link in new window"),
                None
            );
        }
    }

    const ORIGINAL_LABEL: &str = "Open link in new window";

    fn relabel_link_menu(
        insert_succeeds: bool,
        remove_original_succeeds: bool,
    ) -> Vec<&'static str> {
        let name = "openLinkInNewWindow";
        assert!(windows_menu_item_allowed(name));
        let label = windows_menu_item_replacement_label(name, ORIGINAL_LABEL).unwrap();
        let rows = RefCell::new(vec!["Back", ORIGINAL_LABEL, "Copy"]);
        assert!(replace_windows_menu_item(
            1,
            |index| {
                if insert_succeeds {
                    rows.borrow_mut().insert(index as usize, label);
                }
                insert_succeeds
            },
            |index| {
                if index == 2 && !remove_original_succeeds {
                    return false;
                }
                rows.borrow_mut().remove(index as usize);
                true
            },
        ));
        rows.into_inner()
    }

    #[test]
    fn relabels_the_allowed_link_command_in_place() {
        assert_eq!(
            relabel_link_menu(true, true),
            ["Back", "Open link in new tab", "Copy"]
        );
    }

    #[test]
    fn failed_relabel_keeps_the_original_link_command_in_place() {
        let original = ["Back", ORIGINAL_LABEL, "Copy"];
        assert_eq!(relabel_link_menu(false, true), original);
        assert_eq!(relabel_link_menu(true, false), original);
    }
}
