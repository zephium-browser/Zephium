//! Visibility at the point where a link would leave the browser.
#[derive(Clone, Copy)]
pub(crate) struct AppLinkWindow {
    pub(crate) view_visible: bool,
    pub(crate) window_visible: bool,
    pub(crate) foreground: bool,
}

impl AppLinkWindow {
    pub(crate) fn open(self, launch: impl FnOnce() -> bool) -> bool {
        self.view_visible && self.window_visible && self.foreground && launch()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_app_link_requires_a_visible_view_in_the_foreground_window() {
        let active = AppLinkWindow {
            view_visible: true,
            window_visible: true,
            foreground: true,
        };
        assert!(active.open(|| true));
        assert!(!active.open(|| false));
        for blocked in [
            AppLinkWindow {
                view_visible: false,
                ..active
            },
            AppLinkWindow {
                window_visible: false,
                ..active
            },
            AppLinkWindow {
                foreground: false,
                ..active
            },
        ] {
            assert!(!blocked.open(|| panic!("must not launch an application")));
        }
    }
}
