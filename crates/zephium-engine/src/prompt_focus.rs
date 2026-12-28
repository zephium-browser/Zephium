//! Native focus checks for prompts that can outlive their page or window.

pub(crate) struct SignIn {
    pub(crate) foreground: bool,
    pub(crate) active: bool,
    pub(crate) can_answer: bool,
}

pub(crate) fn can_answer_http_auth(submission: Option<SignIn>) -> bool {
    // Cancellation must still reach a background or detached challenge.
    submission.is_none_or(|s| s.foreground && s.active && s.can_answer)
}

#[cfg(any(target_os = "macos", test))]
pub(crate) struct PromptWindow {
    pub(crate) active: bool,
    pub(crate) visible: bool,
    pub(crate) miniaturized: bool,
}

#[cfg(any(target_os = "macos", test))]
impl PromptWindow {
    fn owns_view<T>(&self, owner: &T, view_window: Option<&T>) -> bool {
        self.active
            && self.visible
            && !self.miniaturized
            && view_window.is_some_and(|window| std::ptr::eq(window, owner))
    }

    pub(crate) fn can_prompt<T>(&self, key: bool, owner: &T, view_window: Option<&T>) -> bool {
        key && self.owns_view(owner, view_window)
    }

    pub(crate) fn can_pick_files<T>(
        &self,
        hidden: bool,
        owner: &T,
        view_window: Option<&T>,
    ) -> bool {
        // The sheet can be key in place of its owner.
        !hidden && self.owns_view(owner, view_window)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_live_foreground_document_can_submit_credentials() {
        let submit = |foreground, active, can_answer| {
            can_answer_http_auth(Some(SignIn {
                foreground,
                active,
                can_answer,
            }))
        };
        assert!(submit(true, true, true));
        assert!(!submit(false, true, true));
        assert!(!submit(true, false, true));
        assert!(!submit(true, true, false));
        assert!(can_answer_http_auth(None));
    }

    #[test]
    fn prompts_and_pickers_require_a_visible_owner_for_the_same_view() {
        let [owner, other] = &[0, 0];
        let window = PromptWindow {
            active: true,
            visible: true,
            miniaturized: false,
        };
        let attached = Some(owner);
        assert!(window.can_prompt(true, owner, attached));
        assert!(window.can_pick_files(false, owner, attached));
        assert!(!window.can_prompt(false, owner, attached));
        assert!(!window.can_pick_files(true, owner, attached));
        for view in [None, Some(other)] {
            assert!(!window.can_prompt(true, owner, view));
            assert!(!window.can_pick_files(false, owner, view));
        }
        for unavailable in [
            PromptWindow {
                active: false,
                ..window
            },
            PromptWindow {
                visible: false,
                ..window
            },
            PromptWindow {
                miniaturized: true,
                ..window
            },
        ] {
            assert!(!unavailable.can_prompt(true, owner, attached));
            assert!(!unavailable.can_pick_files(false, owner, attached));
        }
    }
}
