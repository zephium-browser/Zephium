//! What can be done with a thing where it stands. What is filled is what
//! Return does.

use gpui::{AnyElement, Context, IntoElement as _, ParentElement as _, SharedString};
use zephium_find::doing::Doing;
use zephium_find::{Found, What};
use zephium_ui::parts::launcher::Do;
use zephium_ui::parts::ButtonKind;
use zephium_ui::sign::{Glyph, Sign};
use zephium_ui::tokens::{size, ActiveLook as _};

use super::draw::keys;
use super::Launcher;
use crate::shell::creature::{self, State};

impl Launcher {
    /// A sign where something has no picture of its own.
    pub(super) fn sign_lead(&self, sign: Sign, cx: &Context<Self>) -> AnyElement {
        Glyph::new(sign)
            .size(size::icon_l())
            .color(cx.look().ink.secondary)
            .into_any_element()
    }

    /// The one who does it, as large as a sign.
    pub(super) fn who(&self, state: State) -> AnyElement {
        gpui::div()
            .child(creature::small(state, size::launcher_lead()))
            .into_any_element()
    }

    /// One thing to do with what is chosen.
    pub(super) fn deed_for(
        &self,
        id: &'static str,
        name: impl Into<SharedString>,
        keys: impl Into<SharedString>,
        cx: &Context<Self>,
        does: impl Fn(&mut Self, &mut gpui::Window, &mut Context<Self>) + 'static,
    ) -> Do {
        Do {
            id,
            name: name.into(),
            keys: keys.into(),
            kind: ButtonKind::Soft,
            press: self.press(cx, does),
        }
    }

    /// What Return does with it.
    pub(super) fn main_deed(&self, found: &Found, cx: &Context<Self>) -> Option<Do> {
        let name = match &found.what {
            What::Answer(quick) if quick.copy.is_empty() => return None,
            What::Copied(_) => match self.taken().len() {
                0 | 1 => "Paste".into(),
                many => format!("Paste {many}"),
            },
            what if self.is_so(what) => return None,
            what => self.verb(what).to_owned(),
        };
        let of = found.clone();
        (!name.is_empty()).then(|| Do {
            kind: ButtonKind::Main,
            ..self.deed_for("do-main", name, "↩", cx, move |this, window, cx| {
                this.pick(of.clone(), window, cx);
            })
        })
    }

    /// What else is done with it often enough to stand on its row.
    fn other_deeds(&self, found: &Found, cx: &Context<Self>) -> Vec<Do> {
        let private = self.around.private();
        let does = match &found.what {
            What::Search { words, .. } if !private && *words == self.typed.trim() => {
                let (note, task) = (words.clone(), words.clone());
                vec![
                    self.deed_for(
                        "do-note",
                        "Note",
                        keys("⌘N", "Ctrl N"),
                        cx,
                        move |this, window, cx| this.begin_note(&note, window, cx),
                    ),
                    self.deed_for(
                        "do-task",
                        "Task",
                        keys("⌘T", "Ctrl T"),
                        cx,
                        move |this, window, cx| this.keep_task(&task, window, cx),
                    ),
                ]
            }
            What::NewTask(words) if !private => {
                let words = words.clone();
                vec![self.deed_for(
                    "do-note",
                    "Note",
                    keys("⌘N", "Ctrl N"),
                    cx,
                    move |this, window, cx| this.begin_note(&words, window, cx),
                )]
            }
            What::Task(_) => vec![self.deed_for(
                "do-open",
                "Open",
                keys("⌘O", "Ctrl O"),
                cx,
                |this, window, cx| this.open_there(window, cx),
            )],
            What::App(_) => self.app_deeds(found, cx),
            _ => Vec::new(),
        };
        let bare = |does: Do| Do {
            kind: ButtonKind::Bare,
            ..does
        };
        does.into_iter().map(bare).collect()
    }

    /// An app that runs can be put aside.
    fn app_deeds(&self, found: &Found, cx: &Context<Self>) -> Vec<Do> {
        let all = self.all(found, "", cx).into_iter().enumerate();
        let all = all.filter_map(|(i, row)| match row.what {
            What::Do(doing @ (Doing::Hide | Doing::Quit)) => Some((i, row.name, doing)),
            _ => None,
        });
        all.map(|(i, name, doing)| {
            let of = found.clone();
            let id = if doing == Doing::Hide {
                "do-hide"
            } else {
                "do-quit"
            };
            // The second thing of all has a key of its own.
            let keys = if i == 1 {
                keys("⌥↩", "Alt ↩")
            } else {
                SharedString::default()
            };
            self.deed_for(id, name, keys, cx, move |this, window, cx| {
                this.about(of.clone(), window, cx);
                this.does(doing.clone(), window, cx);
            })
        })
        .collect()
    }

    /// All of it, on the row of the chosen thing. Where the thing is seen
    /// beside the rows there is only room for what Return does.
    pub(super) fn deeds(&self, found: &Found, alone: bool, cx: &Context<Self>) -> Vec<Do> {
        let mut does = if alone {
            self.other_deeds(found, cx)
        } else {
            Vec::new()
        };
        does.extend(self.main_deed(found, cx));
        does
    }
}
