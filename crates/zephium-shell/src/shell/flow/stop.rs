//! The stop before a step that sends, buys or deletes: what it is about to
//! do and where, and the answers. Return never allows it.

use gpui::{Context, SharedString};
use zephium_ui::parts::{Ask, Button, ButtonKind, Check, Checked};

use super::FlowIntent;
use crate::shell::Shell;

impl Shell {
    /// The site that was ticked to be opened as them from now on.
    pub(in crate::shell) fn always_enters(&self) -> Option<String> {
        let site = self.flow.stop.as_ref()?.always.as_ref()?;
        self.flow.always.then(|| site.to_string())
    }

    /// Says yes to a site once and for all.
    pub(in crate::shell) fn always_tick(&self, site: &str, cx: &Context<Self>) -> Check {
        let name = zephium_host::product::site_name(site);
        let serial = self.flow.serial;
        let shell = cx.weak_entity();
        Check::new(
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
        })
    }

    /// Whether what waits is asked in the conversation, among what was said, and
    /// so nowhere else.
    pub(in crate::shell) fn asked_in_talk(&self) -> bool {
        let stop = self.flow.stop.as_ref();
        stop.is_some_and(|stop| stop.kind == super::Consequence::Here)
            && self.connected.agent.aside
            && self.aside_out()
    }

    /// The question with its answers, as the island holds it.
    pub(in crate::shell) fn stop_sheet(&self, cx: &mut Context<Self>) -> Option<Ask> {
        let serial = self.flow.serial;
        let s = self.flow.stop.clone()?;
        if self.asked_in_talk() {
            return None;
        }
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
            .means(match &s.why {
                _ if manual => "Complete this step yourself, then continue.".into(),
                Some(why) if s.kind == super::Consequence::Here => why.clone(),
                _ => SharedString::from(s.kind.means()),
            })
            .aside(button(
                "stop-stop",
                "Stop the run",
                ButtonKind::Bare,
                FlowIntent::Stop(serial),
            ));
        if !s.command.is_empty() {
            sheet = sheet.over(format!("{} waits for you", s.command));
        }
        for (name, value) in s.facts() {
            sheet = sheet.fact(name, value);
        }
        if !waits
            && !manual
            && let Some(words) = self.spoken_agreement(&s)
        {
            sheet = sheet.fact("Say", words);
        }
        if let Some(site) = &s.always {
            sheet = sheet.inside(self.always_tick(site, cx));
        }
        // Only reading what was asked for is the likely answer. What changes
        // something never looks like it.
        let reads = s.kind == super::Consequence::Enter && !manual;
        let (yes, no) = match reads {
            true => (ButtonKind::Main, ButtonKind::Usual),
            false => (ButtonKind::Usual, ButtonKind::Main),
        };
        let allow = button(
            "stop-allow",
            s.kind.allow(),
            yes,
            FlowIntent::AllowOnce(serial),
        );
        let refuse = button(
            "stop-self",
            s.kind.refuse(manual),
            no,
            FlowIntent::DoItMyself(serial),
        );
        Some(match (manual, reads) {
            (true, _) => sheet.answer(refuse),
            (_, true) => sheet.answer(refuse).answer(allow),
            _ => sheet.answer(allow).answer(refuse),
        })
    }
}
