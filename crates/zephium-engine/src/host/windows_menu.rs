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

#[cfg(test)]
mod tests {
    use super::*;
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
}
