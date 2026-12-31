//! The line to speak to one of them, at its foot, and what stands in one that
//! has not begun yet. The window knows both, and the layer draws the frame
//! they stand in, so they are a view between the two.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{Pixels, WeakEntity};
use zephium_ui::maker::MakerMark;
use zephium_ui::parts::answer::{words, Scale};
use zephium_ui::parts::{ListRow, Typed as _};
use zephium_ui::sign::{Glyph, Sign};
use zephium_ui::tokens::{size, space, text};

use super::model::known;
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Of {
    Words,
    /// Where the next one works.
    Begins,
}

pub(in crate::shell) struct Foot {
    shell: WeakEntity<Shell>,
    of: Of,
    /// How wide it is drawn, while it is.
    wide: Rc<Cell<Option<Pixels>>>,
}

/// The same for the layer.
#[derive(Clone)]
pub(super) struct Stands {
    view: Entity<Foot>,
    wide: Rc<Cell<Option<Pixels>>>,
}

impl Stands {
    pub fn new(of: Of, cx: &mut Context<Shell>) -> Self {
        let wide: Rc<Cell<Option<Pixels>>> = Rc::default();
        let (shell, seen) = (cx.weak_entity(), wide.clone());
        let view = gpui::AppContext::new(cx, |_| Foot {
            shell,
            of,
            wide: seen,
        });
        // What is typed and chosen is the window's.
        let (hears, drawn) = (view.clone(), wide.clone());
        cx.observe_self(move |_, cx| {
            if drawn.get().is_some() {
                hears.update(cx, |_, cx| cx.notify());
            }
        })
        .detach();
        Self { view, wide }
    }

    pub fn at(&self, wide: Pixels) -> Entity<Foot> {
        self.wide.set(Some(wide));
        self.view.clone()
    }

    pub fn rests(&self) {
        self.wide.set(None);
    }
}

impl Render for Foot {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let wide = self.wide.get().unwrap_or_default();
        let of = self.of;
        let drawn = self.shell.update(cx, |s, cx| match of {
            Of::Words => s.session_part(wide, window, cx),
            Of::Begins => s.begins_part(cx),
        });
        div().size_full().children(drawn.ok().flatten())
    }
}

/// How long ago that was, as one says it.
fn since(at: &str) -> Option<SharedString> {
    let at: jiff::Timestamp = at.parse().ok()?;
    let ago = jiff::Timestamp::now().duration_since(at).as_secs().max(0);
    Some(match ago / 60 {
        0..=1 => "Just now".into(),
        m @ 2..=59 => format!("{m} min ago").into(),
        m @ 60..=1439 => format!("{} h ago", m / 60).into(),
        m if m < 2 * 1440 => "Yesterday".into(),
        m => format!("{} days ago", m / 1440).into(),
    })
}

impl Shell {
    /// Where the next one is to work, before anything is said to it.
    fn begins_part(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let look = cx.look();
        let new = self.working.new.as_ref()?;
        let named = |folder: &std::path::Path| {
            let name = folder.file_name().unwrap_or_default();
            SharedString::from(name.to_string_lossy().into_owned())
        };
        let within = |folder: &std::path::Path| {
            let of = folder.parent().and_then(|of| of.file_name());
            of.map(|of| SharedString::from(of.to_string_lossy().into_owned()))
        };
        let row = |id: usize, sign, name: SharedString, on| {
            let row = ListRow::new(("begins-in", id), name)
                .lead(
                    Glyph::new(sign)
                        .size(size::icon_m())
                        .color(look.ink.secondary),
                )
                .chosen(on);
            match on {
                true => row.end(Glyph::new(Sign::Tick).size(size::icon_s())),
                false => row,
            }
        };
        let mut rows: Vec<_> = self
            .folders()
            .into_iter()
            .take(4)
            .enumerate()
            .map(|(n, folder)| {
                let on = !new.fresh && new.folder.as_ref() == Some(&folder);
                let row = row(n, Sign::Folder, named(&folder), on);
                let row = match within(&folder).filter(|_| !on) {
                    Some(of) => row.detail(of),
                    None => row,
                };
                row.on_press(self.on_shell(cx, move |s, _, cx| {
                    s.works_for(Some(folder.clone()), cx);
                }))
            })
            .collect();
        rows.push(
            row(90, Sign::Add, "A new folder".into(), new.fresh)
                .on_press(self.on_shell(cx, |s, _, cx| s.works_for(None, cx))),
        );
        rows.push(
            row(91, Sign::More, "Another folder…".into(), false)
                .on_press(self.on_shell(cx, |s, _, cx| s.pick_folder(cx))),
        );
        let says = match (&new.folder, new.fresh, new.place) {
            (_, true, _) => "It begins with an empty folder, which gets its name from what you ask.",
            (None, ..) => "It works in one folder on this computer. Choose which.",
            (_, _, Some(protocol::Place::Folder)) => {
                "It changes the files where they lie. You can take back what it did."
            }
            _ => "It works in a copy of its own. What it changes comes into the folder once you say so.",
        };
        let found = new
            .found
            .iter()
            .take(3)
            .cloned()
            .enumerate()
            .map(|(n, found)| {
                let mark = MakerMark::new(known(&found.provider).0).size(size::icon_m());
                let row = ListRow::new(("begins-from", n), found.title.clone()).lead(mark);
                let row = match since(&found.updated_at) {
                    Some(since) => row.detail(since),
                    None => row,
                };
                row.on_press(self.on_shell(cx, move |s, _, cx| s.take_up(found.clone(), cx)))
            });
        let found: Vec<_> = found.collect();
        let found = (!found.is_empty()).then(|| {
            div()
                .flex()
                .flex_col()
                .gap(space::s8())
                .pb(space::s16())
                .child(
                    div()
                        .step(text::small())
                        .text_color(look.ink.tertiary)
                        .child("Go on from a terminal"),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .mx(-space::s8())
                        .children(found.into_iter().map(IntoElement::into_any_element)),
                )
        });
        Some(
            div()
                .size_full()
                .flex()
                .flex_col()
                .justify_end()
                .overflow_hidden()
                .gap(space::s12())
                .p(space::s24())
                .children(found)
                .child(words(
                    "Where should it work?",
                    text::heading(),
                    1,
                    look.ink.primary,
                    Scale(1.),
                ))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .mx(-space::s8())
                        .children(rows.into_iter().map(IntoElement::into_any_element)),
                )
                .child(
                    div()
                        .step(text::small())
                        .text_color(look.ink.secondary)
                        .child(says),
                )
                .into_any_element(),
        )
    }
}
