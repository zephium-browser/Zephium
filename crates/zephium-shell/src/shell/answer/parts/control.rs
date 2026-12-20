//! What the person can set: the rest of the answer follows it.

use zephium_ui::parts::answer::{Dial, Setting};

use super::*;

/// The currency a control's name gives, and the name without it.
pub(in crate::shell::answer) fn named(label: &str) -> (SharedString, &'static str) {
    let currency = ["USD", "EUR", "GBP"]
        .into_iter()
        .find(|c| label.contains(c))
        .or_else(|| label.contains('$').then_some("USD"))
        .or_else(|| label.contains('€').then_some("EUR"))
        .or_else(|| label.contains('£').then_some("GBP"))
        .unwrap_or("");
    let name = label.replace(['(', ')'], " ");
    let name = match currency {
        "" => name,
        code => name.replace(code, ""),
    };
    let words: Vec<_> = name.split_whitespace().collect();
    (words.join(" ").into(), currency)
}

impl InputKind {
    /// The value as the person reads it.
    pub(in crate::shell::answer) fn reads(&self, value: i64, currency: &str) -> SharedString {
        match self {
            Self::Choice(names) => usize::try_from(value)
                .ok()
                .and_then(|i| names.get(i))
                .cloned()
                .unwrap_or_default(),
            Self::Range { format, .. } => {
                zephium_host::cards::runs::regional(&format.display(value, currency)).into()
            }
        }
    }
}

impl AnswerLayer {
    pub(in crate::shell::answer) fn control(
        &self,
        id: u16,
        label: &SharedString,
        input: &InputKind,
        value: i64,
        sight: &Sight,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (name, currency) = named(label);
        let layer = cx.weak_entity();
        let set = move |to: i64, cx: &mut gpui::App| {
            let _ = layer.update(cx, |this, cx| this.set_control(id, to, cx));
        };
        let (min, max, step) = match input {
            InputKind::Choice(names) => {
                return Dial {
                    id,
                    name,
                    setting: Setting::Choice {
                        names: names.clone(),
                        chosen: value.max(0) as usize,
                    },
                    change: std::rc::Rc::new(move |to, _, cx| set(to as i64, cx)),
                    scale: sight.scale,
                }
                .into_any_element()
            }
            InputKind::Range { min, max, step, .. } => (*min, *max, (*step).max(1)),
        };
        let span = max.abs_diff(min).max(1);
        let reads = |v: i64| input.reads(v, currency);
        Dial {
            id,
            name,
            setting: Setting::Along {
                at: value.abs_diff(min) as f32 / span as f32,
                shown: reads(value),
                ends: (reads(min), reads(max)),
                step: step as f32 / span as f32,
            },
            // Every step is a place to land.
            change: std::rc::Rc::new(move |to, _, cx| {
                let steps = span / step as u64;
                let n = (f64::from(to) * span as f64 / step as f64).round() as u64;
                set(min.saturating_add_unsigned(n.min(steps) * step as u64), cx)
            }),
            scale: sight.scale,
        }
        .into_any_element()
    }
}
