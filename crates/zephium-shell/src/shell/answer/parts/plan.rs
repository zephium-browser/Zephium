//! Days of a trip, or steps to take.

use zephium_ui::sign::Sign;

use super::*;

/// "Saturday: Alfama, then the castle." says its own name first.
fn split(words: &str) -> (SharedString, SharedString) {
    const LONG: usize = 48;
    let cut = [": ", " – ", " — "]
        .into_iter()
        .filter_map(|mark| words.find(mark).map(|at| (at, mark.len())))
        .min()
        .filter(|(at, _)| *at > 0 && words[..*at].chars().count() <= LONG);
    match cut {
        Some((at, mark)) => (
            words[..at].to_owned().into(),
            capital(&words[at + mark..]).into(),
        ),
        None => (SharedString::default(), words.to_owned().into()),
    }
}

impl AnswerLayer {
    pub(super) fn plan(
        &self,
        doc: &AnswerView,
        block: &Block,
        sight: &Sight,
        cx: &mut Context<Self>,
    ) -> Option<Drawn> {
        let Part::Plan {
            title,
            days,
            items,
            tasks,
        } = &block.part
        else {
            return None;
        };
        let id = block.id;
        let made = self.made.contains(&id);
        let plan = look::Plan {
            id,
            steps: items
                .iter()
                .map(|(words, source)| {
                    let (name, words) = split(words);
                    look::PlanStep {
                        name,
                        words,
                        source: Some(*source).filter(|n| *n > 0),
                    }
                })
                .collect(),
            days: *days,
            tasks: tasks.then_some(made),
            trace: self.trace(cx),
            scale: sight.scale,
        };
        let name = match (title.is_empty(), days) {
            (false, _) => title.clone(),
            (true, true) => "Day by day".into(),
            (true, false) => "What to do".into(),
        };
        let mut drawn = Drawn::new(name, plan).from(cited(&block.part));
        if *tasks {
            let act = if made {
                Act::done("In Tasks")
            } else {
                let (layer, card) = (cx.weak_entity(), doc.card);
                Act::new(
                    "Make tasks",
                    std::rc::Rc::new(move |_, cx| {
                        let _ = layer.update(cx, |this, cx| {
                            this.made.insert(id);
                            cx.emit(AnswerIntent::Tasks(card, id));
                            cx.notify();
                        });
                    }),
                )
                .sign(Sign::Task)
            };
            let act = act.draw(("plan-tasks", id as usize), &sight.look, sight.scale);
            drawn.act = Some(act.into_any_element());
        }
        Some(drawn)
    }
}

#[cfg(test)]
mod tests {
    use super::split;

    #[test]
    fn a_step_is_named_by_what_it_begins_with() {
        let (name, words) = split("Saturday: walk up to the castle");
        assert_eq!(
            (name.as_ref(), words.as_ref()),
            ("Saturday", "Walk up to the castle")
        );
        assert_eq!(split("Book the flight").0.as_ref(), "");
        assert_eq!(split(": odd").0.as_ref(), "");
    }
}
