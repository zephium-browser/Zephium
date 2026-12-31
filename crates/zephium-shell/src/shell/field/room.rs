//! What gives way in a small window, and in which order: what only explains,
//! then the names of buttons, then buttons. A word or a button that is there
//! is there whole.

use gpui::{px, Bounds, Context, Pixels, SharedString};
use zephium_ui::parts::field::{Ends, Rest};
use zephium_ui::parts::Name;
use zephium_ui::tokens::{size, space, text};

use crate::model::CardKind;
use crate::shell::Shell;

/// A search that waits for the person, in fewer words.
const ANSWER_FIRST: [&str; 2] = ["Answer to go on", "Answer first"];

/// The words of a line and what is said beside them, each also shorter.
#[derive(Clone)]
pub(super) struct Line {
    pub rest: Rest,
    pub words: Vec<SharedString>,
    pub details: Vec<SharedString>,
}

impl Line {
    pub fn of(rest: Rest) -> Self {
        let words = match rest.hint {
            true => shorter(&rest.words).iter().map(|&w| w.into()).collect(),
            false => domain(&rest.words).into_iter().collect(),
        };
        Self {
            rest,
            words,
            details: Vec::new(),
        }
    }

    /// In place of what it says beside its words.
    pub fn waits(mut self, words: &'static str) -> Self {
        self.rest.detail = Some(words.into());
        self.details = ANSWER_FIRST.map(SharedString::from).to_vec();
        self
    }

    /// The most of it that fits into a line `wide`, whose buttons take
    /// `end`. None if some of those could go first.
    pub fn fit(&self, wide: Pixels, end: Pixels, last: bool, cx: &gpui::App) -> Option<Rest> {
        let Self {
            mut rest,
            words,
            details,
        } = self.clone();
        let across = |words: &SharedString| Name::seen(words, text::reading(), Pixels::MAX, cx).1;
        let gap = space::s8();
        // Its mark and the air at both ends.
        let own = space::s12() * 2. + space::s6() + size::icon_m() + space::s2() + gap;
        let mut room = wide - own;
        if end > px(0.) {
            room -= end + gap;
        }
        let keys = rest.keys.as_ref().map_or(px(0.), |keys| {
            let caps = keys.chars().filter(|c| !c.is_whitespace()).count() as f32;
            (size::key() + space::s2()) * caps + gap
        });
        if across(&rest.words) + keys > room {
            rest.keys = None;
        }
        let whole = rest.words.clone();
        let words = || std::iter::once(&whole).chain(&words);
        // The address behind a site shows on its own and ends where it must.
        if let Some(said) = rest.detail.clone().filter(|_| !rest.aside) {
            let mut all = std::iter::once(said).chain(details.iter().cloned());
            let fits = all.find_map(|said| {
                let beside = across(&said) + gap;
                let words = words().find(|words| across(words) + beside <= room)?;
                Some((words.clone(), said))
            });
            if let Some((words, said)) = fits {
                (rest.words, rest.detail) = (words, Some(said));
                return Some(rest);
            }
            rest.detail = None;
            // What waits for the person is said before what it waits in.
            if let Some(said) = details.iter().find(|said| across(said) <= room) {
                rest.words = said.clone();
                return Some(rest);
            }
        }
        if let Some(fits) = words().find(|words| across(words) <= room) {
            rest.words = fits.clone();
            return Some(rest);
        }
        if !last {
            return None;
        }
        rest.words = match rest.hint {
            true => SharedString::default(),
            false => Name::seen(&whole, text::reading(), room, cx).0,
        };
        Some(rest)
    }
}

/// What the empty line says where there is less room.
fn shorter(hint: &str) -> &'static [&'static str] {
    match hint {
        super::draw::HINT | super::draw::OPEN_HINT => &["Search or open", "Search"],
        super::draw::ASK_HINT => &["Ask anything", "Ask"],
        site if site.starts_with("Search ") => &["Search"],
        _ => &[],
    }
}

/// The part of an address that says whose it is.
fn domain(host: &str) -> Option<SharedString> {
    let own = zephium_core::item::domain_of(host)?;
    (own != host).then(|| own.to_owned().into())
}

/// The room at each side of who answers on a piece this wide, and whether
/// their names have any.
pub(super) fn beside_who(wide: Pixels, who: &[&'static str], cx: &gpui::App) -> (Pixels, bool) {
    let across = who.iter().map(|&name| {
        let words = Name::seen(&name.into(), text::label(), Pixels::MAX, cx).1;
        words + size::segment_pad().1 * 2.
    });
    let across = across.fold(px(0.), |all, own| all + own);
    let around = (size::field_piece().1 - size::control_m()) / 2.;
    let left = wide - around * 2. - across;
    ((left / 2. - space::s4()).max(px(0.)), left >= px(0.))
}

impl Shell {
    /// How far the field may reach where the canvas is small.
    pub(super) fn field_ends(&self) -> Ends {
        let seen = self.seen();
        let (left, right) = self.cut_corners();
        let from = left.map_or(seen.left(), |end| end.max(seen.left()));
        let window = px(self.size.0);
        let mut to = right.map_or(seen.right(), |at| at.min(seen.right()));
        to -= self.face_room(to, window);
        to -= size::control_m() * self.media_count() as f32;
        let air = space::s24();
        let open = (from + air, to - air);
        // The way back to the canvas and the page's menu stay beside it.
        let page = self.shown_card().and_then(|id| self.card(id));
        let page = page.is_some_and(|card| matches!(card.kind, CardKind::Page(_)));
        let tool = size::control_m();
        let near = (from + tool + air, to - tool + -air);
        let closed = match page && near.1 - near.0 >= size::field_least() / 2. {
            true => near,
            false => open,
        };
        Ends { closed, open }
    }

    /// Where the closed field ends the name beside it.
    pub(in crate::shell) fn free_before(&self, field: Bounds<Pixels>) -> Pixels {
        let well = self.well();
        let (left, _) = self.window_buttons();
        field.left() - well.left() - left
    }

    /// The empty line, as it says what it is for in this much room.
    pub(super) fn hint_in(
        &self,
        hint: SharedString,
        wide: Pixels,
        cx: &Context<Self>,
    ) -> SharedString {
        let rest = Rest {
            lead: zephium_ui::parts::Lead::Sign(zephium_ui::sign::Sign::Search),
            words: hint.clone(),
            detail: None,
            aside: false,
            hint: true,
            keys: None,
        };
        Line::of(rest)
            .fit(wide, px(0.), true, cx)
            .map_or(hint, |rest| rest.words)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::{bench, Chrome};
    use zephium_ui::parts::Lead;
    use zephium_ui::sign::Sign;

    fn line(words: &str, detail: Option<&str>, hint: bool) -> Line {
        Line::of(Rest {
            lead: Lead::Sign(Sign::Search),
            words: words.to_owned().into(),
            detail: detail.map(|d| d.to_owned().into()),
            aside: false,
            hint,
            keys: hint.then(|| "⌘ L".into()),
        })
    }

    #[test]
    fn a_line_says_less_and_never_part_of_a_word() -> anyhow::Result<()> {
        bench::run(|b| {
            b.update(|_, _, cx| {
                let fit =
                    |line: &Line, wide: f32, end: f32, last| line.fit(px(wide), px(end), last, cx);
                let said = |line: &Line, wide: f32, end: f32| fit(line, wide, end, true);
                let hint = line(super::super::draw::HINT, None, true);
                let wide = said(&hint, 480., 0.).unwrap();
                assert!(wide.keys.is_some());
                assert_eq!(wide.words, super::super::draw::HINT);
                let mut before = usize::MAX;
                for wide in (40..480).rev() {
                    let seen = said(&hint, wide as f32, 0.).unwrap();
                    assert!(!seen.words.contains('…'), "{} at {wide}", seen.words);
                    assert!(seen.words.len() <= before);
                    before = seen.words.len();
                }
                assert_eq!(before, 0);

                let asks = line("www.google.com", None, false).waits("Your search goes on once");
                let all = [
                    (640., "www.google.com", Some("Your search goes on once")),
                    (290., "google.com", Some("Answer to go on")),
                    (180., "Answer to go on", None),
                    (150., "Answer first", None),
                ];
                for (wide, words, detail) in all {
                    let seen = said(&asks, wide, 0.).unwrap();
                    assert_eq!(seen.words, words, "at {wide}");
                    assert_eq!(seen.detail.as_deref(), detail, "at {wide}");
                }
                // Its buttons go before its words do.
                let page = line("en.wikipedia.org", None, false);
                assert!(fit(&page, 190., 90., false).is_none());
                assert_eq!(said(&page, 190., 0.).unwrap().words, "en.wikipedia.org");
                assert_eq!(said(&page, 158., 0.).unwrap().words, "wikipedia.org");
            })
        })
    }

    #[test]
    fn a_small_window_keeps_the_field_in_what_is_seen() -> anyhow::Result<()> {
        for chrome in [Chrome::Mac, Chrome::Windows] {
            bench::run_window(bench::Stage::default(), chrome, false, |b| {
                for talks in [false, true] {
                    b.update(|s, w, cx| {
                        if talks {
                            s.toggle_talk(w, cx)
                        }
                    })?;
                    b.settle(|_| true, |s| s.aside_out() == talks)?;
                    b.update(|s, _, _| {
                        for wide in (720..1500).step_by(20) {
                            s.size = (wide as f32, 480.);
                            let (seen, ends) = (s.seen(), s.field_ends());
                            for (from, to) in [ends.closed, ends.open] {
                                assert!(from >= seen.left() && to <= seen.right(), "{wide}");
                                assert!(
                                    to - from >= size::control_m() * 3.,
                                    "{wide}: {:?}",
                                    to - from
                                );
                            }
                        }
                    })?;
                }
                Ok(())
            })?;
        }
        Ok(())
    }
}
