//! Pointing at what one means on the page a piece of work made.

use zephium_host::cards::outside::Selected;
use zephium_host::contract::Pointed;

use super::field::clip;
use super::*;

/// More of a thing's own words than this say nothing new.
const WORDS: usize = 600;

/// Something is pointed at on this page.
pub(super) struct Pointing {
    pub page: CardId,
    _picks: Task<()>,
}

/// How a program finds it again, and what it says.
fn described(spot: &Pointed) -> String {
    let mut words = format!("“{}”", spot.label.trim());
    if let Some(selector) = &spot.selector {
        words.push_str(&format!(", found by `{selector}`"));
    }
    let text = spot.text.split_whitespace().collect::<Vec<_>>().join(" ");
    if !text.is_empty() && text != spot.label.trim() {
        let end = text.floor_char_boundary(WORDS);
        words.push_str(&format!(". It says: {}", &text[..end]));
    }
    words
}

/// What the person sees there, or what it is where it says nothing.
pub(in crate::shell) fn called(spot: &Pointed) -> String {
    /// As much as a name has.
    const SHORT: usize = 28;
    let text = spot.text.split_whitespace().collect::<Vec<_>>().join(" ");
    match (text.chars().count(), spot.label.trim()) {
        (1..=SHORT, _) => text,
        (_, "") => "This part".to_owned(),
        (_, label) => clip(label),
    }
}

/// What is pointed at goes along with the page it stands on, one thing under
/// the other.
pub(super) fn point_out(selected: &mut Vec<Selected>, page: Selected, title: &str, words: &str) {
    let known = selected.iter_mut().find(|s| s.card == page.card);
    let on = match known {
        Some(known) => known,
        None => {
            selected.push(page);
            let last = selected.len() - 1;
            &mut selected[last]
        }
    };
    on.words = None;
    let quote = on
        .quote
        .get_or_insert_with(|| format!("On the page “{title}” the person points at:"));
    quote.push_str(&format!("\n- {words}"));
}

/// The words as they are sent: what they are about stands in front of them.
pub(super) fn about(words: &str, given: &[Given]) -> String {
    let spots = given.iter().filter_map(|g| match g {
        Given::Spot { label, .. } => Some(format!("“{label}”")),
        _ => None,
    });
    let spots: Vec<_> = spots.collect();
    match spots.is_empty() {
        true => words.to_owned(),
        false => format!("{}: {words}", spots.join(" and ")),
    }
}

impl Shell {
    /// The page the chosen one made, where it can be pointed at.
    pub(in crate::shell) fn points_at(&self, cx: &gpui::App) -> Option<CardId> {
        let work = self.session_layer.read(cx).work(self.working.chosen?)?;
        let page = work.page.filter(|_| work.request().is_none())?;
        self.card(page).map(|c| c.id)
    }

    pub(in crate::shell) fn pick_spot(
        &mut self,
        page: CardId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let title = self.card(page).map(|c| c.title.clone());
        let title: SharedString = title.unwrap_or_default().into();
        self.touch(page);
        self.use_here(Some(page), window, cx);
        let still = self.reduce();
        let picks = cx.spawn_in(window, async move |this, cx| {
            // It may have to come up first.
            let mut asked = None;
            for _ in 0..40 {
                let begun = this.update(cx, |s, _| {
                    s.pages.borrow().point_at(&s.store.link, page, still)
                });
                asked = match begun {
                    Ok(begun) => begun,
                    Err(_) => return,
                };
                if asked.is_some() {
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_secs(1) / 10)
                    .await;
            }
            let spot = match asked {
                Some(asked) => asked.await.ok().flatten(),
                None => None,
            };
            let _ = this.update_in(cx, |s, w, cx| {
                s.working.pointing = None;
                s.use_here(None, w, cx);
                if let Some(spot) = spot {
                    let label = called(&spot);
                    let words = described(&spot).into();
                    s.give(
                        vec![Given::Spot {
                            page,
                            title,
                            label: label.into(),
                            words,
                        }],
                        cx,
                    );
                }
                if let Some(field) = &s.working.field {
                    field.input.update(cx, |i, cx| i.focus(w, cx));
                }
                cx.notify();
            });
        });
        self.working.pointing = Some(Pointing {
            page,
            _picks: picks,
        });
        cx.notify();
    }

    /// Lets it be. True where something was pointed at.
    pub(super) fn stop_pointing(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(pointing) = self.working.pointing.take() else {
            return false;
        };
        self.pages
            .borrow()
            .stop_pointing(&self.store.link, pointing.page);
        self.use_here(None, window, cx);
        cx.notify();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_pointed_at_stands_before_the_words() {
        let spot = |label: &'static str| Given::Spot {
            page: CardId::from(1),
            title: "Low tide".into(),
            label: label.into(),
            words: "x".into(),
        };
        assert_eq!(about("Slower.", &[]), "Slower.");
        assert_eq!(about("Slower.", &[spot("Sun")]), "“Sun”: Slower.");
        assert_eq!(
            about("Slower.", &[spot("Sun"), spot("Low tide")]),
            "“Sun” and “Low tide”: Slower."
        );
        let told = described(&Pointed {
            label: "Low tide".into(),
            text: "Low  tide".into(),
            selector: Some("h1".into()),
        });
        assert_eq!(told, "“Low tide”, found by `h1`");
    }
}
