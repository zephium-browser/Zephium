//! The stop before a step that sends, buys or deletes: what it is about to
//! do and where, and the answers. Return never allows it.

use gpui::{
    div, point, px, size as area, AnyElement, Bounds, Context, InteractiveElement, IntoElement,
    ParentElement, Pixels, Styled,
};
use zephium_ui::parts::{Ask, Button, ButtonKind};
use zephium_ui::tokens::{size, space};

use super::FlowIntent;
use crate::shell::ask::measured;
use crate::shell::Shell;

impl Shell {
    /// The same words and answers under the field or in it.
    fn stop_sheet(&self, cx: &mut Context<Self>) -> Option<Ask> {
        let serial = self.flow.serial;
        let s = self.flow.stop.clone()?;
        let manual = self.connected.workflow.manual;
        let waits = self.connected.workflow.waiting;
        let shell = cx.entity().downgrade();
        let button = |id: &'static str, name: &'static str, kind: ButtonKind, i: FlowIntent| {
            let shell = shell.clone();
            Button::new(id, name)
                .disabled(waits)
                .kind(kind)
                .on_press(move |_, cx| {
                    let _ = shell.update(cx, |this, cx| {
                        // Only the question that is shown can be answered.
                        if this.flow.serial == serial && this.flow.stop.is_some() {
                            this.flow_intent(i.clone(), cx)
                        }
                    });
                })
        };
        let mut sheet = Ask::new(("stop", serial as usize), s.kind.sign(), s.step.clone())
            .tone(s.kind.tone())
            .means(if manual {
                "Complete this step yourself, then continue."
            } else {
                s.kind.means()
            })
            .aside(button(
                "stop-stop",
                "Stop the run",
                ButtonKind::Bare,
                FlowIntent::Stop,
            ));
        if !s.command.is_empty() {
            sheet = sheet.over(format!("{} waits for you", s.command));
        }
        if !s.site.is_empty() {
            sheet = sheet.fact("On", s.site.clone());
        }
        if let Some(target) = &s.target {
            sheet = sheet.fact(s.kind.to(), target.clone());
        }
        if !manual {
            sheet = sheet.answer(button(
                "stop-allow",
                s.kind.allow(),
                ButtonKind::Usual,
                FlowIntent::AllowOnce,
            ));
        }
        Some(sheet.answer(button(
            "stop-self",
            if manual {
                "I’ve done it"
            } else {
                "I’ll do it"
            },
            ButtonKind::Main,
            FlowIntent::DoItMyself,
        )))
    }

    /// The stop hanging under the field, where the field does not hold it.
    pub(in crate::shell) fn render_stop(
        &mut self,
        cw: f32,
        cx: &mut Context<Self>,
    ) -> Option<(AnyElement, Bounds<Pixels>)> {
        if self.field.hosts_stop || self.places.open.is_some() {
            return None;
        }
        let width = (size::ask() + space::s32() * 2.).min(px(cw) - space::s24());
        let sheet = self.stop_sheet(cx)?.width(width);
        let tall = self.flow.stop_height.clone();
        let height = if tall.get() > 0. {
            px(tall.get())
        } else {
            size::ask() / 2.
        };
        let at = point(
            (px(cw) - width) / 2.,
            px(crate::shell::field::FIELD_H) + space::s8(),
        );
        let el = div()
            .absolute()
            .left(at.x)
            .top(at.y)
            .child(sheet)
            .child(measured(tall))
            .into_any_element();
        Some((el, Bounds::new(at, area(width, height))))
    }

    /// The stop as the field shows it, and its height.
    pub(in crate::shell) fn stop_panel(
        &mut self,
        width: f32,
        cx: &mut Context<Self>,
    ) -> Option<(AnyElement, f32)> {
        let sheet = self.stop_sheet(cx)?.width(px(width)).bare();
        let tall = self.flow.stop_height.clone();
        let height = if tall.get() > 0. {
            tall.get()
        } else {
            size::ask().as_f32() / 2.
        };
        let el = div()
            .id("stop-in-field")
            .relative()
            .flex_none()
            .child(sheet)
            .child(measured(tall))
            .into_any_element();
        Some((el, height))
    }
}
