use super::*;

impl Shell {
    pub(super) fn with_focus(
        &mut self,
        wide: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (Over, Option<AnyElement>) {
        let (over, run) = self.over_island(wide, window, cx);
        if over == Over::Voice {
            return (over, run);
        }
        let Some(status) = self.focus_status() else {
            self.island.focus_open = false;
            return (over, run);
        };
        let needs = matches!(over, Over::Asks(_) | Over::Voice)
            || over != Over::Nothing
                && matches!(
                    self.run_line(),
                    Some(
                        RunLine::Asking { .. }
                            | RunLine::Question { .. }
                            | RunLine::Failed { .. }
                            | RunLine::NotSetUp { .. }
                    )
                );
        if needs && self.island.over != over && self.island.over != Over::FocusSheet {
            self.island.focus_open = false;
        }
        if over == Over::Nothing {
            self.island.open = false;
        }
        let open = self.island.focus_open;
        let (icon, label) = if self.focus_paused() {
            (Sign::Play, "Resume focus")
        } else {
            (Sign::Pause, "Pause focus")
        };
        let allowed = self.allowed_left();
        let focus = if open {
            div()
                .w(wide)
                .p(space::s8())
                .flex()
                .flex_col()
                .gap(space::s6())
                .child(self.opened_head("Focus".into(), cx))
                .child(div().step(text::label()).child(status))
                .children(allowed)
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(space::s6())
                        .child(
                            Button::new("island-pause", label)
                                .sign(icon)
                                .on_press(self.on_shell(cx, |s, _, cx| s.toggle_focus(cx))),
                        )
                        .child(
                            Button::new("island-end", "End focus")
                                .on_press(self.on_shell(cx, |s, _, cx| s.end_focus(cx))),
                        )
                        .child(
                            Button::icon("island-time", Sign::Settings, "Focus settings").on_press(
                                self.on_shell(cx, |s, _, cx| {
                                    s.open_run(false, cx);
                                    s.bring(super::super::places::Panel::Time, cx)
                                }),
                            ),
                        ),
                )
        } else {
            let handle = window
                .use_keyed_state("focus-actions", cx, |_, cx| cx.focus_handle())
                .read(cx)
                .clone();
            let keyboard = window.last_input_was_keyboard() && handle.contains_focused(window, cx);
            let line = allowed.map_or_else(|| status.clone(), |a| format!("{status}  ·  {a}"));
            div()
                .track_focus(&handle)
                .group("focus-line")
                .flex()
                .items_center()
                .max_w(wide)
                .pl(space::s6())
                .h(size::control_l() + space::s4())
                .child(
                    div().min_w_0().flex_shrink(1.).one_line().child(
                        Button::new("island-focus", line)
                            .sign(Sign::Clock)
                            .kind(ButtonKind::Bare)
                            .on_press(self.on_shell(cx, |s, _, cx| {
                                s.island.open = false;
                                s.island.focus_open = true;
                                cx.notify()
                            })),
                    ),
                )
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .opacity(if keyboard { 1. } else { 0. })
                        .group_hover("focus-line", |e| e.opacity(1.))
                        .child(
                            Button::icon("focus-hold", icon, label)
                                .size(ButtonSize::Small)
                                .on_press(self.on_shell(cx, |s, _, cx| s.toggle_focus(cx))),
                        )
                        .child(
                            Button::icon("focus-end", Sign::Close, "End focus")
                                .size(ButtonSize::Small)
                                .on_press(self.on_shell(cx, |s, _, cx| s.end_focus(cx))),
                        ),
                )
        };
        let mut both = div().flex().flex_col().items_center();
        if needs || self.island.open {
            both = both.children(run).child(focus)
        } else {
            both = both.child(focus).children(run)
        }
        let state = if open {
            Over::FocusSheet
        } else if over == Over::Nothing {
            Over::Focus
        } else {
            over
        };
        (state, Some(both.into_any_element()))
    }
}
