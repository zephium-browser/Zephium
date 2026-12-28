//! The stop before a step that sends, buys or deletes: what it is about to
//! do and where, and the answers. Return never allows it.

use gpui::Context;
use zephium_ui::parts::{Ask, Button, ButtonKind, Check, Checked};

use super::FlowIntent;
use crate::shell::Shell;

impl Shell {
    /// The site that was ticked to be opened as them from now on.
    pub(in crate::shell) fn always_enters(&self) -> Option<String> {
        let site = self.flow.stop.as_ref()?.always.as_ref()?;
        self.flow.always.then(|| site.to_string())
    }

    /// The question with its answers, as the island holds it.
    pub(in crate::shell) fn stop_sheet(&self, cx: &mut Context<Self>) -> Option<Ask> {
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
        if !waits
            && !manual
            && let Some(words) = self.spoken_agreement(&s)
        {
            sheet = sheet.fact("Say", words);
        }
        if let Some(site) = &s.always {
            let name = zephium_host::product::site_name(site);
            let shell = cx.entity().downgrade();
            let tick = Check::new(
                "stop-always",
                format!("From now on, whenever I name {name}"),
                match self.flow.always {
                    true => Checked::Yes,
                    false => Checked::No,
                },
            )
            .on_change(move |on, _, cx| {
                let _ = shell.update(cx, |this, cx| {
                    this.flow.always = on && this.flow.serial == serial;
                    cx.notify()
                });
            });
            sheet = sheet.inside(tick);
        }
        // Only reading what was asked for is the likely answer. What changes
        // something never looks like it.
        let reads = s.kind == super::Consequence::Enter && !manual;
        let (yes, no) = match reads {
            true => (ButtonKind::Main, ButtonKind::Usual),
            false => (ButtonKind::Usual, ButtonKind::Main),
        };
        let allow = button("stop-allow", s.kind.allow(), yes, FlowIntent::AllowOnce);
        let refuse = button(
            "stop-self",
            s.kind.refuse(manual),
            no,
            FlowIntent::DoItMyself,
        );
        Some(match (manual, reads) {
            (true, _) => sheet.answer(refuse),
            (_, true) => sheet.answer(refuse).answer(allow),
            _ => sheet.answer(allow).answer(refuse),
        })
    }
}
