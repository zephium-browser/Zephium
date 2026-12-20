use super::*;
use gpui::{prelude::FluentBuilder as _, StatefulInteractiveElement as _};
use zephium_ui::{
    material::{Lit, Reach, Relief},
    parts::inline,
    tokens::Depth,
};

fn choices(id: &'static str, label: impl Into<SharedString>, items: Vec<MenuItem>) -> Opens {
    let label = label.into();
    Opens::new(
        id,
        move |open, press| {
            Button::new(id, label)
                .kind(ButtonKind::Bare)
                .size(ButtonSize::Small)
                .on(open)
                .on_press(move |w, cx| press(w, cx))
        },
        Body::Menu(
            Menu::new(
                SharedString::from(format!("{id}-choices")),
                size::menu_wide(),
            )
            .group(items),
        ),
    )
}

impl Shell {
    fn watch_choice(
        &self,
        label: &'static str,
        selected: bool,
        cx: &Context<Self>,
        change: impl Fn(&mut Sheet) + 'static,
    ) -> MenuItem {
        let item = MenuItem::new(label, label).on_press(self.on_shell(cx, move |s, w, cx| {
            if let Some(sheet) = &mut s.connected.watch.sheet
                && !sheet.busy
            {
                change(sheet);
                sheet.input.update(cx, |i, cx| i.focus(w, cx));
                cx.notify();
            }
        }));
        if selected {
            item.ticked()
        } else {
            item
        }
    }

    pub(in crate::shell) fn render_watch(
        &self,
        width: Pixels,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let sheet = self.connected.watch.sheet.as_ref()?;
        let look = zephium_ui::tokens::ActiveLook::look(&**cx);
        let o = &sheet.options;
        let cloud = o.account.is_some();
        let wide = (size::ask() + space::s32()).min(width - space::s24());
        let pad = if wide < size::ask() {
            space::s16()
        } else {
            space::s24()
        };
        let title = if o.complete.is_some() {
            "Finish this task when"
        } else {
            "Tell me when"
        };
        let intervals = [
            (60, "every hour"),
            (360, "every 6 hours"),
            (720, "every 12 hours"),
            (1440, "every day"),
        ];
        let every = intervals.iter().find(|(n, _)| *n == o.minutes).map_or_else(
            || format!("every {} minutes", o.minutes),
            |(_, words)| words.to_string(),
        );
        let times = intervals
            .into_iter()
            .filter(|(n, _)| cloud || *n >= LOCAL_MINUTES)
            .map(|(n, words)| {
                self.watch_choice(words, n == o.minutes, cx, move |s| s.options.minutes = n)
            })
            .collect();
        let until = o.until.map_or_else(
            || "until I stop".to_owned(),
            |t| format!("until {}", when(t)),
        );
        let stops = [("until I stop", 0), ("for a week", 7), ("for 30 days", 30)]
            .into_iter()
            .map(|(words, n)| {
                self.watch_choice(words, n == 0 && o.until.is_none(), cx, move |s| {
                    s.options.until = (n > 0).then(|| now() + n * 86_400_000)
                })
            })
            .collect();
        let alerts = [
            self.watch_choice("quietly", !o.urgent, cx, |s| s.options.urgent = false),
            self.watch_choice("notify me", o.urgent, cx, |s| s.options.urgent = true),
        ];
        let schedule = div()
            .flex()
            .flex_wrap()
            .items_center()
            .ml(-space::s8())
            .step(text::body())
            .text_color(look.ink.tertiary)
            .child(choices("every", every, times))
            .child("·")
            .child(choices("until", until, stops))
            .child("·")
            .child(choices(
                "alert",
                if o.urgent { "notify me" } else { "quietly" },
                alerts.into(),
            ));
        let mut runs = Vec::new();
        if sheet.edit.is_none() || !cloud {
            runs.push(
                self.watch_choice("On this device", !cloud && !o.signed, cx, |s| {
                    s.options.signed = false;
                    s.options.account = None;
                    s.options.minutes = s.options.minutes.max(LOCAL_MINUTES);
                }),
            );
            if !self.store.link.temporary {
                runs.push(self.watch_choice("Use my sign-in here", o.signed, cx, |s| {
                    s.options.signed = true;
                    s.options.account = None;
                    s.options.minutes = s.options.minutes.max(LOCAL_MINUTES);
                }));
            }
        }
        let mut info = None;
        if let Some(a) = &sheet.allowance {
            if a.used < a.limit && a.count < 128 {
                runs.push(self.watch_choice("In the cloud", cloud, cx, |s| {
                    s.options.signed = false;
                    s.options.account = s.allowance.as_ref().map(|a| a.account.clone());
                }));
            } else {
                info = Some("Cloud watch limit reached.".to_owned());
            }
        }
        if cloud {
            let quota = sheet
                .allowance
                .as_ref()
                .map(|a| format!(" {} of {} monthly checks used.", a.used, a.limit))
                .unwrap_or_default();
            info = Some(format!(
                "Zephium sends the public address, condition and schedule to the cloud.{quota}"
            ));
        } else if o.signed {
            info = Some("Checks while Zephium is open. Your cookies stay here.".into());
        } else if sheet.loading {
            info = Some("Checking your allowance…".into());
        } else if info.is_none() && runs.len() > 1 {
            info = Some("Checks while Zephium is open.".into());
        }
        let location = if cloud {
            "In the cloud"
        } else if o.signed {
            "Using my sign-in here"
        } else {
            "On this device"
        };
        let stacked =
            wide < size::ask() && (o.complete.is_some() || wide < size::menu_choices() * 2.);
        let sentence = div()
            .flex()
            .items_center()
            .gap(space::s4())
            .step(text::reading())
            .capture_key_down(cx.listener(|s, event: &gpui::KeyDownEvent, w, cx| {
                if event.keystroke.key == "enter"
                    && !event.keystroke.modifiers.modified()
                    && s.connected
                        .watch
                        .sheet
                        .as_ref()
                        .is_some_and(|sheet| !sheet.input.read(cx).is_composing())
                {
                    cx.stop_propagation();
                    s.keep_watch(w, cx);
                }
            }))
            .when(stacked, |el| el.flex_col().items_start())
            .child(div().flex_none().whitespace_nowrap().child(title))
            .child(
                div()
                    .when(stacked, |el| el.w_full().flex_none())
                    .when(!stacked, |el| el.flex_1().min_w_0())
                    .overflow_hidden()
                    .child(inline::line(
                        &sheet.input,
                        "Condition",
                        gpui::FontWeight::SEMIBOLD,
                    )),
            );
        let panel = div()
            .id("watch-sheet")
            .role(gpui::Role::Dialog)
            .aria_label(title)
            .occlude()
            .w(wide)
            .p(pad)
            .flex()
            .flex_col()
            .gap(space::s16())
            .bg(look.tone.overlay)
            .text_color(look.ink.primary)
            .shadow(look.shadow(Depth::Overlay))
            .lit(radius::card(), look.edge(Relief::Raised, Reach::Panel))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(space::s8())
                    .step(text::label())
                    .text_color(look.ink.secondary)
                    .child(self.watch_icon(o, cx))
                    .child(div().flex_1().min_w_0().one_line().child(site(&o.at.url)))
                    .children((runs.len() > 1).then(|| {
                        choices("watch-location", location, runs).anchor(gpui::Anchor::TopRight)
                    })),
            )
            .children((!o.at.quote.is_empty()).then(|| {
                div()
                    .step(text::body())
                    .text_color(look.ink.secondary)
                    .child(answer::short(&o.at.quote, 120).to_string())
            }))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(space::s4())
                    .child(sentence)
                    .child(schedule),
            )
            .children(sheet.error.map(String::from).or(info).map(|words| {
                div()
                    .step(text::body())
                    .text_color(if sheet.error.is_some() {
                        look.status.bad.text
                    } else {
                        look.ink.secondary
                    })
                    .child(words)
            }))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_end()
                    .items_center()
                    .gap(space::s8())
                    .child(
                        Button::new("cancel-watch", "Cancel")
                            .kind(ButtonKind::Bare)
                            .on_press(self.on_shell(cx, |s, w, cx| {
                                s.close_watch(w, cx);
                            })),
                    )
                    .child(
                        Button::new(
                            "keep-watch",
                            if sheet.edit.is_some() {
                                "Save"
                            } else if cloud {
                                "Start in cloud"
                            } else {
                                "Start watching"
                            },
                        )
                        .kind(ButtonKind::Main)
                        .keys("Enter")
                        .disabled(sheet.busy)
                        .on_press(self.on_shell(cx, |s, w, cx| s.keep_watch(w, cx))),
                    ),
            );
        Some(
            div()
                .id("watch-cover")
                .absolute()
                .inset_0()
                .occlude()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .bg(look.tone.well.opacity(0.75))
                .child(panel)
                .into_any_element(),
        )
    }
}
