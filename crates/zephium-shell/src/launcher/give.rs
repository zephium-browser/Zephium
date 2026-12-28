//! Something gets a key that opens it from any app. The next press is the key,
//! and the launcher stays where it is.

use gpui::{
    div, AnyElement, Context, IntoElement as _, Keystroke, Modifiers, ParentElement as _,
    SharedString, Styled as _, Window,
};
use zephium_find::{Found, What};
use zephium_host::own_keys::OwnKey;
use zephium_ui::parts::launcher::{foot, Deed as Do, KeyCaps};
use zephium_ui::parts::Typed as _;
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{space, text, ActiveLook as _};

use super::{Change, Has, Hearing, Launcher, No, REFUSED};
use crate::shell::places::keyboard::{caps, pressed_everywhere};

pub(super) struct Gives {
    /// What gets it. Its keys are empty until some were pressed.
    own: OwnKey,
    held: Modifiers,
    /// Why the last ones aren't its key.
    no: Option<No>,
    /// While it is there, no key opens anything.
    hearing: Hearing,
}

impl Launcher {
    /// How it stands in the table of keys, if it can have one.
    pub(super) fn owned(&self, found: &Found) -> Option<OwnKey> {
        if self.around.private() {
            return None;
        }
        let page = |url: &String| What::Page(url.clone()).key();
        let of = match &found.what {
            What::App(_)
            | What::File(_)
            | What::Workspace(_)
            | What::Note(_)
            | What::Command(_)
            | What::Turn(..) => found.what.key()?,
            What::Page(_) | What::Card(..) => page(found.url.as_ref()?)?,
            _ => return None,
        };
        let somebodys = !matches!(found.what, What::App(_) | What::File(_) | What::Command(_))
            && !matches!(found.what, What::Turn(..));
        let is_page = matches!(found.what, What::Page(_) | What::Card(..));
        Some(OwnKey {
            keys: String::new(),
            of,
            name: found.name.clone(),
            url: found.url.clone().filter(|_| is_page),
            whose: self.around.whose().filter(|_| somebodys),
            gone: false,
        })
    }

    pub(super) fn begin_giving(
        &mut self,
        own: OwnKey,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (this, here) = (cx.weak_entity(), window.window_handle());
        let told = move |keys, cx: &mut gpui::App| {
            let _ = here.update(cx, |_, window, cx| {
                this.update(cx, |this, cx| this.try_key(keys, false, window, cx))
            });
        };
        let Some(hearing) = super::hear(told, cx) else {
            self.said = Some((
                false,
                "This copy of Zephium doesn’t listen for shortcuts in other apps.".into(),
            ));
            return cx.notify();
        };
        self.said = None;
        // What was typed only led here.
        self.write("", window, cx);
        self.answer(cx);
        self.gives = Some(Gives {
            own,
            held: Modifiers::default(),
            no: None,
            hearing,
        });
        self.announcer
            .say("Press the shortcut for it. Escape leaves it as it is.");
        cx.notify();
    }

    /// Others are held now, and are seen while the last key is still looked
    /// for.
    pub(super) fn hold(&mut self, held: &Modifiers, cx: &mut Context<Self>) {
        let Some(gives) = &mut self.gives else { return };
        let all = [held.platform, held.shift, held.alt, held.control];
        gives.hearing.hold(all, cx);
        if gives.held == *held {
            return;
        }
        gives.held = *held;
        if held.modified() {
            gives.no = None;
            gives.own.keys.clear();
        }
        cx.notify();
    }

    /// Every key is for it.
    pub(super) fn key_give(
        &mut self,
        stroke: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(gives) = &self.gives else {
            return false;
        };
        let bare = !stroke.modifiers.modified();
        match stroke.key.as_str() {
            "" | "shift" | "control" | "alt" | "platform" | "function" | "capslock" => {}
            "escape" if bare => {
                self.gives = None;
            }
            "enter" if bare && matches!(gives.no, Some(No::Has(_))) => self.move_key(window, cx),
            _ => match pressed_everywhere(stroke) {
                Some(keys) => self.try_key(keys, false, window, cx),
                None => {
                    if let Some(gives) = &mut self.gives {
                        let why = "This shortcut can’t be used. Choose another.";
                        gives.no = Some(No::Never(why));
                    }
                }
            },
        }
        cx.notify();
        true
    }

    fn move_key(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(gives) = &self.gives {
            self.try_key(gives.own.keys.clone(), true, window, cx);
        }
    }

    fn try_key(&mut self, keys: String, moves: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(gives) = &mut self.gives else { return };
        gives.own.keys = keys;
        let own = gives.own.clone();
        let given = if !moves {
            super::try_give(own.clone(), &self.here.settings.keymap, cx)
        } else if super::give(own.clone(), cx) {
            if let Some(No::Has(Has::Window(id, _))) = gives.no {
                let done = self.around.change(Change::NoKeys(id), cx);
                done.into_iter().for_each(gpui::Task::detach);
            }
            Ok(())
        } else {
            Err(No::Refused)
        };
        match given {
            Ok(()) => {
                // Back to its row, where the key stands from now on.
                self.gives = None;
                self.go_back(window, cx);
                self.look_around(cx);
                let key = super::key_of(&own.of, cx).unwrap_or_default();
                self.tell(format!("{key} opens {} now", own.name), cx);
            }
            Err(no) => {
                self.announcer.say(&told(&no, &own));
                if let Some(gives) = &mut self.gives {
                    gives.no = Some(no);
                }
            }
        }
        cx.notify();
    }

    pub(super) fn give_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let look = cx.look();
        let Some(gives) = &self.gives else {
            return div().into_any_element();
        };
        let clash = gives.no.is_some();
        let shown = caps(&gives.held, &gives.own.keys);
        let title = match &gives.no {
            Some(no) => told(no, &gives.own),
            None => format!("Press the shortcut for {}", gives.own.name).into(),
        };
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .items_center()
            .justify_center()
            .gap(space::s24())
            .px(space::s24())
            .child(KeyCaps::new(shown).quiet(clash))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(space::s6())
                    .child(
                        div()
                            .step(text::title())
                            .text_color(look.ink.primary)
                            .one_line()
                            .child(title),
                    )
                    .child(
                        div()
                            .step(text::body())
                            .text_color(look.ink.tertiary)
                            .child(match &gives.no {
                                Some(No::Has(_)) => "Move it here, or press another one.",
                                Some(_) => "Nothing was changed.",
                                None => {
                                    "Other apps won’t get this shortcut while Zephium is running."
                                }
                            }),
                    ),
            )
            .pb(space::s24())
            .into_any_element()
    }

    pub(super) fn give_deeds(&self, cx: &mut Context<Self>) -> gpui::Div {
        let leave = Do {
            id: "do-leave",
            name: "Cancel".into(),
            sign: Sign::Back,
            keys: "Esc".into(),
            press: self.press(cx, |this, _, cx| {
                this.gives = None;
                cx.notify();
            }),
        };
        let mut left = vec![leave.into_any_element()];
        let has = |gives: &Gives| matches!(gives.no, Some(No::Has(_)));
        if self.gives.as_ref().is_some_and(has) {
            left.push(
                Do {
                    id: "do-move",
                    name: "Move it here".into(),
                    sign: Sign::Tick,
                    keys: "↩".into(),
                    press: self.press(cx, Self::move_key),
                }
                .into_any_element(),
            );
        }
        foot(left, None, cx)
    }
}

/// Why these keys aren't its key, in a sentence.
fn told(no: &No, own: &OwnKey) -> SharedString {
    let keys = crate::shell::places::keyboard::shown_everywhere(&own.keys);
    match no {
        No::Never(why) => (*why).into(),
        No::Refused => REFUSED.into(),
        No::Has(Has::Own(had)) => format!("{keys} opens {had}").into(),
        No::Has(Has::Window(_, name)) => format!("{keys} is “{name}” in Zephium").into(),
    }
}
