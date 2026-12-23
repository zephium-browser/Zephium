//! The independent list of controls and hitboxes to probe in a rendered shell.
use gpui::{px, Pixels, Point, Role, Window};
use zephium_ui::tokens::size;

pub(in crate::shell) struct Band {
    controls: Vec<(Point<Pixels>, isize)>,
    targets: Vec<Point<Pixels>>,
}

impl Band {
    pub(in crate::shell) fn read(w: &Window) -> Self {
        let width = w.viewport_size().width;
        let bottom = size::rim() + size::field_bar();
        let in_band = |b: gpui::Bounds<gpui::Pixels>| {
            let p = b.center();
            !b.is_empty() && p.x >= px(0.) && p.x < width && p.y >= px(0.) && p.y < bottom
        };
        // Walk the accessibility tree separately so even a missing
        // hitbox (for example a disabled navigation button) is tested.
        let controls = w
            .debug_accessible_elements()
            .filter_map(|(role, name, b)| {
                if !in_band(b) {
                    return None;
                }
                let expected = match (role, name) {
                    (Role::Button, Some("Minimize")) => 8,
                    (Role::Button, Some("Maximize" | "Restore")) => 9,
                    (Role::Button, Some("Close")) => 20,
                    (
                        Role::Button
                        | Role::Tab
                        | Role::Link
                        | Role::MenuItem
                        | Role::TextInput
                        | Role::SearchInput
                        | Role::MultilineTextInput
                        | Role::ComboBox
                        | Role::EditableComboBox
                        | Role::CheckBox
                        | Role::Switch
                        | Role::Splitter
                        | Role::Slider
                        | Role::RadioButton
                        | Role::MenuItemCheckBox
                        | Role::MenuItemRadio,
                        _,
                    ) => 1,
                    _ => return None,
                };
                Some((b.center(), expected))
            })
            .collect::<Vec<_>>();
        let targets = w
            .debug_pointer_targets()
            .filter(|b| in_band(*b))
            .map(|b| b.center())
            .collect::<Vec<_>>();
        Self { controls, targets }
    }

    pub(in crate::shell) fn check(
        self,
        mut query: impl FnMut(Point<Pixels>) -> anyhow::Result<isize>,
    ) -> anyhow::Result<()> {
        let Self { controls, targets } = self;
        let mut failures = Vec::new();
        for &(at, expected) in &controls {
            let hit = query(at)?;
            if hit != expected {
                failures.push((at, expected, hit));
            }
        }
        // A container's centre can coincide with a native button it holds.
        for at in targets {
            let hit = query(at)?;
            if !matches!(hit, 1 | 8 | 9 | 20) {
                failures.push((at, 1, hit));
            }
        }
        anyhow::ensure!(
            failures.is_empty(),
            "centre, expected and actual hit {failures:?}"
        );
        for expected in [1, 8, 9, 20] {
            anyhow::ensure!(
                controls.iter().any(|(_, hit)| *hit == expected),
                "missing band controls for hit {expected}"
            );
        }
        Ok(())
    }
}
