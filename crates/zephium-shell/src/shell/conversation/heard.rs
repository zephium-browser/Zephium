//! Someone speaks in the chat: the field shows how loud it is, and what is
//! heard stands where the answer will.
use gpui::prelude::FluentBuilder as _;
use gpui::{
    canvas, div, fill, point, px, size as area, AnyElement, Bounds, Context, Entity,
    InteractiveElement as _, IntoElement, ParentElement, Pixels, Render, SharedString,
    StatefulInteractiveElement as _, Styled, Subscription, Window,
};
use zephium_ui::parts::answer::{self as look, Scale};
use zephium_ui::parts::island::Spoken;
use zephium_ui::parts::{Button, ButtonKind, ButtonSize, Typed as _};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{line, size, space, text, ActiveLook as _};

use crate::shell::island::{self, Voice};
use crate::shell::Shell;

/// From one stroke to the next.
const STEP: f32 = 5.;

/// How loud it was in the last moments, the newest at the right.
pub(in crate::shell) struct Wave {
    of: Entity<Spoken>,
    _again: Subscription,
}

impl Wave {
    pub(in crate::shell) fn new(of: Entity<Spoken>, cx: &mut Context<Self>) -> Self {
        let _again = cx.observe(&of, |_, _, cx| cx.notify());
        Self { of, _again }
    }
}

impl Render for Wave {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = cx.look();
        let of = self.of.read(cx);
        if let Some(state) = of.state() {
            return div()
                .size_full()
                .flex()
                .items_center()
                .step(text::body())
                .text_color(look.ink.secondary)
                .child(div().min_w_0().truncate().child(state))
                .into_any_element();
        }
        let past: Vec<f32> = of.past().collect();
        let (loud, quiet) = match of.own {
            true => (look.ink.primary, look.ink.faint),
            false => (look.ink.secondary, look.ink.faint),
        };
        canvas(
            |_, _, _| (),
            move |bounds: Bounds<Pixels>, _, window, _| {
                let wide = line::mark().max(px(2.));
                let many = (bounds.size.width / px(STEP)) as usize;
                for n in 0..many {
                    let level = past.get(n).copied().unwrap_or(0.);
                    let high = (bounds.size.height * level.clamp(0., 1.)).max(wide);
                    let ink = if high > wide { loud } else { quiet };
                    let right = bounds.right() - px(STEP) * n as f32 - wide;
                    let at = point(right, bounds.center().y - high / 2.);
                    let stroke = Bounds::new(at, area(wide, high));
                    window.paint_quad(fill(stroke, ink).corner_radii(wide / 2.));
                }
            },
        )
        .size_full()
        .into_any_element()
    }
}

impl Shell {
    /// Whether what is said now is said in the chat, and seen there.
    pub(in crate::shell) fn voice_here(&self) -> bool {
        self.island.voice.is_some() && self.aside_out() && !self.voice.away
    }

    /// The field while someone speaks: how it sounds, and at most two things
    /// to do about it. Over once there is nobody to hear.
    pub(super) fn spoken_field(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let voice = self.island.voice.as_ref().filter(|_| self.voice_here())?;
        let button = |id: &'static str, sign, name: &'static str| {
            Button::icon(id, sign, name).kind(ButtonKind::Bare)
        };
        let mut close = "Stop";
        let act = match voice {
            Voice::Listening(_) => {
                close = "Discard";
                let done = Button::icon("talk-heard", Sign::Send, "Done")
                    .kind(ButtonKind::Main)
                    .on_press(self.on_shell(cx, |s, _, cx| s.finish_voice(cx)));
                Some(done)
            }
            Voice::Live(_, muted) if self.live_open() => {
                let muted = *muted;
                let name = if muted {
                    "Turn the microphone on"
                } else {
                    "Turn the microphone off"
                };
                let mute = button("talk-mute", Sign::Speak, name)
                    .on(!muted)
                    .on_press(self.on_shell(cx, move |s, _, _| s.mute_live(!muted)));
                Some(mute)
            }
            Voice::Issue(_) | Voice::Disconnected(..) => return None,
            _ => None,
        };
        let shown = match (voice, &self.voice.wave) {
            (Voice::Listening(_) | Voice::Live(..), Some(wave)) => wave.clone().into_any_element(),
            (Voice::Finishing, _) => state("Finishing…", cx),
            _ => state("Speaking", cx),
        };
        let close = button("talk-hush", Sign::Close, close)
            .help_keys("Esc")
            .on_press(self.on_shell(cx, |s, _, cx| s.cancel_voice(cx)));
        Some(
            div()
                .id("talk-voice")
                .role(gpui::Role::Status)
                .flex()
                .items_center()
                .gap(space::s2())
                .h(size::control_l())
                .pl(space::s12())
                .pr((size::control_l() - size::control_m()) / 2.)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .h(size::icon_l())
                        .mr(space::s6())
                        .child(shown),
                )
                .children(act)
                .child(close)
                .into_any_element(),
        )
    }

    /// What was heard last, and what was said to it.
    pub(super) fn heard_now(&self, cx: &gpui::App) -> Option<(SharedString, SharedString)> {
        let voice = self.island.voice.as_ref().filter(|_| self.voice_here())?;
        let (Voice::Listening(line) | Voice::Live(line, _)) = voice else {
            return None;
        };
        let line = line.read(cx);
        let any = !line.heard.is_empty() || !line.told.is_empty();
        any.then(|| (line.heard.clone(), line.told.clone()))
    }

    pub(super) fn heard_here(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let look = cx.look();
        let (heard, told) = self.companion.heard.clone();
        let words = |words: SharedString, step, lines, ink| {
            (!words.is_empty()).then(|| look::words(words, step, lines, ink, Scale(1.)))
        };
        if told.is_empty() {
            let heard = words(heard, text::heading(), 6, look.ink.primary)?;
            return Some(heard.into_any_element());
        }
        Some(
            div()
                .flex()
                .flex_col()
                .gap(space::s8())
                .children(words(heard, text::body(), 3, look.ink.secondary))
                .children(words(told, text::title(), 8, look.ink.primary))
                .into_any_element(),
        )
    }

    /// Why nobody hears any more, and what helps. The field can be written in
    /// again meanwhile.
    pub(super) fn unheard(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let voice = self.island.voice.as_ref().filter(|_| self.voice_here())?;
        let press =
            |id: &'static str, name: &'static str| Button::new(id, name).size(ButtonSize::Small);
        let (says, act) = match voice {
            Voice::Disconnected(why, setting, again) => {
                let act = match setting.is_empty() {
                    true => press("talk-again", again)
                        .on_press(self.on_shell(cx, |s, w, cx| s.start_live(w, cx))),
                    false => {
                        let setting = *setting;
                        press("talk-settings", "Settings").on_press(
                            self.on_shell(cx, move |s, _, cx| s.voice_settings(setting, cx)),
                        )
                    }
                };
                (*why, act)
            }
            Voice::Issue(issue) => {
                let (issue, (words, setting)) = (*issue, island::voice::help(*issue));
                let online = issue == zephium_host::voice::Fault::NeedsConsent;
                let name = if online { "Allow once" } else { "Try again" };
                let act = match setting.is_empty() {
                    true => press("talk-again", name)
                        .on_press(self.on_shell(cx, move |s, w, cx| s.listen_voice(online, w, cx))),
                    false => press("talk-settings", "Settings")
                        .on_press(self.on_shell(cx, move |s, _, cx| s.voice_settings(setting, cx))),
                };
                (words, act)
            }
            _ => return None,
        };
        let look = cx.look();
        let close = press("talk-unheard", "Dismiss")
            .kind(ButtonKind::Bare)
            .on_press(self.on_shell(cx, |s, _, cx| s.cancel_voice(cx)));
        Some(
            div()
                .flex()
                .flex_col()
                .gap(space::s8())
                .child(look::words(
                    SharedString::from(says),
                    text::title(),
                    4,
                    look.ink.primary,
                    Scale(1.),
                ))
                .child(div().flex().gap(space::s4()).child(act).child(close))
                .into_any_element(),
        )
    }

    /// What the live voice needs an answer to, and that it ends soon.
    pub(super) fn voice_needs(&self, wide: Pixels, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.voice_here() {
            return None;
        }
        let sheet = self.voice_review(wide, cx);
        let ends = self.voice_ends().map(|words| {
            div()
                .px(space::s8())
                .step(text::small())
                .text_color(cx.look().ink.secondary)
                .child(words)
        });
        (sheet.is_some() || ends.is_some()).then(|| {
            div()
                .flex()
                .flex_col()
                .gap(space::s8())
                .children(ends)
                .when_some(sheet, |el, sheet| el.child(sheet))
                .into_any_element()
        })
    }
}

fn state(words: &'static str, cx: &gpui::App) -> AnyElement {
    div()
        .step(text::body())
        .text_color(cx.look().ink.secondary)
        .child(words)
        .into_any_element()
}
