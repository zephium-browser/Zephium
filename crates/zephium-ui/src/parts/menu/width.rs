//! The width belongs to the whole row. The longest name and the widest
//! shortcut need not be on the same line.

use std::hash::{DefaultHasher, Hash as _, Hasher as _};

use gpui::{px, ElementId, Pixels, SharedString, TextRun, Window};

use super::{KeyHint, Menu, MenuItem, Sign};
use crate::tokens::{size, space, text, Step};

/// `fixed` includes the insets, gaps and controls. The sign, words and
/// key caps are measured only when the menu changes.
#[derive(Clone, Copy)]
pub(crate) struct Row<'a> {
    pub name: &'a SharedString,
    pub step: Step,
    pub fixed: Pixels,
    pub end: Option<(&'a SharedString, Step)>,
    pub keys: Option<&'a SharedString>,
    sign: Option<Sign>,
}

impl<'a> Row<'a> {
    pub fn new(name: &'a SharedString, step: Step, fixed: Pixels) -> Self {
        Self {
            name,
            step,
            fixed,
            end: None,
            keys: None,
            sign: None,
        }
    }

    fn width(self, window: &Window) -> Pixels {
        let scale = window.scale_factor();
        let words = |name: &SharedString, step: Step| {
            let run = TextRun {
                len: name.len(),
                font: step.font(),
                ..Default::default()
            };
            // Text rounds up to logical pixels, then layout rounds each
            // measured child up to device pixels. Names may contain newlines.
            window
                .text_system()
                .shape_text(name.clone(), step.size, &[run], None, None)
                .into_iter()
                .flatten()
                .map(|line| (line.width().ceil() * scale).ceil() / scale)
                .max()
                .unwrap_or_default()
        };
        let mut width = self.fixed + words(self.name, self.step);
        if let Some(sign) = self.sign {
            width += sign.layout_width(size::icon_m(), window);
        }
        if let Some((end, step)) = self.end {
            width += words(end, step);
        }
        if let Some(keys) = self.keys {
            for (i, cap) in KeyHint(keys.clone()).caps().into_iter().enumerate() {
                if i > 0 {
                    width += window.pixel_snap(space::s2());
                }
                let inside = match Sign::of_key(&cap) {
                    Some(sign) => sign.layout_width(size::key_sign(), window),
                    None => words(&cap.into(), text::caption()),
                };
                width += window
                    .pixel_snap(size::key())
                    .max(inside + window.pixel_snap(space::s4()) * 2.);
            }
        }
        width
    }
}

struct Measured {
    key: u64,
    width: Pixels,
}

/// Keep just one measurement for the lifetime of the visible menu.
/// A resize only changes the available room.
pub(crate) fn fit<'a>(
    id: &ElementId,
    least: Pixels,
    rows: impl Iterator<Item = Row<'a>> + Clone,
    window: &mut Window,
) -> Pixels {
    let mut key = DefaultHasher::new();
    let font = |step: Step| (step.size, step.weight.to_bits());
    (
        text::family(),
        font(text::caption()),
        size::key(),
        size::key_sign(),
        space::s2(),
        space::s4(),
        size::icon_m(),
        window.scale_factor().to_bits(),
    )
        .hash(&mut key);
    for row in rows.clone() {
        (
            row.fixed,
            row.name,
            font(row.step),
            row.end.map(|(end, step)| (end, font(step))),
            row.keys,
            row.sign.map(|sign| sign as usize),
        )
            .hash(&mut key);
    }
    let key = key.finish();
    let width = window.with_global_id(id.clone(), |id, window| {
        window.with_element_state(id, |last: Option<Measured>, window| {
            let measured = last.filter(|m| m.key == key).unwrap_or_else(|| Measured {
                key,
                width: rows.map(|row| row.width(window)).max().unwrap_or_default(),
            });
            (measured.width, measured)
        })
    });
    let scale = window.scale_factor();
    let room = (window.viewport_size().width - space::s8() * 2.).max(px(0.));
    let limit = room.min(size::menu_max().max(least));
    window
        .pixel_snap(width.max(least))
        .min((limit * scale).floor() / scale)
}

// Each length snaps separately, including each side of the panel.
struct Spacing {
    padding: Pixels,
    gap: Pixels,
    spacer: Pixels,
    icon: Pixels,
    arrow: Pixels,
    button: Pixels,
}

impl MenuItem {
    fn row_width(&self, spacing: &Spacing) -> Row<'_> {
        let gap = spacing.gap;
        // The name is always followed by a flexible spacer with a minimum.
        let mut fixed = spacing.padding + gap + spacing.spacer;
        if self.sign.is_some() {
            fixed += gap;
        }
        for present in [
            self.avatar.is_some(),
            self.picture.is_some(),
            self.lead.is_some(),
            self.ticked,
        ] {
            if present {
                fixed += gap + spacing.icon;
            }
        }
        if self.submenu {
            fixed += gap + spacing.arrow;
        }
        if self.also.is_some() {
            fixed += gap + spacing.button;
        }
        if self.end.is_some() {
            fixed += gap;
        }
        if self.keys.is_some() {
            fixed += gap;
        }
        Row {
            name: &self.name,
            step: text::body(),
            fixed,
            end: self.end.as_ref().map(|end| (end, text::small())),
            keys: self.keys.as_ref(),
            sign: self.sign,
        }
    }
}

impl Menu {
    /// Inner width for a menu of names with optional small icons at the caret.
    pub fn choice_width<'a>(
        id: impl Into<ElementId>,
        choices: impl Iterator<Item = (&'a SharedString, bool)> + Clone,
        window: &mut Window,
    ) -> Pixels {
        let outside = window.pixel_snap(size::menu_pad()) * 2.;
        let gap = window.pixel_snap(space::s8());
        let mark = window.pixel_snap(size::icon_s()) + gap;
        let rows = choices.map(|(name, icon)| {
            let mut fixed = outside + gap * 2.;
            if icon {
                fixed += mark;
            }
            Row::new(name, text::body(), fixed)
        });
        let wide = fit(&id.into(), size::menu_wide() + outside, rows, window);
        (wide - outside).max(px(0.))
    }

    pub(super) fn fitted_width(&mut self, window: &mut Window) -> Pixels {
        // A pointer menu asks before rendering to choose its anchor.
        if let Some(width) = self.measured {
            return width;
        }
        let gap = window.pixel_snap(space::s8());
        let padding = (window.pixel_snap(size::menu_pad()) + gap) * 2.;
        let spacing = Spacing {
            padding,
            gap,
            spacer: window.pixel_snap(space::s16()),
            icon: window.pixel_snap(size::icon_m()),
            arrow: window.pixel_snap(size::icon_s()),
            button: window.pixel_snap(size::control_s()) - window.pixel_snap(space::s4()),
        };
        let head_fixed = padding
            + window.pixel_snap(size::control_m())
            + window.pixel_snap(space::s8() + space::s2());
        let head = self.head.iter().flat_map(|head| {
            [
                Row::new(&head.1, text::label(), head_fixed),
                Row::new(&head.2, text::caption(), head_fixed),
            ]
        });
        let groups = self.groups.iter().flat_map(|(title, items)| {
            let title = title.iter().map(|title| {
                let mut fixed = padding;
                if title.lead.is_some() {
                    fixed += spacing.icon + gap;
                }
                if title.end.is_some() {
                    fixed += gap * 2.;
                }
                let mut row = Row::new(&title.words, text::caption(), fixed);
                row.end = title.end.as_ref().map(|end| (end, text::caption()));
                row
            });
            let lines = items.iter().flat_map(|item| {
                let line = item.row_width(&spacing);
                // What is said about it stands under its name.
                let about = item.about.as_ref().map(|about| Row {
                    name: about,
                    step: text::small(),
                    ..line
                });
                std::iter::once(line).chain(about)
            });
            title.chain(lines)
        });
        let width = fit(&self.id, self.width, head.chain(groups), window);
        self.measured = Some(width);
        width
    }
}
